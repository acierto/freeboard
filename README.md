# Freeboard

**Know before your disk is full, and let your coding agent clean it up.** Freeboard is a free, open-source app for macOS, Windows and Linux. It lives in the menu bar or tray, watches free space, and when it drops below a line you set, it asks you, or right away starts a coding agent (Claude Code, Codex, Gemini CLI, OpenCode or any other command) with a prompt you wrote.

[Website and downloads](https://acierto.github.io/freeboard/) · [User guide](docs/user-guide.md) · [Releases](https://github.com/acierto/freeboard/releases)

> **The agent deletes files without asking.** It runs in what the agents call YOLO mode, as your user, and nothing it removes goes to the Trash. Freeboard starts no agent until you have read what that means and allowed it. Keep backups.

## What it does

- **Two lines, your choice for each.** Low (20% free) and Critical (5%): ask first, run right away, or do nothing.
- **Your prompt.** Start from the default and edit it. Freeboard fills in free space, the target, the biggest known folders and your protected paths.
- **You can watch and stop.** The transcript is live, and Stop ends the agent and everything it started.
- **Limits it enforces whatever the agent does:** one run at a time, a time limit, a wait between automatic runs, and if you like only on mains power.
- **A record of every run:** why it started, space before and after, and the full transcript for 30 days, on your computer only.

Freeboard itself deletes nothing and sends nothing. It goes online only when you click the version number to look for an update. What the agent reads goes to the company behind that agent.

## Install

Download the installer for your system from the [latest release](https://github.com/acierto/freeboard/releases/latest). The macOS app is signed and notarized. The Windows installer is not code-signed yet: on "Windows protected your PC", choose **More info → Run anyway**. Details are in the [user guide](docs/user-guide.md#install).

You also need a coding agent, installed and logged in.

## Build from source

```bash
npm ci
npx tauri dev                      # run it
cargo test --workspace             # core and app tests
npm run test:ui && npm run verify:ui   # interface tests
npx tauri build                    # installers
```

More in the [development guide](docs/development.md) and [architecture](docs/architecture.md).

## Coming from version 1?

Version 2 replaces the scanner, the pile, the disk map and the worktree view with the agent. Your lines, language and history come along; nothing runs by itself until you allow it. Version 1 stays available under [Releases](https://github.com/acierto/freeboard/releases) and its documents in [docs/v1](docs/v1).

## License

[MIT](LICENSE). Bundled fonts are under the SIL Open Font License; see `site/fonts/`.
