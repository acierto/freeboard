//! Freeboard's core: watches free disk space, decides when a cleanup is due
//! and runs one coding agent with the person's prompt. No Tauri and no UI, so
//! everything here builds and tests on its own.

pub mod agent;
pub mod disk;
pub mod env;
pub mod i18n;
pub mod migrate;
pub mod model;
pub mod orchestrator;
pub mod prompt;
pub mod runner;
pub mod snapshot;
pub mod store;
pub mod trigger;
pub mod watcher;

#[cfg(unix)]
#[path = "proc_unix.rs"]
pub mod proc;
#[cfg(windows)]
#[path = "proc_win.rs"]
pub mod proc;
