# Architecture

```
crates/core/        everything except the desktop: no UI, no Tauri, tested on its own
  trigger.rs        pure function (state, settings, event) → (state, effects): lines, asks, waits
  orchestrator.rs   one task that owns all state; commands in, events out
  runner.rs         starts the agent, reads its output, limits and ends it
  proc_unix.rs, proc_win.rs   process groups and descendants; job objects
  agent/            presets, finding the program, reading each agent's output
  env.rs            the login shell's PATH, since apps start without it
  snapshot.rs       sizes of well-known folders for the prompt
  prompt.rs         filling in the prompt; prompts/ holds the default in five languages
  store.rs, migrate.rs   JSON files, written atomically; read-only import from version 1
crates/fake-agent/  a stand-in agent for tests
app/                the Tauri shell: tray, windows, notifications, updates
ui/                 React interface; it only shows state and sends commands
```

The core works without a window. The interface asks for one snapshot of the state and then receives events with the parts that changed. A hidden window is destroyed after 60 seconds.

## Where each limit is enforced

| Limit | Where |
| --- | --- |
| No run without permission for this exact agent and command | `orchestrator::start`, for every reason a run can start |
| One run at a time, also across two copies of the app | `Orchestrator`, and a lock file in the data folder |
| Time limit, and no first output within 2 minutes | `runner` |
| Stop, quit and crash end the agent and what it started | process group plus descendants (macOS, Linux), job object (Windows); a leftover from a crash is ended at the next start |
| Waiting time, power | `trigger::blocked` |
| Never as administrator | `orchestrator` (`elevated`) |
| No shell: programs start with an argument list | `runner`, `agent/presets.rs` |
| The interface can call only Freeboard's own commands | `app/permissions/app.toml`, `app/capabilities/`, the content policy in `app/tauri.conf.json` |

What the agent deletes is **not** limited by Freeboard. That is what the permission dialog says.
