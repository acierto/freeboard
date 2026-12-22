//! Types shared by the services and mirrored by `ui/src/lib/types.ts`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Decimal, as Finder and disk makers count.
pub const GB: u64 = 1_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSample {
    pub free: u64,
    pub total: u64,
    /// Unix seconds.
    pub at: i64,
    #[serde(default)]
    pub on_battery: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Line {
    Low,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Ask,
    Run,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    Claude,
    Codex,
    Gemini,
    Deepseek,
    Custom,
}

impl AgentKind {
    pub const ALL: [AgentKind; 5] = [AgentKind::Claude, AgentKind::Codex, AgentKind::Gemini, AgentKind::Deepseek, AgentKind::Custom];
}

/// Permission to run one agent without it asking. It covers exactly what was
/// shown: another agent, another flag or another custom command needs a new one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Consent {
    pub agent: AgentKind,
    /// What was shown in the dialog: the flag, or the whole custom command.
    pub flag: String,
    pub version: u32,
    pub at: i64,
}

/// Raised when what a preset's flag does changes, so people are asked again.
pub const CONSENT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Autopilot {
    pub agent: AgentKind,
    pub custom_command: String,
    /// None: the newest default prompt in the language in use.
    pub prompt: Option<String>,
    pub low_pct: f64,
    pub critical_pct: f64,
    pub target_pct: f64,
    pub low_mode: Mode,
    pub critical_mode: Mode,
    pub limit_min: u32,
    pub cooldown_h: u32,
    pub only_on_power: bool,
    pub notify: bool,
    pub consent: Option<Consent>,
}

pub const DEFAULT_CUSTOM: &str = "aider --yes-always --message-file {prompt_file}";
pub const LIMITS_MIN: [u32; 5] = [10, 20, 30, 45, 60];
pub const COOLDOWNS_H: [u32; 5] = [1, 2, 6, 12, 24];
pub const MAX_PROMPT: usize = 64 * 1024;

impl Default for Autopilot {
    fn default() -> Self {
        Autopilot {
            agent: AgentKind::Claude,
            custom_command: DEFAULT_CUSTOM.into(),
            prompt: None,
            low_pct: 20.0,
            critical_pct: 5.0,
            target_pct: 30.0,
            low_mode: Mode::Ask,
            critical_mode: Mode::Run,
            limit_min: 20,
            cooldown_h: 6,
            only_on_power: false,
            notify: true,
            consent: None,
        }
    }
}

impl Autopilot {
    pub fn line_bytes(&self, line: Line, total: u64) -> u64 {
        let pct = match line {
            Line::Low => self.low_pct,
            Line::Critical => self.critical_pct,
        };
        pct_bytes(pct, total)
    }

    pub fn mode(&self, line: Line) -> Mode {
        match line {
            Line::Low => self.low_mode,
            Line::Critical => self.critical_mode,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let ok = |v: f64| v.is_finite();
        if !(ok(self.low_pct) && ok(self.critical_pct) && ok(self.target_pct)) {
            return Err("a line is not a number".into());
        }
        if !(0.5 <= self.critical_pct && self.critical_pct < self.low_pct && self.low_pct <= 50.0) {
            return Err("lines must satisfy 0.5 <= critical < low <= 50".into());
        }
        if !(self.target_pct > self.low_pct && self.target_pct <= 60.0) {
            return Err("the target must be above the Low line and at most 60%".into());
        }
        if !LIMITS_MIN.contains(&self.limit_min) || !COOLDOWNS_H.contains(&self.cooldown_h) {
            return Err("unknown time limit or wait".into());
        }
        if self.prompt.as_ref().is_some_and(|p| p.len() > MAX_PROMPT) || self.custom_command.len() > 4096 {
            return Err("the prompt or command is too long".into());
        }
        Ok(())
    }
}

pub fn pct_bytes(pct: f64, total: u64) -> u64 {
    (pct / 100.0 * total as f64) as u64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    System,
    En,
    Nl,
    De,
    Fr,
    Es,
}

impl Language {
    pub fn code(self) -> Option<&'static str> {
        Some(match self {
            Language::System => return None,
            Language::En => "en",
            Language::Nl => "nl",
            Language::De => "de",
            Language::Fr => "fr",
            Language::Es => "es",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub v: u32,
    pub autopilot: Autopilot,
    pub language: Language,
    pub start_at_login: bool,
    pub menu_bar_free_space: bool,
    /// Where a CLI is, when it is not on the PATH.
    pub agent_paths: BTreeMap<AgentKind, String>,
    /// Folders to leave alone, from the user or from v1; they join `{protected}`.
    pub protected_extra: Vec<String>,
    /// Project folders for the size list, besides the usual names.
    pub project_roots: Vec<String>,
    /// Shows "What's new" once after updating from v1.
    pub migrated_from_v1: bool,
}

pub const SETTINGS_V: u32 = 2;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            v: SETTINGS_V,
            autopilot: Autopilot::default(),
            language: Language::System,
            start_at_login: true,
            menu_bar_free_space: true,
            agent_paths: BTreeMap::new(),
            protected_extra: Vec::new(),
            project_roots: Vec::new(),
            migrated_from_v1: false,
        }
    }
}

