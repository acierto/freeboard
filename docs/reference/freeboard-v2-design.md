# Freeboard 2: technical design

Dec 21, 2026 · @Bogdan

## Summary

Freeboard 2 is a Tauri 2 app with a Rust core that watches free disk space, decides when a cleanup is due, and runs one coding agent CLI in YOLO mode with the user’s prompt. The core is four small services with one owner each: **Watcher**, **Trigger engine**, **Runner**, **Store**. The React UI only renders state and sends commands. The decision logic is a pure function so it can be tested without a disk or a clock.

This design covers how to build what [Freeboard 2: agent autopilot, implementation changes](https://claude.ai/artifact/4NWiZ99MRSKEHp2813ewFv) describes, matching the [Freeboard 2 prototype](https://claude.ai/artifact/FchDe6noKBm2449sM4ts4e).

**Goals**

- Fire at the right moment: once per crossing, never in a loop, never two runs at once.
- Run any supported agent unattended, stream what it does, and stop it and every child process on demand.
- Make YOLO mode impossible to miss: consent stored, shown on every run.
- Same behaviour on macOS, Windows and Linux, with macOS first.

**Non-goals**

- Freeboard does not decide what to delete. There are no detectors, rules or pre-checks.
- No sandbox around the agent. The agent’s own permission model is off by design; Freeboard enforces only time, concurrency and Stop.
- No cloud service. Nothing leaves the machine except what the agent sends to its own provider.
- Only the system volume in v2.0. Extra volumes are an open question.

## Architecture

The orchestrator is the only component that holds state and talks to everything else; each service does one job and reports back.

*Diagram: One orchestrator owns state; the UI only renders it (architecture · 3 layers, 4 core services)*

Webview (React)\
Tauri app\
core crate, no UI\
Main window · Overview, Autopilot, Runs\
Menu bar popover · ask, run, snooze, stop\
commands up, events down\
Orchestrator · owns state, applies effects\
Tray icon · icon drawn from state\
Notifications · ask, started, ended\
Watcher · samples free space\
Trigger engine · pure, no I/O\
Runner · spawn, stream, stop\
Store · JSON, migrations\
System volume · statfs, Win32 API\
Agent CLI · own process group\
App data folder · settings, state, runs\
Bottom row: outside the app, reached only by the core

A disk sample flows Watcher → Orchestrator → Trigger engine, which returns effects (show a dot, notify, start a run). The orchestrator applies them: it updates the tray, sends notifications, asks the Runner to start or stop, saves through the Store, and emits events to every open window. The orchestrator is one `tokio` task reading from a single `mpsc` queue, so state changes happen one at a time without locks.

## Code layout

One Cargo workspace with a UI-free core crate, so the core builds and tests without Tauri.

```text
freeboard/
  crates/
    core/                  # no Tauri, no UI
      src/disk.rs          # volume stats per OS
      src/watcher.rs       # polling loop, sleep/wake, emits DiskSample
      src/trigger.rs       # pure reducer: (State, Event) -> (State, Vec<Effect>)
      src/agent/mod.rs     # AgentKind, AgentSpec, detection
      src/agent/presets.rs # claude, codex, gemini, opencode, custom
      src/agent/parse.rs   # stream-json / jsonl / plain -> TranscriptLine
      src/runner.rs        # spawn, stream, progress, stop, timeout
      src/proc_unix.rs     # setsid, killpg
      src/proc_win.rs      # Job Object, TerminateJobObject
      src/prompt.rs        # template rendering
      src/snapshot.rs      # bounded size scan for {disk_snapshot}
      src/store.rs         # settings, state, runs on disk; migrations
      src/env.rs           # login-shell PATH, home, OS info
  app/                     # Tauri 2 shell
    src/main.rs            # builder, plugins, single-instance
    src/orchestrator.rs    # owns services, applies Effects
    src/commands.rs        # #[tauri::command] handlers
    src/tray.rs            # icon states, popover window
    src/notify.rs          # notification text + click routing
    icons/tray/            # idle, low, crit, run-0..7, done (@1x/@2x, ico)
  ui/                      # React + TypeScript (Vite)
    src/store/             # zustand store fed by events
    src/views/             # Overview, Autopilot, Runs, Popover, RunSheet, Consent
    src/components/        # DiskGauge, LineGauge, Dropdown, Switch, Toast, Chart
    src/i18n/              # en, nl, de, fr, es
```

Crates added: `tokio` (process, time, sync), `serde`/`serde_json`, `shell-words`, `sysinfo` or `fs4` for volume stats, `nix` (Unix signals), `windows` (Job Objects), `fs2` (file lock), `tracing`. Tauri plugins kept: notification, autostart, updater, single-instance.

## Disk watcher

The watcher samples free space on the system volume and emits `DiskSample { free, total, at }`; it never decides anything.

| Item | Choice |
| --- | --- |
| Volume | macOS: `/` via `statfs` on `/System/Volumes/Data`. Linux: `statvfs("/")` plus `$HOME` if on another mount. Windows: `GetDiskFreeSpaceExW` on the system drive |
| Free figure | Space available to the user (`f_bavail`, not `f_bfree`). On macOS also read purgeable space with `NSURLVolumeAvailableCapacityForImportantUsageKey` and show it, but trigger on the plain figure |
| Interval | 60 s normally, 10 s when free < Low, 5 s while a run is active |
| Wake | Resample on wake from sleep and on session unlock (`NSWorkspaceDidWakeNotification`, `WM_POWERBROADCAST`, logind `PrepareForSleep`) |
| Smoothing | None for triggers; hysteresis lives in the trigger engine |
| Power | Report `on_battery` with each sample for the “only on power” rule |

The watcher is a `tokio` task that sends samples over an `mpsc` channel to the orchestrator. A failed read is logged and skipped; three failures in a row show “Can’t read disk” in the UI.

## Trigger engine

The trigger engine is a pure reducer with no clock, disk or process access, so every rule can be tested with plain data.

*Diagram: A line fires once, then waits until free space climbs back above it (trigger states · one copy per line (Low, Critical))*

Armed · watching, no dot\
Asking · yellow or red dot\
Running · one at a time\
Waiting to re-arm · no dot\
Snoozed · dot hidden for 1 h\
Finished · green check, cooldown\
drops under a line set to Run right away, and allowed\
drops under a line\
Run now\
Not now\
Snooze\
1 h up, or Critical crossed\
exit, Stop or time limit\
back above line + 1%\
after a run the line stays disarmed

Low and Critical each run this machine. When both fire on one sample, Critical wins; an open Low ask turns red when Critical is crossed. A blocked automatic run (no consent, agent missing, cooldown, on battery) goes to Asking with a note saying why.

```rust
pub enum Event { Sample(DiskSample), RunNow(Reason), Snooze(Duration), NotNow,
                 RunStarted(RunId), RunEnded(RunId, Exit), Tick(Instant), SettingsChanged }
pub enum Effect { SetPending(Option<Line>, Option<Note>), Notify(Notice),
                  StartRun(Reason), Persist, Emit }

pub fn reduce(s: &State, cfg: &Autopilot, ev: Event, now: Instant) -> (State, Vec<Effect>) {
    match ev {
        Event::Sample(d) => {
            let mut s = s.rearm_above(cfg, d.free);           // line + 1% of total
            let crossed = s.crossed(cfg, s.last_free, d.free); // Critical before Low
            s.last_free = d.free;
            match crossed {
                Some(line) if s.armed(line) => {
                    s.disarm(line);
                    match cfg.mode(line) {
                        Mode::Off => (s, vec![Effect::Persist]),
                        Mode::Run => match blocked(&s, cfg, d, now) {
                            None => (s, vec![Effect::StartRun(Reason::Auto(line)), Effect::Persist]),
                            Some(why) => ask(s, line, Some(why)),
                        },
                        Mode::Ask => ask(s, line, None),
                    }
                }
                _ => (s, vec![Effect::Emit]),
            }
        }
        // RunNow, Snooze, NotNow, RunEnded, Tick: each a few lines, same shape
        _ => todo!(),
    }
}
```

`blocked` checks, in order: a run already active, no consent for this agent, agent not found, inside the cooldown, on battery with “only on power” set. Time comes in as `now`, never read inside, so tests drive a fake clock.

## Agent runner

The runner turns an `AgentSpec` and a rendered prompt into one supervised child process, and reports lines, progress and an exit reason.

**Adapters.** Each preset implements one trait; Custom is a preset whose argv comes from the user.

```rust
trait AgentAdapter {
    fn id(&self) -> AgentKind;
    fn binary(&self) -> &str;                       // "claude"
    fn argv(&self, prompt: &Path) -> Vec<OsString>; // never a shell string
    fn yolo_flag(&self) -> Option<&str>;            // shown in UI + consent
    fn output(&self) -> OutputFormat;               // StreamJson | JsonLines | Plain
    fn parse(&self, line: &str) -> Vec<TranscriptLine>;
    fn min_version(&self) -> Option<Version>;
}
```

**Finding binaries.** On start, run the user’s login shell once (`$SHELL -lc 'printf %s "$PATH"'`, 2 s timeout, fall back to `/bin/zsh`) and cache the PATH. Search it plus `~/.local/bin`, `/opt/homebrew/bin`, `/usr/local/bin`, `~/.npm-global/bin`, `~/.bun/bin`, nvm’s current bin. Windows uses `where.exe` and `%APPDATA%\npm`. `<bin> --version` with a 5 s timeout fills “Found · 2.4.1”. Detection reruns on **Check again**, on app focus, and before every run.

**Spawning.**

- `tokio::process::Command` with argv from the adapter; the prompt is passed as one argument read from `runs/<id>/prompt.md`, or as `{prompt_file}` for Custom.
- `current_dir` = home. `stdin` = null. Env = cached login PATH + `FREEBOARD_RUN_ID`, `FREEBOARD_FREE_GB`, `FREEBOARD_TARGET_GB`, `NO_COLOR=1`, `CI=1` (stops spinners and prompts in most CLIs).
- Unix: `pre_exec(setsid)` so the agent leads a new process group. Windows: create the child suspended, assign it to a Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, then resume.
- stdout and stderr are read line by line by two tasks; each line goes through `parse` and is appended to `transcript.jsonl` and emitted as `run:line`. Lines over 16 KB are cut; the transcript is capped at 5 MB, after which only a counter grows.

**Stopping.** Stop, time limit and app quit all call one function: Unix `killpg(SIGTERM)`, wait 5 s, `killpg(SIGKILL)`; Windows `TerminateJobObject`. Exit reasons: `done` (code 0), `failed` (non-zero), `stopped`, `timeout`, `killed_on_quit`.

**Progress.** While running, the orchestrator reads free space every 5 s and emits `run:progress { free, freed }`, where freed = free now − free at start (can be negative if something else writes).

## Prompt rendering and disk snapshot

The prompt is rendered once per run, saved next to the transcript, and is byte for byte what the preview shows.

- `prompt::render(template, &Vars) -> String` replaces only known `{names}`; unknown ones stay as typed. Rendering is shared with the `render_prompt` command so the preview and the run can’t drift.
- Variables: `{free}`, `{total}`, `{target}`, `{low}`, `{critical}` (GB with one decimal and the %), `{disk_snapshot}`, `{protected}`, `{os}`.
- The default template is a resource per language (`prompts/default.<lang>.md`). Settings store `prompt: null` until the user edits it, so a language change or app update still gets the newest default.

**Snapshot.** A bounded scan that suggests, never deletes:

1. Sizes of a fixed list: Docker data dir, `~/Library/Caches`, Xcode `DerivedData` and `iOS DeviceSupport`, `~/.ollama/models`, `~/.cache/huggingface`, `~/.npm`, `~/.pnpm-store`, `~/.cargo/registry`, `~/.gradle/caches`.
2. The 10 largest folders under the user’s project roots (default `~/code`, `~/dev`, `~/src`, `~/Projects`), depth 3, skipping `.git`.
3. A 15 s budget and 200k files; on timeout the partial result is used with “(partial)”.

It runs on a background thread when free space first drops within 10% of the disk above Low, and is cached for 1 hour. Size is apparent size on Linux and allocated size on macOS (`st_blocks * 512`) so clones and sparse files aren’t over-counted.

## Persistence and migration

All data lives in the app data folder as JSON written atomically (write `*.tmp`, `fsync`, rename). There is no database.

| File | Holds | Written when |
| --- | --- | --- |
| `settings.json` | `Autopilot` (agent, prompt, lines in %, modes, limits, consent), language, launch at login | On every settings change, debounced 300 ms |
| `state.json` | `pending`, `armed`, `snoozed_until`, `last_run_at`, `last_sample` | On every trigger state change |
| `runs/<id>/run.json` | Run record: times, agent, trigger, free before/after, exit reason, code | At start and at end |
| `runs/<id>/prompt.md` | Rendered prompt | At start |
| `runs/<id>/transcript.jsonl` | One `TranscriptLine` per line: `{t, kind, text, gb?}` | While running, flushed every line |
| `run.lock` | Exclusive file lock held for the life of a run | At start, released at end |

Run ids are ULIDs so folders sort by time. Runs older than 30 days are pruned on start; the 200 newest run records are always kept.

**Schema versioning.** Each file carries `"v"`. `store::load` runs migrations in order and writes the result back.

**Migration from v1.**

1. Read v1 settings. Low/Critical in GB become % of the current volume size, rounded to 0.5, capped at 50.
2. Modes start as Ask first / Ask first, so nobody gets an unattended run after updating. Critical’s default of Run right away applies only to new installs, and only after consent.
3. Detector, pile, worktree and risk settings are dropped. A `migrated_from_v1` flag shows a one-time “What’s new” sheet.
4. The old Logbook is kept read-only and shown in Runs under “Before autopilot”.

## Tray, popover and notifications

The tray icon is a pure function of state: `icon_for(state) -> TrayIcon`, applied by the orchestrator after every change.

| State | Icon asset | Tooltip |
| --- | --- | --- |
| Idle | `tray-idle` | Freeboard: 140 GB free (28%) |
| Low pending | `tray-low` (yellow dot drawn in) | Time to clean up: 91.6 GB free |
| Critical pending, or a run blocked | `tray-crit` (red dot) | Almost full: 21.3 GB free |
| Running | `tray-run-0..7`, swapped every 120 ms by a timer that only exists during a run | Claude Code is cleaning up (YOLO) |
| Done | `tray-done` for 10 s | Freed 88.9 GB |

- **Assets.** macOS: template PNGs at 18 and 36 px with the dot as a separate non-template colour layer, so the boat follows the menu bar colour while the dot stays yellow or red (`TrayIconBuilder::icon_as_template(false)` with pre-tinted light and dark variants, picked on `AppleInterfaceThemeChangedNotification`). Windows: `.ico` 16/20/24/32 with light and dark taskbar variants. Linux: 22 px PNGs; where the desktop has no tray, the main window opens instead.
- **Popover.** A frameless, always-on-top, non-resizable webview window (380 × auto), positioned under the tray icon with `tauri-plugin-positioner`, hidden on blur. It renders the same React app at route `#popover`. Opening it dismisses Freeboard’s own notifications.
- **Notifications.** `tauri-plugin-notification`, at most one per event: ask started, automatic run started, run ended, run blocked. Ask notifications carry **Run now** and **Snooze 1 h** actions where the OS supports them (macOS categories, Windows toast buttons); clicking the body opens the popover. Text comes from the i18n bundle in Rust (`fluent` or shared JSON) so it matches the UI.
- **Dock and taskbar.** Activation policy stays Accessory on macOS (no Dock icon); the main window still opens from the popover.

## Frontend

The UI holds no business logic: it mirrors core state from events and sends commands. One store, fed by one subscription.

```ts
// ui/src/store/index.ts (zustand)
type AppState = {
  disk: { free: number; total: number; onBattery: boolean };
  trigger: { pending: 'low' | 'critical' | null; note?: string; snoozedUntil?: string };
  run: { id: string; agent: AgentKind; freed: number; startedAt: string; lines: TranscriptLine[] } | null;
  settings: Autopilot;
  agents: DetectedAgent[];   // id, found, version, path
  runs: RunSummary[];        // newest first
};
```

**IPC contract.** Commands are typed with `tauri-specta` so TypeScript types are generated from Rust.

| Command | Returns | Notes |
| --- | --- | --- |
| `get_snapshot()` | `AppState` | Called once on window load, then events take over |
| `set_autopilot(patch)` | `Autopilot` | Validates: 0.5 ≤ crit < low ≤ 50, target > low |
| `detect_agents()` | `DetectedAgent[]` | Runs `--version` checks |
| `render_prompt(template?)` | `string` | Same renderer as runs |
| `accept_yolo(agent)` / `revoke_yolo()` | `Consent?` |  |
| `run_now(reason)` | `RunId` or error `NoConsent`, `AgentMissing`, `Busy` |  |
| `stop_run()`, `snooze(hours)`, `dismiss_pending()` | `()` |  |
| `list_runs(cursor)`, `get_run(id)` | records + transcript page | Transcript paged by 500 lines |

Events: `disk:update`, `trigger:changed`, `run:started`, `run:line`, `run:progress`, `run:ended`, `agents:changed`, `settings:changed`. `run:line` is batched every 100 ms so a chatty agent can’t flood the webview.

**Components** map to the prototype: `DiskGauge`, `LineGauge` (two thumbs, 0–50%), `Dropdown` (custom listbox, no native `<select>`), `Switch`, `ModeSegment`, `AgentCard`, `PromptEditor` (CodeMirror 6, variable chips, live preview), `RunSheet` (meters, category bars, virtualised transcript), `RunsChart`, `ConsentDialog`. Category bars come from lines the adapter tags with a `gb` value; untagged runs show only before/after.

## Safety and security

Freeboard runs a tool that deletes files without asking, so it guards only what it can guarantee and is honest about the rest.

| Threat | Guard |
| --- | --- |
| A run starts without the user knowing YOLO mode exists | `run_now` and the trigger both refuse without a stored consent for the current agent and flag; consent resets on agent change |
| Two runs at once (two app instances, double click, trigger during a manual run) | Single-instance plugin, an in-memory `Busy` check and the `run.lock` file lock |
| A run never ends | Time limit kills the whole process group; quit kills it too (`killed_on_quit`) |
| Repeated runs in a loop | Hysteresis (re-arm 1% above the line) and the cooldown (default 6 h) |
| Elevated agent | Refuse to start if the app itself runs as root or elevated on Windows; never add `sudo` |
| Prompt or argv injection through a custom command | argv split with `shell-words`, never `sh -c`; the prompt is a file path or one argument, never interpolated into a command line |
| Secrets in transcripts | Transcripts stay local with 0600 permissions; “Copy transcript” is the only way out |
| Tampered settings file | Consent is tied to agent id, flag and app version; an unknown agent id or flag disables runs until re-consent |
| Update ships a changed flag | Adapters carry a `min_version`; a flag change bumps the consent version and asks again |

What Freeboard does **not** guard, and says so in the consent dialog: what the agent deletes, whether it follows the prompt’s rules, and what its provider receives.

## Testing

Most risk sits in the trigger reducer and the process handling, so those get the most tests.

| Layer | How | Covers |
| --- | --- | --- |
| Trigger reducer | Table tests + `proptest` over random sample sequences with a fake clock | Fires once per crossing; never two runs; Critical beats Low; snooze, cooldown, escalation; blocked runs become asks |
| Prompt renderer | Golden files per language | Preview equals what the agent receives |
| Adapters | Recorded output fixtures per CLI version (`fixtures/claude-2.x.jsonl`) | Parsing, GB tagging, unknown events kept raw |
| Runner | A fake agent binary (`fake-agent` crate) that prints lines, spawns grandchildren, sleeps, ignores SIGTERM, writes and deletes files in a temp home | Streaming, kill of the whole tree, timeout, exit reasons, lock |
| Store | Migration fixtures from real v1 settings files; crash mid-write (kill between write and rename) | No lost or half-written files |
| UI | Vitest for store reducers; Playwright on the Vite build with a mocked IPC | Every state in the prototype, custom dropdown keyboard use, phone width, dark theme |
| End to end | macOS and Windows CI jobs: tiny disk image (`hdiutil` / VHD) filled with `fallocate`/`mkfile`, fake agent frees it | Real watcher → trigger → tray icon → run → notification |

Before each release, a manual check with each real agent in a throwaway user account confirms flags, consent text and Stop.

## Delivery plan, risks and open questions

Ship in four steps, each releasable behind a beta channel.

1. **Core:** watcher, trigger reducer, store with v1 migration, tray icon states. Runs disabled; dots and notifications work.
2. **Runner:** adapters for Claude Code and Codex, fake-agent tests, run sheet, consent, Stop, time limit.
3. **UI rebuild:** Overview, Autopilot, Runs with chart, popover, custom controls, five languages.
4. **More agents and polish:** Gemini CLI, OpenCode/DeepSeek, Custom, Windows and Linux tray parity, What’s new sheet.

**Risks**

| Risk | Effect | Mitigation |
| --- | --- | --- |
| A CLI renames or removes its YOLO flag | Runs fail or hang waiting for approval | `stdin` null + `CI=1`; version pinning per adapter; fixture tests per release; clear “failed” reason |
| An agent deletes something the user needed | Data loss, trust lost | Consent wording, default prompt rules, transcripts, Ask first as the default for Low |
| GUI PATH differs from the terminal | “Not installed” while it is | Login-shell PATH, extra known dirs, manual path field per agent |
| Agent waits on a login or a TTY prompt | Run sits until time limit | Detect no output for 120 s and stop with “Agent waited for input” |
| Purgeable space on APFS hides real free space | Triggers too early or late | Trigger on available space; show purgeable separately |

**Open questions**

- [ ] Watch extra volumes (external SSDs, a second internal drive) in v2.0 or later?
- [ ] Ship OpenCode as the DeepSeek preset, or a DeepSeek-native CLI once one is clearly standard?
- [ ] Let the user set the working folder per agent, or always home?
- [ ] Should a failed run (exit code non-zero, nothing freed) re-arm the line or wait for the cooldown?
