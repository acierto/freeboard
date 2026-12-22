//! Everything Freeboard keeps, as JSON in its data folder. Files are written
//! beside the old one and then renamed, so a crash never leaves half a file.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::model::{Exit, OldRun, RunRecord, Settings, TranscriptLine};
use crate::trigger::State;

const APP_ID: &str = "app.freeboard.desktop";
pub const KEEP_DAYS: i64 = 30;
pub const KEEP_RECORDS: usize = 200;
/// The chart needs one point an hour.
pub const HISTORY_STEP: i64 = 3600;
pub const PAGE: usize = 500;

/// (unix seconds, free bytes, total bytes)
pub type Point = (i64, u64, u64);

/// The app data folder, the same one v1 used. FREEBOARD_DATA_DIR moves it for
/// development, so a test copy never touches real settings.
pub fn default_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("FREEBOARD_DATA_DIR") {
        return d.into();
    }
    let home = crate::env::home();
    let abs = |v: &str| std::env::var_os(v).map(PathBuf::from).filter(|p| p.is_absolute());
    let base = match std::env::consts::OS {
        "macos" => home.join("Library/Application Support"),
        "windows" => abs("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming")),
        _ => abs("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")),
    };
    base.join(APP_ID)
}

/// A new file only this user can read.
pub fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(path)
}

