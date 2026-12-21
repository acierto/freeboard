//! Notifications, with Run now and Snooze buttons on a question. A click
//! elsewhere opens the popover, or the finished run.

use freeboard_core::orchestrator::{Cmd, Notice, Orchestrator};
use tauri::{AppHandle, Manager};

use crate::windows;

const RUN: &str = "run";
const SNOOZE: &str = "snooze";

/// What was clicked. `run` is the finished run the notification was about.
fn clicked(app: &AppHandle, action: &str, run: Option<String>) {
    let app = app.clone();
    let action = action.to_string();
    tauri::async_runtime::spawn(async move {
        let core = app.state::<Orchestrator>().inner().clone();
        match action.as_str() {
            RUN => {
                // Without permission or an agent the window explains why.
                if let Err(e) = core.call(Cmd::RunNow).await {
                    let view = match e.as_str() {
                        "no_consent" => "consent",
                        "agent_missing" => "auto",
                        _ => "home",
                    };
                    windows::on_main(&app, move |a| windows::open_main(a, Some(view)));
                }
            }
            SNOOZE => {
                let _ = core.call(Cmd::Snooze { hours: 1 }).await;
            }
            _ => windows::on_main(&app, move |a| match run {
                Some(id) => windows::open_main(a, Some(&format!("run:{id}"))),
                None => windows::open_popover(a),
            }),
        }
    });
}

#[cfg(target_os = "macos")]
mod os {
    use super::*;
    use block2::{DynBlock, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, AnyThread, DefinedClass};
    use objc2_foundation::{NSArray, NSBundle, NSError, NSSet, NSString};
    use objc2_user_notifications::*;

    const ASK: &str = "ask";

    struct Ivars(AppHandle);
    define_class!(
        // SAFETY: NSObject has no subclassing rules and Ivars needs no drop order.
        #[unsafe(super(NSObject))]
        #[name = "FreeboardNotifications"]
        #[ivars = Ivars]
        struct Delegate;
        unsafe impl NSObjectProtocol for Delegate {}
        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(&self, _c: &UNUserNotificationCenter, _n: &UNNotification, done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
                done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
            }
            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(&self, _c: &UNUserNotificationCenter, r: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
                let action = r.actionIdentifier().to_string();
                let id = r.notification().request().identifier().to_string();
                clicked(&self.ivars().0, &action, id.strip_prefix("run:").map(String::from));
                done.call(());
            }
        }
    );

    /// None outside an app bundle (`cargo run`), where the system aborts.
    fn center() -> Option<Retained<UNUserNotificationCenter>> {
        let app = NSBundle::mainBundle().bundlePath().to_string().ends_with(".app");
        app.then(UNUserNotificationCenter::currentNotificationCenter)
    }

    pub fn init(app: &AppHandle) {
        let Some(c) = center() else { return };
        let d = Delegate::alloc().set_ivars(Ivars(app.clone()));
        let d: Retained<Delegate> = unsafe { msg_send![super(d), init] };
        c.setDelegate(Some(ProtocolObject::from_ref(&*d)));
        std::mem::forget(d); // The centre keeps only a weak reference.
        let done = RcBlock::new(|ok: Bool, e: *mut NSError| {
            // SAFETY: null or a valid error for the length of the call.
            let why = unsafe { e.as_ref() }.map(|e| e.localizedDescription().to_string());
            tracing::info!("notifications allowed: {} {}", ok.as_bool(), why.unwrap_or_default());
        });
        c.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &done);
    }

    pub fn show(_app: &AppHandle, n: Notice) {
        let Some(c) = center() else { return tracing::info!("notification: {} {}", n.title, n.body) };
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&n.title));
        content.setBody(&NSString::from_str(&n.body));
        if let Some((run, snooze)) = &n.actions {
            let act = |id: &str, title: &str| UNNotificationAction::actionWithIdentifier_title_options(&NSString::from_str(id), &NSString::from_str(title), UNNotificationActionOptions::empty());
            let cat = UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(&NSString::from_str(ASK), &NSArray::from_retained_slice(&[act(RUN, run), act(SNOOZE, snooze)]), &NSArray::new(), UNNotificationCategoryOptions::empty());
            c.setNotificationCategories(&NSSet::from_retained_slice(&[cat]));
            content.setCategoryIdentifier(&NSString::from_str(ASK));
        }
        // One id per kind: a newer question replaces the older one.
        let id = n.run.map_or(if n.actions.is_some() { ASK.into() } else { "started".to_string() }, |r| format!("run:{r}"));
        let req = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&id), &content, None);
        c.addNotificationRequest_withCompletionHandler(&req, None);
    }

    pub fn clear() {
        if let Some(c) = center() {
            c.removeAllDeliveredNotifications();
        }
    }
}

#[cfg(target_os = "linux")]
mod os {
    use super::*;
    use std::sync::Mutex;

    static OPEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

    pub fn init(_: &AppHandle) {}
    pub fn show(app: &AppHandle, n: Notice) {
        let app = app.clone();
        // Waits for the click, so it gets a thread of its own.
        std::thread::spawn(move || {
            let mut m = notify_rust::Notification::new();
            m.appname("Freeboard").summary(&n.title).body(&n.body).icon("freeboard").action("default", "Freeboard");
            if let Some((run, snooze)) = &n.actions {
                m.action(RUN, run).action(SNOOZE, snooze);
            }
            match m.show() {
                Ok(h) => {
                    OPEN.lock().unwrap().push(h.id());
                    h.wait_for_action(|a| {
                        if a != "__closed" {
                            clicked(&app, a, n.run.clone());
                        }
                    });
                }
                Err(e) => tracing::warn!("no notification: {e}"),
            }
        });
    }
    pub fn clear() {
        let ids = std::mem::take(&mut *OPEN.lock().unwrap());
        std::thread::spawn(move || {
            for id in ids {
                // Replacing with one that expires at once takes it away.
                let _ = notify_rust::Notification::new().id(id).summary("Freeboard").timeout(1).show();
            }
        });
    }
}

#[cfg(windows)]
mod os {
    use super::*;
    use tauri_winrt_notification::Toast;

    pub fn init(_: &AppHandle) {}
    pub fn show(app: &AppHandle, n: Notice) {
        // The installer registers this id with the Start menu shortcut.
        let mut t = Toast::new(&app.config().identifier).title(&n.title).text1(&n.body);
        if let Some((run, snooze)) = &n.actions {
            t = t.add_button(run, RUN).add_button(snooze, SNOOZE);
        }
        let (app, run) = (app.clone(), n.run.clone());
        let t = t.on_activated(move |a| {
            clicked(&app, a.as_deref().unwrap_or(""), run.clone());
            Ok(())
        });
        if let Err(e) = t.show() {
            tracing::warn!("no notification: {e}");
        }
    }
    pub fn clear() {}
}

pub use os::{clear, init, show};
