//! The tray icon: a small boat, drawn here from the state, so every size and
//! menu bar colour is sharp. A dot asks, a ring turns during a run.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use freeboard_core::i18n::tr;
use freeboard_core::orchestrator::{Icon, Tray};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::windows;

pub const ID: &str = "freeboard";
const SIZE: u32 = if cfg!(windows) { 32 } else { 44 };
const FRAMES: u32 = 8;
const FRAME: Duration = Duration::from_millis(120);

pub struct Items {
    status: MenuItem<Wry>,
    open: MenuItem<Wry>,
    quit: MenuItem<Wry>,
    now: Mutex<Option<Tray>>,
    /// Counts states, so the turning ring of an old one stops.
    generation: AtomicU64,
}

type P = (f64, f64);

/// The boat of the prototype, on its 24 × 24 grid.
const BOAT: [(P, P); 9] = [
    ((3.0, 13.0), (21.0, 13.0)), ((21.0, 13.0), (18.5, 18.5)), ((18.5, 18.5), (5.5, 18.5)), ((5.5, 18.5), (3.0, 13.0)),
    ((8.0, 13.0), (8.0, 7.5)), ((8.0, 7.5), (13.5, 7.5)), ((13.5, 7.5), (16.0, 13.0)), ((11.0, 7.5), (11.0, 4.5)), ((3.0, 13.0), (8.0, 13.0)),
];

fn near(p: P, (a, b): (P, P)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

/// RGBA pixels. `ink` is the boat's colour; `turn` (0–1) turns the ring.
pub fn draw(icon: Icon, ink: [u8; 3], turn: f64, size: u32) -> Vec<u8> {
    const SS: u32 = 4;
    let dot = match icon {
        Icon::Low => Some([0xF5, 0xB4, 0x00]),
        Icon::Critical => Some([0xE5, 0x48, 0x4D]),
        Icon::Done => Some([0x2F, 0xA8, 0x74]),
        _ => None,
    };
    let running = icon == Icon::Running;
    let colour = |p: P| -> Option<[u8; 3]> {
        if let Some(c) = dot {
            let d = ((p.0 - 19.0).powi(2) + (p.1 - 5.5).powi(2)).sqrt();
            if d <= 4.6 {
                let tick = icon == Icon::Done && [((16.9, 5.6), (18.4, 7.1)), ((18.4, 7.1), (21.2, 4.0))].iter().any(|s| near(p, *s) <= 0.65);
                return Some(if tick { [255; 3] } else { c });
            }
            if d <= 6.1 {
                return None; // A gap, so the dot reads on any boat line.
            }
        }
        let mut q = p;
        if running {
            let (x, y) = (p.0 - 12.0, p.1 - 12.0);
            let angle = (y.atan2(x) / std::f64::consts::TAU - turn).rem_euclid(1.0);
            if (x.hypot(y) - 10.9).abs() <= 0.9 && angle < 0.7 {
                return Some(ink);
            }
            q = (x / 0.66 + 12.0, y / 0.66 + 11.6);
        }
        BOAT.iter().any(|s| near(q, *s) <= if running { 1.25 } else { 1.0 }).then_some(ink)
    };
    let mut px = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut sum, mut hits) = ([0u32; 3], 0u32);
            for i in 0..SS * SS {
                let at = |v: u32, s: u32| (v as f64 + (s as f64 + 0.5) / SS as f64) * 24.0 / size as f64;
                if let Some(c) = colour((at(x, i % SS), at(y, i / SS))) {
                    hits += 1;
                    (0..3).for_each(|k| sum[k] += c[k] as u32);
                }
            }
            px.extend(sum.map(|s| s.checked_div(hits).unwrap_or(0) as u8));
            px.push((hits * 255 / (SS * SS)) as u8);
        }
    }
    px
}

