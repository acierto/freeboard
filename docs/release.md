# Release builds

macOS files are built, signed and notarized on the maintainer's Mac, so the Developer ID key stays in its keychain. Windows and Linux files are built by GitHub Actions.

## Once per Mac

- A **Developer ID Application** certificate in the keychain (`security find-identity -v -p codesigning`).
- The notarization login, with an app-specific password from [account.apple.com](https://account.apple.com):
  `xcrun notarytool store-credentials freeboard-notary --apple-id <you> --team-id <TEAM>`
- The update signing key (below), and both Rust targets: `rustup target add aarch64-apple-darwin x86_64-apple-darwin`.

## Steps

1. Set the version in `Cargo.toml` (workspace), `app/tauri.conf.json` and `package.json`. Merge to `main` with CI green.
2. `scripts/macos/release.sh build` builds both Mac versions into `out/macos/`, notarizes them and checks that Gatekeeper accepts them.
3. `git tag -a v2.0.0 -m "<one line: what is new>" && git push origin v2.0.0`. The tag's message is the note shown with the update. `release.yml` builds the rest into a **draft** release.
4. `scripts/macos/release.sh publish v2.0.0` adds the Mac files, `latest.json` (which installed copies read) and `SHA256SUMS.txt`, and publishes. It refuses files that are unsigned, not notarized, or built from another commit, and a manifest that misses a platform.

## Windows and Linux signing

The Windows installers are not code-signed: there is no certificate for it. SmartScreen warns on first launch. Linux packages need no signing. All update files on every system carry the update signature.

## Update signing key

Update files are signed with a minisign key made by `npx tauri signer generate`. The public key is `plugins.updater.pubkey` in `app/tauri.conf.json`. The private key and its password are the repository secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; the maintainer keeps the originals in `~/.tauri/freeboard-updater.key` and `~/.tauri/freeboard-updater.password`, outside the repository. Losing the private key means installed copies can no longer update themselves (a new key needs one manual download), so keep a backup.

## Check after installing

1. The icon appears; a click opens the popover under it.
2. Close the window and reopen it from the icon.
3. With **Your command** set to something harmless, **Run now**, **Watch**, **Stop**.
4. Quit from the icon's menu during a run: the agent ends too.