/// What the interface may change. Consent is not here: it has its own commands.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsPatch {
    pub agent: Option<AgentKind>,
    pub custom_command: Option<String>,
    /// Some(None) goes back to the default prompt.
    #[serde(default, deserialize_with = "some")]
    pub prompt: Option<Option<String>>,
    pub low_pct: Option<f64>,
    pub critical_pct: Option<f64>,
    pub target_pct: Option<f64>,
    pub low_mode: Option<Mode>,
    pub critical_mode: Option<Mode>,
    pub limit_min: Option<u32>,
    pub cooldown_h: Option<u32>,
    pub only_on_power: Option<bool>,
    pub notify: Option<bool>,
    pub language: Option<Language>,
    pub start_at_login: Option<bool>,
    pub menu_bar_free_space: Option<bool>,
    pub agent_paths: Option<BTreeMap<AgentKind, String>>,
    /// A new entry must be a folder that exists; `~/` is allowed.
    pub protected_extra: Option<Vec<String>>,
    pub migrated_from_v1: Option<bool>,
}

fn some<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

/// A typed folder as a full path. A typo would protect nothing, so it must exist.
fn folder(typed: &str) -> Result<String, String> {
    let typed = typed.trim();
    let path = match typed.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(std::path::is_separator) => crate::env::home().join(rest.trim_start_matches(std::path::is_separator)),
        _ => typed.into(),
    };
    if !path.is_absolute() || !path.is_dir() {
        return Err("no_folder".into());
    }
    // Without a trailing separator, so the same folder is listed once.
    Ok(path.components().collect::<std::path::PathBuf>().display().to_string())
}

impl Settings {
    pub fn apply(&self, p: SettingsPatch) -> Result<Settings, String> {
        let mut s = self.clone();
        macro_rules! set { ($t:expr; $($f:ident),*) => { $( if let Some(v) = p.$f { $t.$f = v; } )* } }
        set!(s.autopilot; agent, custom_command, prompt, low_pct, critical_pct, target_pct, low_mode, critical_mode, limit_min, cooldown_h, only_on_power, notify);
        set!(s; language, start_at_login, menu_bar_free_space, agent_paths, migrated_from_v1);
        if let Some(list) = p.protected_extra {
            s.protected_extra.clear();
            for f in list {
                // A folder already listed may be on a disk that is not connected now.
                let f = if self.protected_extra.contains(&f) { f } else { folder(&f)? };
                if !s.protected_extra.contains(&f) {
                    s.protected_extra.push(f);
                }
            }
        }
        s.autopilot.validate()?;
        // Consent covers one agent and one flag; anything else starts over.
        if !crate::agent::consent_ok(&s.autopilot) {
            s.autopilot.consent = None;
        }
        Ok(s)
    }
}

/// Why a run started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    Manual,
    LowAsked,
    CriticalAsked,
    LowAuto,
    CriticalAuto,
}