/// Whether the bar behind the icon is dark. On macOS that follows the
/// wallpaper as well as the theme, so the icon's own button is asked.
#[allow(unused_variables)]
fn dark_bar(app: &AppHandle) -> bool {
    #[cfg(target_os = "macos")]
    {
        let ask = |t: &tauri::tray::TrayIcon| {
            use objc2_app_kit::NSAppearanceCustomization;
            t.with_inner_tray_icon(|i| {
                let mtm = objc2::MainThreadMarker::new()?;
                let name = i.ns_status_item()?.button(mtm)?.effectiveAppearance().name();
                Some(name.to_string().contains("Dark"))
            })
            .ok()
            .flatten()
        };
        app.tray_by_id(ID).and_then(|t| ask(&t)).unwrap_or(false)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
        let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (mut light, mut len) = (0u32, 4u32);
        // SAFETY: NUL-terminated strings and a DWORD-sized buffer.
        unsafe {
            RegGetValueW(HKEY_CURRENT_USER, w(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(), w("SystemUsesLightTheme").as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut light as *mut u32 as *mut _, &mut len);
        }
        light == 0
    }
    #[cfg(target_os = "linux")]
    true
}

fn paint(app: &AppHandle, icon: Icon, frame: u32) {
    let Some(tray) = app.tray_by_id(ID) else { return };
    // A plain boat is a template image: macOS colours it itself.
    let template = cfg!(target_os = "macos") && matches!(icon, Icon::Idle | Icon::Running);
    let ink = match (template, cfg!(target_os = "linux")) {
        (true, _) => [0; 3],
        // Linux does not say how dark its panel is; this reads on both.
        (_, true) => [0x8C, 0x9B, 0xA1],
        _ if dark_bar(app) => [0xF2, 0xF6, 0xFA],
        _ => [0x1B, 0x2B, 0x3A],
    };
    let img = Image::new_owned(draw(icon, ink, frame as f64 / FRAMES as f64, SIZE), SIZE, SIZE);
    let _ = if template { tray.set_icon_templated(Some(img)) } else { tray.set_icon(Some(img)) };
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let (status, open, quit) = (item("status", "Freeboard")?, item("open", "Open Freeboard")?, item("quit", "Quit Freeboard")?);
    let menu = Menu::with_items(app, &[&status, &open, &PredefinedMenuItem::separator(app)?, &quit])?;
    TrayIconBuilder::with_id(ID)
        .icon_templated(Image::new_owned(draw(Icon::Idle, [0; 3], 0.0, SIZE), SIZE, SIZE))
        .tooltip("Freeboard")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, ev| {
            tracing::debug!("tray: {ev:?}");
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                windows::toggle_popover(tray.app_handle());
            }
        })
        .build(app)?;
    app.manage(Items { status, open, quit, now: Mutex::new(None), generation: AtomicU64::new(0) });
    Ok(())
}

/// Show a state. Main thread only.
pub fn show(app: &AppHandle, t: Tray) {
    let Some(items) = app.try_state::<Items>() else { return };
    let Some(tray) = app.tray_by_id(ID) else { return };
    let _ = tray.set_tooltip(Some(&t.tooltip));
    #[cfg(not(windows))]
    let _ = tray.set_title(t.title.as_deref());
    let _ = items.status.set_text(format!("{} · {}", tr(t.lang, "menu.status", &[]), t.tooltip));
    let _ = items.open.set_text(tr(t.lang, "act.open", &[]));
    let _ = items.quit.set_text(tr(t.lang, "menu.quit", &[]));
    let was = items.now.lock().unwrap().replace(t.clone()).map(|t| t.icon);
    if was == Some(t.icon) {
        return;
    }
    let gen = items.generation.fetch_add(1, Ordering::SeqCst) + 1;
    paint(app, t.icon, 0);
    // The ring turns only during a run. Tinted icons follow a theme change
    // within a few seconds; a plain one on macOS needs no timer at all.
    let every = match t.icon {
        Icon::Running => FRAME,
        Icon::Idle if !cfg!(windows) => return,
        _ => Duration::from_secs(5),
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for frame in 1.. {
            tokio::time::sleep(every).await;
            if app.state::<Items>().generation.load(Ordering::SeqCst) != gen {
                return;
            }
            windows::on_main(&app, move |a| {
                if a.state::<Items>().generation.load(Ordering::SeqCst) == gen {
                    paint(a, t.icon, frame % FRAMES);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_looks_different() {
        let all = [Icon::Idle, Icon::Low, Icon::Critical, Icon::Running, Icon::Done].map(|i| draw(i, [0; 3], 0.0, 44));
        for (i, a) in all.iter().enumerate() {
            assert_eq!(a.len(), 44 * 44 * 4);
            assert!(all.iter().skip(i + 1).all(|b| a != b));
        }
        assert_ne!(draw(Icon::Running, [0; 3], 0.0, 44), draw(Icon::Running, [0; 3], 0.5, 44));
        // The dot's middle is the dot's colour.
        let at = |px: &[u8], x: usize, y: usize| px[(y * 44 + x) * 4..][..4].to_vec();
        assert_eq!(at(&all[1], 35, 10), [0xF5, 0xB4, 0, 255]);
        if let Ok(dir) = std::env::var("FREEBOARD_ICON_DUMP") {
            all.iter().enumerate().for_each(|(i, p)| std::fs::write(format!("{dir}/{i}.rgba"), p).unwrap());
        }
    }
}
