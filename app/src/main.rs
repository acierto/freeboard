//! The desktop shell around `freeboard-core`: tray, windows, notifications.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod notify;
mod tray;
mod updates;
mod windows;

use std::sync::Arc;
use std::time::Duration;

use freeboard_core::orchestrator::{kill_active, Cmd, Config, Notice, Orchestrator, Shell, Tray};
use freeboard_core::store::{default_dir, Store};
use freeboard_core::watcher;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;

/// Start without a window. Used at login and by the updater; v1 passes these
/// flags to the version it installs, so they keep their names.
pub const TRAY_FLAG: &str = "--tray";
pub const AFTER_PID_FLAG: &str = "--after-pid";

struct Desktop(AppHandle);
impl Shell for Desktop {
    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.emit(event, payload);
    }
    fn tray(&self, t: Tray) {
        windows::on_main(&self.0, move |a| tray::show(a, t));
    }
    fn notify(&self, n: Notice) {
        windows::on_main(&self.0, move |a| notify::show(a, n));
    }
    fn autostart(&self, on: bool) {
        // A development copy never registers itself.
        if cfg!(debug_assertions) || std::env::var_os("FREEBOARD_DATA_DIR").is_some() {
            return;
        }
        let al = self.0.autolaunch();
        if let Err(e) = if on { al.enable() } else { al.disable() } {
            tracing::info!("open at login ({on}): {e}");
        }
    }
}

/// After an update the old copy may still be closing; wait for it, or the
/// single-instance check would hand over to it.
fn wait_for_previous() {
    let args: Vec<String> = std::env::args().collect();
    let Some(_pid) = args.iter().position(|a| a == AFTER_PID_FLAG).and_then(|i| args.get(i + 1)?.parse::<i32>().ok()) else { return };
    #[cfg(unix)]
    for _ in 0..150 {
        // SAFETY: signal 0 only checks that the process exists.
        if unsafe { libc::kill(_pid, 0) } != 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn log_to(dir: &std::path::Path) {
    use tracing_appender::rolling::{Builder, Rotation};
    let _ = std::fs::create_dir_all(dir.join("logs"));
    if let Ok(file) = Builder::new().rotation(Rotation::DAILY).filename_prefix("freeboard").filename_suffix("log").max_log_files(7).build(dir.join("logs")) {
        let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
        let _ = tracing_subscriber::fmt().with_env_filter(filter).with_writer(file).with_ansi(false).try_init();
    }
}

/// End a run first, then leave.
fn quit(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let core = app.state::<Orchestrator>().inner().clone();
        let _ = tokio::time::timeout(Duration::from_secs(12), core.call(Cmd::Quit)).await;
        app.exit(0);
    });
}

/// The menu bar menu: macOS needs it for copy and paste, and its own Quit
/// would not wait for the agent.
#[cfg(target_os = "macos")]
fn app_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem as P, Submenu};
    let quit = MenuItem::with_id(app, "quit", "Quit Freeboard", true, Some("Cmd+Q"))?;
    Menu::with_items(app, &[
        &Submenu::with_items(app, "Freeboard", true, &[&P::about(app, None, None)?, &P::separator(app)?, &P::hide(app, None)?, &P::separator(app)?, &quit])?,
        &Submenu::with_items(app, "Edit", true, &[&P::undo(app, None)?, &P::redo(app, None)?, &P::separator(app)?, &P::cut(app, None)?, &P::copy(app, None)?, &P::paste(app, None)?, &P::select_all(app, None)?])?,
        &Submenu::with_items(app, "Window", true, &[&P::minimize(app, None)?, &P::close_window(app, None)?])?,
    ])
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "macos")]
    {
        app.set_activation_policy(tauri::ActivationPolicy::Accessory);
        app.set_menu(app_menu(app.handle())?)?;
    }
    let dir = default_dir();
    let store = Store::open(dir.clone())?;
    log_to(&dir);
    let handle = app.handle().clone();
    tray::build(&handle)?;
    notify::init(&handle);
    let core = tauri::async_runtime::block_on(async {
        Orchestrator::spawn(Config {
            store,
            shell: Arc::new(Desktop(handle.clone())),
            disk: watcher::system(),
            home: freeboard_core::env::home(),
            step: Duration::from_secs(watcher::RUNNING),
            env: None,
            elevated: freeboard_core::env::elevated(),
            app_version: app.package_info().version.to_string(),
        })
    });
    let news = tauri::async_runtime::block_on(core.call(Cmd::Snapshot)).is_ok_and(|s| s["settings"]["migratedFromV1"] == true);
    app.manage(core);
    // After the update from v1 the window opens once, to say what changed.
    if news || !std::env::args().any(|a| a == TRAY_FLAG) {
        windows::open_main(&handle, None);
    }
    // For checks on a locked screen, where the tray can't be clicked.
    if cfg!(debug_assertions) && std::env::args().any(|a| a == "--popover") {
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            windows::on_main(&handle, windows::open_popover);
        });
    }
    Ok(())
}

fn main() {
    // WebKitGTK shows a blank window where GPU buffers can't be shared
    // (virtual machines, some NVIDIA drivers). No thread runs yet.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    wait_for_previous();
    let mut builder = tauri::Builder::default();
    // A copy with its own data folder is a test copy and may run alongside.
    if std::env::var_os("FREEBOARD_DATA_DIR").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|a| a == TRAY_FLAG) {
                windows::open_main(app, None);
            }
        }));
    }
    let app = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec![TRAY_FLAG])))
        .manage(updates::Updates::new())
        .manage(windows::Windows::default())
        .setup(setup)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "open" => windows::open_main(app, None),
            "status" => windows::open_popover(app),
            "quit" => quit(app),
            _ => {}
        })
        .on_window_event(|w, ev| match ev {
            WindowEvent::CloseRequested { api, .. } if w.label() == windows::MAIN => {
                api.prevent_close();
                windows::hide_main(w.app_handle());
            }
            WindowEvent::Focused(false) if w.label() == windows::POPOVER => windows::close_popover(w.app_handle()),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot, commands::set_autopilot, commands::detect_agents, commands::render_prompt, commands::accept_yolo, commands::revoke_yolo,
            commands::run_now, commands::reply_run, commands::stop_run, commands::snooze, commands::cancel_snooze, commands::dismiss_pending, commands::get_run,
            commands::open_main, commands::take_view, commands::close_popover, commands::fit_popover,
            commands::get_update, commands::check_for_update, commands::download_update, commands::restart_to_update,
        ])
        .build(tauri::generate_context!())
        .expect("Freeboard could not start");
    app.run(|app, ev| match ev {
        // Losing the last window is not quitting.
        RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => windows::open_main(app, None),
        // Logging out or a forced end: no time to be polite.
        RunEvent::Exit => {
            let _ = app;
            kill_active();
        }
        _ => {}
    });
}