/// Why an automatic run became a question instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Note {
    NoConsent,
    AgentMissing,
    #[serde(rename_all = "camelCase")]
    Cooldown { ago_min: u32, wait_h: u32 },
    OnBattery,
    RunFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exit {
    Done,
    Failed,
    Stopped,
    Timeout,
    WaitingInput,
    KilledOnQuit,
    /// Freeboard itself ended during the run (crash, power cut).
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Docker,
    Xcode,
    Models,
    Caches,
    Projects,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineKind {
    /// Freeboard, or the CLI's own bookkeeping.
    Info,
    Say,
    Cmd,
    Out,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptLine {
    /// Seconds since the run started.
    pub t: u32,
    pub kind: LineKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gb: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cat: Option<Category>,
    /// The agent stated this figure itself ("FREED 4.2 GB docker").
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stated: bool,
}

impl TranscriptLine {
    pub fn new(kind: LineKind, text: impl Into<String>) -> Self {
        TranscriptLine { t: 0, kind, text: text.into(), gb: None, cat: None, stated: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRecord {
    pub v: u32,
    pub id: String,
    pub agent: AgentKind,
    /// "Claude Code", or the program of a custom command.
    pub agent_name: String,
    pub reason: Reason,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub free_before: u64,
    pub free_after: Option<u64>,
    pub total: u64,
    pub exit: Option<Exit>,
    pub code: Option<i32>,
    /// The last thing a failed run printed.
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub categories: BTreeMap<Category, f64>,
    /// The agent's process while it runs, to clean up after a crash.
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub pid_started: Option<u64>,
    /// The agent's conversation; a reply continues it.
    #[serde(default)]
    pub session: Option<String>,
    /// The agent's last message: its summary, or its question.
    #[serde(default)]
    pub last_words: Option<String>,
    /// The run this one answers.
    #[serde(default)]
    pub reply_to: Option<String>,
}

/// A v1 cleanup, shown read-only under "Before autopilot".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OldRun {
    pub at: i64,
    pub free_before: u64,
    pub free_after: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedAgent {
    pub id: AgentKind,
    pub name: String,
    pub bin: String,
    pub found: bool,
    pub version: Option<String>,
    pub path: Option<String>,
    /// argv as shown, with "$PROMPT" for the prompt.
    pub command: Vec<String>,
    pub flag: Option<String>,
    /// How to install it, when it is missing.
    pub install: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(j: &str) -> SettingsPatch {
        serde_json::from_str(j).unwrap()
    }

    #[test]
    fn defaults_are_valid_and_ask_for_consent() {
        let s = Settings::default();
        s.autopilot.validate().unwrap();
        assert!(s.autopilot.consent.is_none());
        assert_eq!((s.autopilot.low_mode, s.autopilot.critical_mode), (Mode::Ask, Mode::Run));
    }

    #[test]
    fn lines_must_stay_in_order() {
        let s = Settings::default();
        for bad in [r#"{"lowPct":4}"#, r#"{"criticalPct":0.4}"#, r#"{"lowPct":51,"targetPct":60}"#, r#"{"targetPct":20}"#, r#"{"limitMin":7}"#] {
            assert!(s.apply(patch(bad)).is_err(), "{bad}");
        }
        assert!(s.apply(patch(r#"{"lowPct":25,"criticalPct":10}"#)).is_ok());
    }

    #[test]
    fn consent_cannot_be_set_through_settings_and_ends_with_the_agent() {
        assert!(serde_json::from_str::<SettingsPatch>(r#"{"consent":{"agent":"claude"}}"#).is_err());
        let mut s = Settings::default();
        s.autopilot.consent = Some(crate::agent::consent_for(&s.autopilot, 1));
        assert!(s.apply(patch(r#"{"notify":false}"#)).unwrap().autopilot.consent.is_some());
        assert!(s.apply(patch(r#"{"agent":"codex"}"#)).unwrap().autopilot.consent.is_none());
        s.autopilot.agent = AgentKind::Custom;
        s.autopilot.consent = Some(crate::agent::consent_for(&s.autopilot, 1));
        assert!(s.apply(patch(r#"{"customCommand":"rm {prompt_file}"}"#)).unwrap().autopilot.consent.is_none());
    }

    #[test]
    fn protected_folders_must_exist_and_are_listed_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().display().to_string();
        let set = |s: &Settings, l: &[&str]| s.apply(SettingsPatch { protected_extra: Some(l.iter().map(|x| x.to_string()).collect()), ..Default::default() });
        let s = set(&Settings::default(), &[&format!(" {path}{} ", std::path::MAIN_SEPARATOR), &path]).unwrap();
        assert_eq!(s.protected_extra, std::slice::from_ref(&path));
        assert_eq!(set(&s, &["~"]).unwrap().protected_extra, [crate::env::home().components().collect::<std::path::PathBuf>().display().to_string()]);
        for bad in ["", "relative", "~someone", &format!("{path}/missing")] {
            assert_eq!(set(&s, &[bad]).unwrap_err(), "no_folder", "{bad}");
        }
        drop(dir);
        assert_eq!(set(&s, &[&path]).unwrap().protected_extra, [path], "an unplugged disk keeps its entry");
        assert!(set(&s, &[]).unwrap().protected_extra.is_empty());
    }

    #[test]
    fn null_resets_the_prompt_and_absent_keeps_it() {
        let s = Settings::default().apply(patch(r#"{"prompt":"mine"}"#)).unwrap();
        assert_eq!(s.apply(patch("{}")).unwrap().autopilot.prompt.as_deref(), Some("mine"));
        assert_eq!(s.apply(patch(r#"{"prompt":null}"#)).unwrap().autopilot.prompt, None);
    }
}
