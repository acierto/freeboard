#!/usr/bin/env bash
# Build, sign and notarize Freeboard for macOS on this Mac, then complete the
# draft release that .github/workflows/release.yml made for the same tag.
#
#   scripts/macos/release.sh build            both processors, into out/macos/
#   scripts/macos/release.sh publish v2.0.0   add them to the draft and publish
#
# The Developer ID key stays in this Mac's keychain and never goes to GitHub.
# Once per Mac, save the notarization login (it asks for an app-specific
# password from account.apple.com):
#   xcrun notarytool store-credentials freeboard-notary --apple-id <you> --team-id <TEAM>
#
# SKIP_NOTARIZE=1 builds and signs only, to try the script; publish refuses such files.
set -euo pipefail
cd "$(dirname "$0")/../.."
OUT=out/macos
PROFILE="${NOTARY_PROFILE:-freeboard-notary}"
VERSION="$(node -p "require('./app/tauri.conf.json').version")"
ID="${APPLE_SIGNING_IDENTITY:-$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)"/\1/p' | head -1)}"
[ -n "$ID" ] || { echo "No Developer ID Application certificate in the keychain." >&2; exit 1; }

# One temporary folder for everything, removed at the end.
TMP="$(mktemp -d)"
trap 'rm -rf "${TMP:?}"' EXIT

notarize() { # <file to upload> <file to staple>
  [ -z "${SKIP_NOTARIZE:-}" ] || return 0
  local log
  log="$(xcrun notarytool submit "$1" --keychain-profile "$PROFILE" --wait 2>&1)" || { echo "$log" >&2; return 1; }
  grep -q "status: Accepted" <<<"$log" || { echo "$log" >&2; return 1; }
  xcrun stapler staple -q "$2"
}

package() { # <arm64|x64> <rust target>
  local name="Freeboard-$VERSION-macOS-$1" work="$TMP/$1"
  local app="$work/dmg/Freeboard.app"
  mkdir -p "$work/dmg/.background" "$work/mnt"
  ditto "target/$2/release/bundle/macos/Freeboard.app" "$app"
  codesign --verify --deep --strict "$app"
  ditto -c -k --keepParent "$app" "$work/app.zip"
  notarize "$work/app.zip" "$app"

  # The update file: the stapled app, signed with the project's update key.
  COPYFILE_DISABLE=1 tar -czf "$OUT/$name.app.tar.gz" -C "$work/dmg" Freeboard.app
  TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/freeboard-updater.key)" TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat ~/.tauri/freeboard-updater.password)" \
    npx tauri signer sign "$OUT/$name.app.tar.gz" >/dev/null

  # The disk image, with the window layout saved from a Finder-made one.
  ln -s /Applications "$work/dmg/Applications"
  cp app/installer/dmg-background.tiff "$work/dmg/.background/"
  cp app/installer/dmg-DS_Store "$work/dmg/.DS_Store"
  cp app/icons/icon.icns "$work/dmg/.VolumeIcon.icns"
  hdiutil create -quiet -volname Freeboard -srcfolder "$work/dmg" -fs HFS+ -format UDRW "$work/rw.dmg"
  hdiutil attach -quiet -nobrowse -noautoopen -mountpoint "$work/mnt" "$work/rw.dmg"
  xcrun SetFile -a C "$work/mnt" || true # Show the volume icon.
  hdiutil detach -quiet "$work/mnt"
  hdiutil convert -quiet "$work/rw.dmg" -format UDZO -imagekey zlib-level=9 -ov -o "$OUT/$name.dmg"
  codesign --sign "$ID" --timestamp "$OUT/$name.dmg"
  notarize "$OUT/$name.dmg" "$OUT/$name.dmg"
  echo "packaged $name"
}

check() { # Everything a Mac checks before it opens a download.
  local n f d
  for n in arm64 x64; do
    f="$OUT/Freeboard-$VERSION-macOS-$n"
    d="$(mktemp -d "$TMP/check.XXXX")"
    xcrun stapler validate -q "$f.dmg"
    spctl --assess --type open --context context:primary-signature "$f.dmg"
    tar -xzf "$f.app.tar.gz" -C "$d"
    xcrun stapler validate -q "$d/Freeboard.app"
    spctl --assess --type execute "$d/Freeboard.app"
    [ -s "$f.app.tar.gz.sig" ]
  done
  echo "signed, notarized and accepted by Gatekeeper"
}

case "${1:-}" in
  build)
    if [ -z "${SKIP_NOTARIZE:-}" ]; then
      # Fail before the long build, not after it.
      xcrun notarytool history --keychain-profile "$PROFILE" >/dev/null || { echo "No notarization login saved as '$PROFILE' (see the top of this script)." >&2; exit 1; }
    fi
    mkdir -p "$OUT"
    for t in aarch64 x86_64; do
      APPLE_SIGNING_IDENTITY="$ID" npx tauri build --target "$t-apple-darwin" --bundles app --config '{"bundle":{"createUpdaterArtifacts":false}}'
    done
    package arm64 aarch64-apple-darwin & a=$!
    package x64 x86_64-apple-darwin & b=$!
    wait $a
    wait $b
    [ -n "${SKIP_NOTARIZE:-}" ] || check
    git rev-parse HEAD > "$OUT/commit"
    ;;
  publish)
    tag="${2:?tag, for example v$VERSION}"
    [ "$tag" = "v$VERSION" ] || { echo "Tag $tag does not match the app version $VERSION." >&2; exit 1; }
    [ "$(cat "$OUT/commit")" = "$(git rev-parse "$tag^{commit}")" ] || { echo "out/macos was built from another commit than $tag." >&2; exit 1; }
    check
    [ "$(gh release view "$tag" --json isDraft -q .isDraft)" = true ] || { echo "$tag has no draft release; the release workflow makes it." >&2; exit 1; }
    dist="$TMP/dist"
    gh release download "$tag" --dir "$dist"
    cp "$OUT"/Freeboard-"$VERSION"-* "$dist/"
    repo="$(gh repo view --json nameWithOwner -q .nameWithOwner)"
    NOTES="$(git for-each-ref "refs/tags/$tag" --format='%(contents:subject)')" node scripts/release/latest-json.mjs "$dist" "$VERSION" "https://github.com/$repo/releases/download/$tag" > "$dist/latest.json"
    (cd "$dist" && shasum -a 256 Freeboard-* latest.json > SHA256SUMS.txt)
    gh release upload "$tag" "$OUT"/Freeboard-"$VERSION"-* "$dist/latest.json" "$dist/SHA256SUMS.txt" --clobber
    gh release edit "$tag" --draft=false --latest
    ;;
  *) sed -n '2,15p' "$0"; exit 2 ;;
esac
