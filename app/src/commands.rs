//! What the interface may ask for. Each command passes straight to the core.

use freeboard_core::model::{AgentKind, SettingsPatch};
use freeboard_core::orchestrator::{Cmd, Orchestrator};
use serde_json::Value;
use tauri::{AppHandle, State};

use crate::updates::{self, UpdateStatus};
use crate::windows;

type Core<'a> = State<'a, Orchestrator>;
type Reply = Result<Value, String>;

macro_rules! pass {
    ($($name:ident($($arg:ident: $t:ty),*) => $cmd:expr;)*) => { $(
        #[tauri::command]
        pub async fn $name(core: Core<'_>, $($arg: $t),*) -> Reply {
            core.call($cmd).await
        }
    )* };
}

pass! {
    get_snapshot() => Cmd::Snapshot;
    set_autopilot(patch: SettingsPatch) => Cmd::Set(Box::new(patch));
    detect_agents() => Cmd::Detect;
    render_prompt(template: Option<String>) => Cmd::RenderPrompt(template);
    accept_yolo(agent: AgentKind, flag: String) => Cmd::AcceptYolo { agent, flag };
    revoke_yolo() => Cmd::RevokeYolo;
    run_now() => Cmd::RunNow;
    reply_run(id: String, text: String) => Cmd::Reply { id, text };
    stop_run() => Cmd::Stop;
    snooze(hours: u32) => Cmd::Snooze { hours };
    cancel_snooze() => Cmd::CancelSnooze;
    dismiss_pending() => Cmd::Dismiss;
    get_run(id: String, from: usize) => Cmd::GetRun { id, from };
}

// Windows are created from async commands: a sync one would run on the main
// thread and block the webview it is about to create.
#[tauri::command]
pub async fn open_main(app: AppHandle, view: String) {
    windows::on_main(&app, move |a| {
        windows::close_popover(a);
        windows::open_main(a, Some(&view));
    });
}
#[tauri::command]
pub fn take_view(app: AppHandle) -> Option<String> {
    windows::take_view(&app)
}
#[tauri::command]
pub async fn close_popover(app: AppHandle) {
    windows::on_main(&app, windows::close_popover);
}
#[tauri::command]
pub async fn fit_popover(app: AppHandle, height: f64) {
    windows::on_main(&app, move |a| windows::fit_popover(a, height));
}

#[tauri::command]
pub fn get_update(app: AppHandle) -> UpdateStatus {
    updates::status(&app)
}
#[tauri::command]
pub fn check_for_update(app: AppHandle) -> UpdateStatus {
    updates::check(&app)
}
#[tauri::command]
pub fn download_update(app: AppHandle) -> UpdateStatus {
    updates::download(&app)
}
#[tauri::command]
pub async fn restart_to_update(app: AppHandle, core: Core<'_>) -> Result<UpdateStatus, String> {
    // Installing would end the agent half-way.
    if !core.call(Cmd::Snapshot).await?["run"].is_null() {
        return Err("busy".into());
    }
    Ok(updates::install_and_restart(&app))
}
