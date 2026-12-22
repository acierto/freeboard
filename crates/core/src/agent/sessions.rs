//! Finds the conversation of a run that has no id on record: runs of 2.0.0,
//! and runs a crash cut short. Claude Code and Codex keep their conversations
//! as files; the right one starts with the run's prompt, during the run.

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use serde_json::Value;

use super::parse::valid_session;
use crate::model::AgentKind;

/// The prompt is among the first lines; the rest can be long.
const HEAD: usize = 60;
/// From the start of a run: folders are measured first, then the agent starts.
const WINDOW: u64 = 15 * 60;

pub fn find(home: &Path, kind: AgentKind, prompt: &str, started_at: i64) -> Option<String> {
    let from = UNIX_EPOCH + Duration::from_secs((started_at - 5).max(0) as u64);
    let mut files: Vec<_> = files(home, kind)
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.created().ok()?, p)))
        .filter(|(t, _)| *t >= from && *t < from + Duration::from_secs(WINDOW))
        .collect();
    files.sort();
    files.iter().find(|(_, p)| starts_with(p, prompt.trim())).and_then(|(_, p)| id(kind, p))
}

fn list(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect()
}

fn files(home: &Path, kind: AgentKind) -> Vec<PathBuf> {
    match kind {
        // One folder per working folder; a run works in the home folder.
        AgentKind::Claude => {
            let name: String = home.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
            list(&home.join(".claude/projects").join(name))
        }
        // sessions/2026/12/22/rollout-….jsonl
        AgentKind::Codex => (0..3).fold(list(&home.join(".codex/sessions")), |dirs, _| dirs.iter().flat_map(|d| list(d)).collect()),
        _ => vec![],
    }
}

fn starts_with(file: &Path, prompt: &str) -> bool {
    let Ok(f) = std::fs::File::open(file) else { return false };
    !prompt.is_empty() && std::io::BufReader::new(f).lines().map_while(Result::ok).take(HEAD).any(|l| serde_json::from_str(&l).is_ok_and(|v| holds(&v, prompt)))
}

/// Anywhere in the event: the two formats differ, and they change.
fn holds(v: &Value, text: &str) -> bool {
    match v {
        Value::String(s) => s.trim() == text,
        Value::Array(a) => a.iter().any(|x| holds(x, text)),
        Value::Object(o) => o.values().any(|x| holds(x, text)),
        _ => false,
    }
}

/// `<id>.jsonl`, or `rollout-<time>-<id>.jsonl` with an id of 36 characters.
fn id(kind: AgentKind, file: &Path) -> Option<String> {
    let stem = file.file_stem()?.to_str()?;
    let id = if kind == AgentKind::Codex { stem.get(stem.len().checked_sub(36)?..)? } else { stem };
    valid_session(id).then(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_conversation_that_starts_with_the_prompt_is_found() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("Users/sam.b");
        let name: String = home.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let claude = home.join(".claude/projects").join(name);
        let codex = home.join(".codex/sessions/2026/12/22");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::create_dir_all(&codex).unwrap();
        let line = |p: &str| format!("not json\n{}\n", serde_json::json!({ "type": "user", "message": { "content": [{ "text": p }] } }));
        std::fs::write(claude.join("other-1.jsonl"), line("about: clean \"up\"\nnow")).unwrap();
        std::fs::write(claude.join("right-1.jsonl"), line("clean \"up\"\nnow")).unwrap();
        let uuid = "01a29d88-8735-7f80-9e4e-7ae2ac700aaa";
        std::fs::write(codex.join(format!("rollout-2026-12-22T12-35-00-{uuid}.jsonl")), line("clean \"up\"\nnow")).unwrap();
        let now = crate::watcher::now();
        let find = |k, p, at| find(&home, k, p, at);
        assert_eq!(find(AgentKind::Claude, "clean \"up\"\nnow\n", now).as_deref(), Some("right-1"));
        assert_eq!(find(AgentKind::Codex, "clean \"up\"\nnow", now).as_deref(), Some(uuid));
        assert_eq!(find(AgentKind::Claude, "something else", now), None);
        assert_eq!(find(AgentKind::Claude, "clean \"up\"\nnow", now - 86400), None, "the same prompt on another day");
        assert_eq!(find(AgentKind::Claude, "clean \"up\"\nnow", now + 3600), None);
        assert_eq!(find(AgentKind::Gemini, "clean \"up\"\nnow", now), None);
    }
}