fn create_dir(path: &Path) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(path)
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = create_private(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

#[derive(Clone)]
pub struct Store {
    pub dir: PathBuf,
}

impl Store {
    pub fn open(dir: PathBuf) -> std::io::Result<Store> {
        create_dir(&dir.join("runs"))?;
        Ok(Store { dir })
    }

    fn read<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let path = self.dir.join(name);
        let text = std::fs::read_to_string(&path).ok()?;
        match serde_json::from_str(&text) {
            Ok(v) => Some(v),
            Err(e) => {
                // Kept for a look, not silently overwritten.
                tracing::warn!("{name} is not readable ({e}); starting afresh");
                let _ = std::fs::rename(&path, path.with_extension("bad"));
                None
            }
        }
    }

    fn write<T: Serialize>(&self, name: &str, v: &T) {
        let r = serde_json::to_vec_pretty(v).map_err(std::io::Error::other).and_then(|b| write_atomic(&self.dir.join(name), &b));
        if let Err(e) = r {
            tracing::error!("could not save {name}: {e}");
        }
    }

    /// Saved settings; else v1's, converted; else the defaults.
    pub fn load_settings(&self, total: Option<u64>) -> Settings {
        let had = self.dir.join("settings.json").exists();
        if let Some(mut s) = self.read::<Settings>("settings.json") {
            if s.autopilot.validate().is_err() {
                // Keep who may run and how, but only with lines that make sense.
                let d = Settings::default().autopilot;
                (s.autopilot.low_pct, s.autopilot.critical_pct, s.autopilot.target_pct, s.autopilot.limit_min, s.autopilot.cooldown_h) = (d.low_pct, d.critical_pct, d.target_pct, d.limit_min, d.cooldown_h);
                s.autopilot.prompt = s.autopilot.prompt.filter(|p| p.len() <= crate::model::MAX_PROMPT);
            }
            // A file edited by hand cannot allow what was never shown.
            if !crate::agent::consent_ok(&s.autopilot) {
                s.autopilot.consent = None;
            }
            return s;
        }
        let old = (!had).then(|| crate::migrate::from_v1(&self.dir.join("freeboard.db"), total)).flatten();
        let s = match old {
            Some(m) => {
                self.write("v1-logbook.json", &m.runs);
                self.write("history.json", &m.history);
                m.settings
            }
            None => Settings::default(),
        };
        self.save_settings(&s);
        s
    }

    pub fn save_settings(&self, s: &Settings) {
        self.write("settings.json", s);
    }
    pub fn load_state(&self) -> State {
        self.read("state.json").unwrap_or_default()
    }
    pub fn save_state(&self, s: &State) {
        self.write("state.json", s);
    }
    pub fn old_runs(&self) -> Vec<OldRun> {
        self.read("v1-logbook.json").unwrap_or_default()
    }
    pub fn history(&self) -> Vec<Point> {
        self.read("history.json").unwrap_or_default()
    }
    pub fn save_history(&self, h: &[Point]) {
        self.write("history.json", &h);
    }

    pub fn run_dir(&self, id: &str) -> PathBuf {
        self.dir.join("runs").join(id)
    }

    pub fn create_run(&self, id: &str, prompt: &str) -> std::io::Result<PathBuf> {
        let d = self.run_dir(id);
        create_dir(&d)?;
        write_atomic(&d.join("prompt.md"), prompt.as_bytes())?;
        Ok(d)
    }

    pub fn create_dir_for(&self, id: &str) -> std::io::Result<()> {
        create_dir(&self.run_dir(id))
    }

    pub fn save_run(&self, r: &RunRecord) {
        self.write(&format!("runs/{}/run.json", r.id), r);
    }

    /// Run records, newest first (ids sort by time).
    pub fn runs(&self) -> Vec<RunRecord> {
        let mut ids: Vec<String> = std::fs::read_dir(self.dir.join("runs")).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|i| valid_id(i)).collect();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        ids.iter().filter_map(|i| self.read(&format!("runs/{i}/run.json"))).collect()
    }

    /// Runs a crash cut short: end what is left of the agent and say so.
    pub fn recover(&self, runs: &mut [RunRecord]) {
        for r in runs.iter_mut().filter(|r| r.ended_at.is_none()) {
            if let (Some(p), Some(t)) = (r.pid, r.pid_started) {
                if crate::proc::kill_leftover(p, t) {
                    tracing::warn!("ended the agent left running by run {}", r.id);
                }
            }
            r.exit = Some(Exit::Interrupted);
            r.ended_at = Some(r.started_at);
            self.save_run(r);
        }
    }

    /// Drop transcripts and prompts after 30 days, and records beyond the
    /// newest 200 that are that old.
    pub fn prune(&self, runs: &mut Vec<RunRecord>, now: i64) {
        let old = |r: &RunRecord| r.started_at < now - KEEP_DAYS * 86400;
        for (i, r) in runs.iter().enumerate().filter(|(_, r)| old(r)) {
            let d = self.run_dir(&r.id);
            if i >= KEEP_RECORDS {
                let _ = std::fs::remove_dir_all(&d);
            } else {
                let _ = std::fs::remove_file(d.join("transcript.jsonl"));
                let _ = std::fs::remove_file(d.join("prompt.md"));
            }
        }
        let mut i = 0;
        runs.retain(|r| {
            i += 1;
            i <= KEEP_RECORDS || !old(r)
        });
    }

    pub fn whole_transcript(&self, id: &str) -> Vec<TranscriptLine> {
        std::fs::read_to_string(self.run_dir(id).join("transcript.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    /// One page of a transcript, and whether there is more.
    pub fn transcript(&self, id: &str, from: usize) -> (Vec<TranscriptLine>, bool) {
        if !valid_id(id) {
            return (vec![], false);
        }
        let Ok(f) = std::fs::File::open(self.run_dir(id).join("transcript.jsonl")) else { return (vec![], false) };
        let mut l: Vec<_> = std::io::BufReader::new(f).lines().map_while(Result::ok).skip(from).take(PAGE + 1).filter_map(|l| serde_json::from_str(&l).ok()).collect();
        let more = l.len() > PAGE;
        l.truncate(PAGE);
        (l, more)
    }

    /// Held for the life of a run, so a second copy of the app cannot start
    /// another. The system lets go of it if Freeboard dies.
    pub fn lock(&self) -> Option<std::fs::File> {
        let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(self.dir.join("run.lock")).ok()?;
        f.try_lock().ok().map(|_| f)
    }
}

/// Ids come back from the interface; only a ULID may become a folder name.
pub fn valid_id(id: &str) -> bool {
    id.len() == 26 && id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AgentKind, Reason};

    fn store() -> (tempfile::TempDir, Store) {
        let t = tempfile::tempdir().unwrap();
        let s = Store::open(t.path().into()).unwrap();
        (t, s)
    }
    fn record(id: String, at: i64) -> RunRecord {
        RunRecord { v: 1, id, agent: AgentKind::Codex, agent_name: "Codex".into(), reason: Reason::Manual, started_at: at, ended_at: Some(at), free_before: 1, free_after: Some(2), total: 10, exit: Some(Exit::Done), code: Some(0), error: None, categories: Default::default(), pid: None, pid_started: None, session: None, last_words: None, reply_to: None }
    }

    #[test]
    fn a_crash_between_write_and_rename_keeps_the_old_file() {
        let (_t, s) = store();
        s.save_settings(&Settings { start_at_login: false, ..Default::default() });
        std::fs::write(s.dir.join("settings.tmp"), "{\"half").unwrap();
        assert!(!s.load_settings(None).start_at_login);
    }

    #[test]
    fn unreadable_settings_are_set_aside_and_never_allow_a_run() {
        let (_t, s) = store();
        std::fs::write(s.dir.join("settings.json"), "{oops").unwrap();
        assert!(s.load_settings(None).autopilot.consent.is_none());
        assert!(s.dir.join("settings.bad").exists());
        let forged = r#"{"autopilot":{"agent":"codex","consent":{"agent":"codex","flag":"--other","version":1,"at":1},"lowPct":90}}"#;
        std::fs::write(s.dir.join("settings.json"), forged).unwrap();
        let l = s.load_settings(None);
        assert_eq!((l.autopilot.agent, l.autopilot.low_pct, l.autopilot.consent), (AgentKind::Codex, 20.0, None));
    }

    #[test]
    fn pruning_keeps_records_but_not_old_transcripts() {
        let (_t, s) = store();
        let now = 100 * 86400;
        let mut runs = vec![];
        for i in 0..KEEP_RECORDS + 3 {
            let at = if i < 2 { now } else { 86400 };
            let r = record(format!("{:026}", 900 - i), at);
            s.create_run(&r.id, "p").unwrap();
            s.save_run(&r);
            runs.push(r);
        }
        s.prune(&mut runs, now);
        assert_eq!((runs.len(), s.runs().len()), (KEEP_RECORDS, KEEP_RECORDS));
        assert!(s.run_dir(&runs[0].id).join("prompt.md").exists());
        assert!(!s.run_dir(&runs[5].id).join("prompt.md").exists());
    }

    #[test]
    fn ids_cannot_leave_the_folder() {
        let (_t, s) = store();
        assert!(!valid_id("../../../../../../etc/passw"));
        assert!(valid_id(&ulid::Ulid::new().to_string()));
        assert!(s.transcript("../x", 0).0.is_empty());
    }

    #[test]
    fn one_lock_at_a_time() {
        let (_t, s) = store();
        let a = s.lock().unwrap();
        assert!(s.lock().is_none());
        drop(a);
        assert!(s.lock().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let (_t, s) = store();
        s.create_run(&"0".repeat(26), "secret").unwrap();
        let m = std::fs::metadata(s.run_dir(&"0".repeat(26)).join("prompt.md")).unwrap();
        assert_eq!(m.permissions().mode() & 0o777, 0o600);
    }
}
