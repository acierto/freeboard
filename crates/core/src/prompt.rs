//! Fills in the prompt. The preview and the run both use `render`, so what is
//! shown is what the agent gets.

use crate::i18n;
use crate::model::{pct_bytes, Autopilot, DiskSample, Settings};

pub const NAMES: [&str; 8] = ["free", "total", "target", "low", "critical", "disk_snapshot", "protected", "os"];

pub struct Vars(Vec<(&'static str, String)>);

pub fn default_template(lang: &str) -> &'static str {
    match lang {
        "nl" => include_str!("../prompts/default.nl.md"),
        "de" => include_str!("../prompts/default.de.md"),
        "fr" => include_str!("../prompts/default.fr.md"),
        "es" => include_str!("../prompts/default.es.md"),
        _ => include_str!("../prompts/default.en.md"),
    }
}

pub fn template(a: &Autopilot, lang: &str) -> String {
    a.prompt.clone().unwrap_or_else(|| default_template(lang).to_string())
}

/// Folders the prompt tells the agent to leave alone, including the agents'
/// own settings and logins, and Freeboard's record of the run.
fn protected(s: &Settings) -> String {
    let docs = ["~/Documents", "~/Desktop", "~/Pictures"];
    let own = ["~/.ssh", "~/.gnupg", "~/.claude", "~/.codex", "~/.gemini", "~/.config/opencode"];
    let data = crate::env::tilde(&crate::store::default_dir());
    docs.iter().chain(&own).map(|d| d.to_string()).chain([data]).chain(s.protected_extra.iter().map(|p| crate::env::tilde(p.as_ref()))).collect::<Vec<_>>().join(", ")
}

impl Vars {
    pub fn new(s: &Settings, d: DiskSample, snapshot: &str, lang: &str) -> Vars {
        let a = &s.autopilot;
        let size = |bytes: u64| {
            let pct = if d.total == 0 { 0.0 } else { bytes as f64 / d.total as f64 * 100.0 };
            format!("{} ({pct:.0}%)", i18n::gb(lang, bytes))
        };
        Vars(vec![
            ("free", size(d.free)),
            ("total", i18n::gb(lang, d.total)),
            ("target", size(pct_bytes(a.target_pct, d.total))),
            ("low", size(pct_bytes(a.low_pct, d.total))),
            ("critical", size(pct_bytes(a.critical_pct, d.total))),
            ("disk_snapshot", snapshot.to_string()),
            ("protected", protected(s)),
            ("os", crate::env::os_name().into()),
        ])
    }
}

/// Replaces known `{names}` in one pass, so a value that itself contains
/// braces (a folder called "{free}") is never filled in. Others stay as typed.
pub fn render(template: &str, vars: &Vars) -> String {
    let mut out = String::with_capacity(template.len() + 1024);
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        match vars.0.iter().find(|(n, _)| rest[1..].strip_prefix(n).is_some_and(|r| r.starts_with('}'))) {
            Some((n, v)) => {
                out.push_str(v);
                rest = &rest[n.len() + 2..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::GB;

    fn vars(lang: &str) -> Vars {
        let d = DiskSample { free: 91_600_000_000, total: 500 * GB, at: 0, on_battery: false };
        Vars::new(&Settings::default(), d, "  41.8 GB  ~/{free}", lang)
    }

    #[test]
    fn known_names_only_and_only_once() {
        assert_eq!(render("{free} {nope} {{total}} {", &vars("en")), "91.6 GB (18%) {nope} {500.0 GB} {");
        assert_eq!(render("{disk_snapshot}", &vars("en")), "  41.8 GB  ~/{free}");
        assert_eq!(render("{free}", &vars("de")), "91,6 GB (18%)");
    }

    #[test]
    fn every_default_is_complete() {
        for l in i18n::LANGS {
            let t = default_template(l);
            for n in ["free", "total", "target", "disk_snapshot", "protected", "os"] {
                assert!(t.contains(&format!("{{{n}}}")), "{l} lacks {n}");
            }
            assert!(t.contains("FREED 4.2 GB docker"), "{l}: the line the parser reads stays in English");
            let r = render(t, &vars(l));
            assert!(NAMES.iter().all(|n| *n == "free" || !r.contains(&format!("{{{n}}}"))), "{l}");
        }
    }
}
