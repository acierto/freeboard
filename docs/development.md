# Development guide

You need Rust (stable), Node 24, and on Linux `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf`.

| To | Run |
| --- | --- |
| Run the app | `npm ci && npx tauri dev` |
| Test core and app | `cargo test --workspace` |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` |
| Test the interface's logic and translations | `npm run test:ui` |
| Test every screen in a browser, with accessibility rules | `npm run verify:ui` (add `-- shots` for screenshots) |
| Test and build on Linux from another system | `scripts/linux/verify.sh` (Docker) |
| Start the Windows test machine | `scripts/windows/vm/start.sh` |

## Trying it without risk

- `FREEBOARD_DATA_DIR=/some/folder` keeps a test copy apart from an installed one. It then also never registers itself to open at login.
- Choose **Your command** and point it at `target/debug/fake-agent {prompt_file}`: it does only what the prompt's lines say (`say`, `sleep`, `rm`, see its source). Tests use nothing else, and only temporary folders.
- Debug builds accept `--popover`, which opens the popover without a click on the tray icon.

## Texts

`ui/src/i18n/*.json` holds every text for the interface, the tray and notifications. A test checks that all five languages have the same keys and values.
