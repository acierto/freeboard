//! Text shown outside the webview: tray, menu and notifications. The strings
//! are the interface's own JSON files, so there is one source per language.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::model::{Language, GB};

pub const LANGS: [&str; 5] = ["en", "nl", "de", "fr", "es"];

const FILES: [(&str, &str); 5] = [
    ("en", include_str!("../../../ui/src/i18n/en.json")),
    ("nl", include_str!("../../../ui/src/i18n/nl.json")),
    ("de", include_str!("../../../ui/src/i18n/de.json")),
    ("fr", include_str!("../../../ui/src/i18n/fr.json")),
    ("es", include_str!("../../../ui/src/i18n/es.json")),
];

type Table = HashMap<String, String>;

fn tables() -> &'static HashMap<&'static str, Table> {
    static T: OnceLock<HashMap<&'static str, Table>> = OnceLock::new();
    T.get_or_init(|| FILES.iter().map(|(l, src)| (*l, serde_json::from_str(src).expect("valid language file"))).collect())
}

/// A supported language from a locale tag ("de-AT", "pt_BR"), if any.
fn supported(tag: &str) -> Option<&'static str> {
    let code = tag.split(['-', '_']).next()?.to_ascii_lowercase();
    LANGS.iter().copied().find(|l| *l == code)
}

/// The language in use: the saved choice, else the system's, else English.
pub fn resolve(pref: Language) -> &'static str {
    pref.code().unwrap_or_else(|| sys_locale::get_locales().find_map(|l| supported(&l)).unwrap_or("en"))
}

/// The string for `key` with its `{name}` placeholders filled in.
pub fn tr(lang: &str, key: &str, vars: &[(&str, &str)]) -> String {
    let t = tables();
    let s = t.get(lang).and_then(|m| m.get(key)).or_else(|| t["en"].get(key)).cloned().unwrap_or_else(|| key.to_string());
    vars.iter().fold(s, |s, (k, v)| s.replace(&format!("{{{k}}}"), v))
}

/// "12.4 GB", "12,4 GB", "12,4 Go".
pub fn gb(lang: &str, bytes: u64) -> String {
    let n = format!("{:.1}", bytes as f64 / GB as f64);
    let n = if lang == "en" { n } else { n.replace('.', ",") };
    format!("{n} {}", if lang == "fr" { "Go" } else { "GB" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holes(s: &str) -> Vec<&str> {
        let mut v: Vec<&str> = s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|x| x.0)).collect();
        v.sort();
        v
    }

    #[test]
    fn every_language_has_every_string_with_the_same_placeholders() {
        let t = tables();
        for l in LANGS {
            for (k, en) in &t["en"] {
                let s = t[l].get(k).unwrap_or_else(|| panic!("{l} lacks {k}"));
                assert_eq!(holes(s), holes(en), "{l}: {k}");
            }
            assert_eq!(t[l].len(), t["en"].len(), "{l} has keys English lacks");
        }
    }

    #[test]
    fn sizes_and_locales() {
        assert_eq!((gb("en", 12_400_000_000), gb("de", 12_400_000_000), gb("fr", 12_400_000_000)), ("12.4 GB".into(), "12,4 GB".into(), "12,4 Go".into()));
        assert_eq!((supported("de-AT"), supported("pt_BR")), (Some("de"), None));
    }
}
