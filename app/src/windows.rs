//! The main window and the popover under the tray icon.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

pub const MAIN: &str = "main";
pub const POPOVER: &str = "popover";

/// A hidden webview is dropped after this long; the core keeps running.
const DROP_AFTER: Duration = Duration::from_secs(60);
/// A 360 px card in a transparent window with room for its shadow.
const WIDTH: f64 = 392.0;
const PAD: f64 = 30.0;
const MAX_CARD: f64 = 640.0;

#[derive(Default)]
pub struct Windows {
    view: Mutex<Option<String>>,
    /// Counts opens and closes, so an old timer does nothing.
    generation: AtomicU64,
    closed: Mutex<Option<Instant>>,
}

pub fn on_main(app: &AppHandle, f: impl FnOnce(&AppHandle) + Send + 'static) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || f(&a));
}

pub fn take_view(app: &AppHandle) -> Option<String> {
    app.state::<Windows>().view.lock().unwrap().take()
}

pub fn open_main(app: &AppHandle, view: Option<&str>) {
    let st = app.state::<Windows>();
    st.generation.fetch_add(1, Ordering::SeqCst);
    if let Some(v) = view {
        *st.view.lock().unwrap() = Some(v.to_string());
    }
    let win = app.get_webview_window(MAIN).map(Ok).unwrap_or_else(|| {
        WebviewWindowBuilder::new(app, MAIN, WebviewUrl::default()).title("Freeboard").inner_size(1060.0, 820.0).min_inner_size(360.0, 480.0).build()
    });
    match win {
        Ok(w) => {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            let _ = app.emit_to(MAIN, "navigate", ());
        }
        Err(e) => tracing::error!("could not open the window: {e}"),
    }
}

/// Closing the window hides it; Freeboard stays in the tray.
pub fn hide_main(app: &AppHandle) {
    let Some(w) = app.get_webview_window(MAIN) else { return };
    let _ = w.hide();
    let gen = app.state::<Windows>().generation.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(DROP_AFTER).await;
        on_main(&app, move |a| {
            if a.state::<Windows>().generation.load(Ordering::SeqCst) == gen {
                if let Some(w) = a.get_webview_window(MAIN) {
                    let _ = w.destroy();
                }
            }
        });
    });
}

/// Where the tray icon is, in physical pixels: its middle and lower edge.
fn tray_anchor(app: &AppHandle) -> Option<PhysicalPosition<f64>> {
    let r = app.tray_by_id(crate::tray::ID)?.rect().ok()??;
    let (p, s) = (r.position.to_physical::<f64>(1.0), r.size.to_physical::<f64>(1.0));
    (s.width > 0.0).then(|| PhysicalPosition::new(p.x + s.width / 2.0, p.y + s.height))
}

pub fn toggle_popover(app: &AppHandle) {
    // The click that closes it (by taking its focus) must not open it again.
    let just = app.state::<Windows>().closed.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(300));
    if app.get_webview_window(POPOVER).is_some() {
        close_popover(app);
    } else if !just {
        open_popover(app);
    }
}

pub fn open_popover(app: &AppHandle) {
    crate::notify::clear();
    if let Some(w) = app.get_webview_window(POPOVER) {
        let _ = w.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, POPOVER, WebviewUrl::App("index.html#popover".into()))
        .title("Freeboard")
        .inner_size(WIDTH, 260.0)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build();
    let win = match built {
        Ok(w) => w,
        Err(e) => return tracing::error!("could not open the popover: {e}"),
    };
    let anchor = tray_anchor(app);
    let monitor = anchor.and_then(|p| app.monitor_from_point(p.x, p.y - 2.0).ok().flatten()).or_else(|| app.primary_monitor().ok().flatten());
    if let Some(m) = monitor {
        let k = m.scale_factor();
        let area = m.work_area();
        let (x0, y0) = (area.position.x as f64, area.position.y as f64);
        let (w, h) = (area.size.width as f64, area.size.height as f64);
        let (pw, ph) = (WIDTH * k, 260.0 * k);
        // Without a position (Linux trays): the corner where trays live.
        let p = anchor.unwrap_or(PhysicalPosition::new(x0 + w, y0));
        let x = (p.x - pw / 2.0).clamp(x0, (x0 + w - pw).max(x0));
        let below = p.y - m.position().y as f64 <= m.size().height as f64 / 2.0;
        let _ = win.set_position(PhysicalPosition::new(x, if below { y0.max(p.y) } else { y0 + h - ph }));
    }
    let _ = win.show();
    let _ = win.set_focus();
}

/// Fit the window to its card. Above a taskbar the lower edge stays put.
pub fn fit_popover(app: &AppHandle, card: f64) {
    let Some(win) = app.get_webview_window(POPOVER) else { return };
    let (Ok(pos), Ok(size), Ok(k), Ok(Some(m))) = (win.outer_position(), win.outer_size(), win.scale_factor(), win.current_monitor()) else { return };
    let h = card.clamp(80.0, MAX_CARD) + PAD;
    let grown = (h * k).round() - size.height as f64;
    if grown.abs() < 1.0 {
        return;
    }
    let low = (pos.y + size.height as i32 / 2 - m.position().y) as f64 > m.size().height as f64 / 2.0;
    let _ = win.set_size(tauri::LogicalSize::new(WIDTH, h));
    if low {
        let _ = win.set_position(PhysicalPosition::new(pos.x as f64, pos.y as f64 - grown));
    }
}

pub fn close_popover(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(POPOVER) {
        *app.state::<Windows>().closed.lock().unwrap() = Some(Instant::now());
        let _ = w.destroy();
    }
}
