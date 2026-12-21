//! Reads what Freeboard 1 kept (a SQLite file). The file is opened read-only
//! and left where it is, so going back to v1 finds everything as it was.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use crate::model::{Mode, OldRun, Settings, GB};
use crate::store::Point;

pub struct Migrated {
    pub settings: Settings,
    pub runs: Vec<OldRun>,
    pub history: Vec<Point>,
}

/// Folders macOS asks permission for, or that hold no projects.
const NOT_PROJECTS: [&str; 7] = ["Desktop", "Documents", "Downloads", "Pictures", "Movies", "Music", "Library"];

pub fn from_v1(db: &Path, total: Option<u64>) -> Option<Migrated> {
    if !db.exists() {
        return None;
    }
    let c = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    c.busy_timeout(std::time::Duration::from_secs(2)).ok()?;
    let rows: HashMap<String, Value> = {
        let mut q = c.prepare("SELECT key, value FROM settings").ok()?;
        let r = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).ok()?;
        r.flatten().filter_map(|(k, v)| Some((k, serde_json::from_str(&v).ok()?))).collect()
    };
    let history: Vec<Point> = query(&c, "SELECT at, free_bytes, total_bytes FROM free_space_samples WHERE volume = 'home' AND at > (SELECT MAX(at) FROM free_space_samples) - 2592000 ORDER BY at", |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64, r.get::<_, i64>(2)? as u64)));
    let runs = query(&c, "SELECT started_at, free_before, free_after FROM cleanup_runs WHERE free_after IS NOT NULL ORDER BY started_at DESC LIMIT 200", |r| Ok(OldRun { at: r.get(0)?, free_before: r.get::<_, i64>(1)? as u64, free_after: r.get::<_, i64>(2)? as u64 }));
    let total = total.or(history.last().map(|h| h.2));
    Some(Migrated { settings: convert(&rows, total), runs, history })
}

fn query<T>(c: &Connection, sql: &str, f: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>) -> Vec<T> {
    c.prepare(sql).and_then(|mut q| q.query_map([], f).map(|r| r.flatten().collect())).unwrap_or_default()
}

fn convert(rows: &HashMap<String, Value>, total: Option<u64>) -> Settings {
    let mut s = Settings { migrated_from_v1: true, ..Default::default() };
    let flag = |k: &str, d: bool| rows.get(k).and_then(Value::as_bool).unwrap_or(d);
    s.start_at_login = flag("startAtLogin", true);
    s.menu_bar_free_space = flag("menuBarFreeSpace", true);
    s.autopilot.notify = flag("notifications", true);
    if let Some(l) = rows.get("language").and_then(|v| serde_json::from_value(v.clone()).ok()) {
        s.language = l;
    }
    // Nobody gets an unattended run from an update.
    (s.autopilot.low_mode, s.autopilot.critical_mode) = (Mode::Ask, Mode::Ask);
    if let Some(total) = total.filter(|t| *t > 0) {
        let pct = |k: &str, d: u64| {
            let b = rows.get(k).and_then(Value::as_u64).unwrap_or(d);
            (b as f64 / total as f64 * 200.0).round() / 2.0
        };
        let low = pct("lowThresholdBytes", 20 * GB).clamp(1.0, 50.0);
        s.autopilot.low_pct = low;
        // A big disk can round both to one figure.
        s.autopilot.critical_pct = pct("criticalThresholdBytes", 8 * GB).clamp(0.5, low - 0.5);
        // Someone who kept 2.5% free does not want 30% of it deleted for.
        s.autopilot.target_pct = (low * 1.5 * 2.0).ceil() / 2.0;
    }
    let list = |k: &str| -> Vec<String> { rows.get(k).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default() };
    s.protected_extra = list("exclusions");
    let home = crate::env::home();
    s.project_roots = list("scanFolders")
        .into_iter()
        .filter(|p| {
            let p = Path::new(p);
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            p.is_absolute() && p != home && !name.starts_with('.') && !NOT_PROJECTS.contains(&name.as_str())
        })
        .collect();
    if s.autopilot.validate().is_err() {
        let d = Settings::default().autopilot;
        (s.autopilot.low_pct, s.autopilot.critical_pct, s.autopilot.target_pct) = (d.low_pct, d.critical_pct, d.target_pct);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn v1(dir: &Path, low: u64, critical: u64) {
        let c = Connection::open(dir.join("freeboard.db")).unwrap();
        c.execute_batch(include_str!("../tests/fixtures/v1-schema.sql")).unwrap();
        let folders = if cfg!(windows) { r#"["C:\\proj","C:\\Users\\a\\Documents","C:\\x\\.claude"]"# } else { r#"["/w/proj","/w/Documents","/w/.claude"]"# };
        for (k, v) in [("lowThresholdBytes", low.to_string()), ("criticalThresholdBytes", critical.to_string()), ("startAtLogin", "false".into()), ("language", "\"nl\"".into()), ("exclusions", "[\"/w/keep\"]".into()), ("scanFolders", folders.into()), ("goal", "\"all\"".into())] {
            c.execute("INSERT INTO settings VALUES (?1, ?2)", [k, &v]).unwrap();
        }
    }

    #[test]
    fn v1_settings_become_percentages_and_never_run_unattended() {
        let t = tempfile::tempdir().unwrap();
        v1(t.path(), 50 * GB, 8 * GB);
        let before = std::fs::read(t.path().join("freeboard.db")).unwrap();
        let st = Store::open(t.path().into()).unwrap();
        let s = st.load_settings(Some(500 * GB));
        let a = &s.autopilot;
        assert_eq!((a.low_pct, a.critical_pct, a.target_pct), (10.0, 1.5, 15.0));
        assert_eq!((a.low_mode, a.critical_mode), (Mode::Ask, Mode::Ask));
        assert!(s.migrated_from_v1 && !s.start_at_login && a.consent.is_none());
        assert_eq!((s.protected_extra.len(), s.project_roots.len()), (1, 1), "kept folders stay kept: {:?}", s.project_roots);
        assert_eq!(st.old_runs(), [OldRun { at: 200, free_before: 5, free_after: 9 }]);
        assert_eq!(st.history(), [(100, 40, 500)]);
        assert_eq!(std::fs::read(t.path().join("freeboard.db")).unwrap(), before, "v1's file is untouched");
        assert_eq!(st.load_settings(None), s, "converted once");
    }

    #[test]
    fn extreme_v1_lines_stay_valid() {
        for (low, critical, total) in [(500, 1, 256), (2, 1, 8000), (25, 8, 994), (60, 59, 120)] {
            let t = tempfile::tempdir().unwrap();
            v1(t.path(), low * GB, critical * GB);
            let a = from_v1(&t.path().join("freeboard.db"), Some(total * GB)).unwrap().settings.autopilot;
            a.validate().unwrap_or_else(|e| panic!("{low}/{critical} of {total}: {e}"));
        }
    }
}
