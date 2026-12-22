//! Turns what an agent prints into transcript lines, and finds the sizes in it.

use std::collections::BTreeMap;

use serde_json::Value;

use super::presets::Output;
use crate::model::{Category, LineKind, TranscriptLine};

/// Longer text is cut; the JSON around it is parsed first.
pub const MAX_TEXT: usize = 16 * 1024;

pub struct Parser {
    output: Output,
    /// What the last command was about, for the sizes in its output.
    cat: Category,
    /// The agent's name for this conversation, for a reply later on.
    pub session: Option<String>,
}

impl Parser {
    pub fn new(output: Output) -> Self {
        Parser { output, cat: Category::Other, session: None }
    }

    pub fn parse(&mut self, line: &str) -> Vec<TranscriptLine> {
        if line.trim().is_empty() {
            return vec![];
        }
        let json = || serde_json::from_str::<Value>(line).ok().filter(Value::is_object);
        let mut json = || {
            let v = json()?;
            let id = v[if self.output == Output::CodexJson { "thread_id" } else { "session_id" }].as_str().filter(|s| valid_session(s));
            self.session = self.session.take().or(id.map(String::from));
            Some(v)
        };
        match self.output {
            Output::Plain => self.said(LineKind::Out, line),
            Output::ClaudeStream => json().map(|v| self.claude(&v)).unwrap_or_else(|| self.said(LineKind::Out, line)),
            Output::CodexJson => json().map(|v| self.codex(&v)).unwrap_or_else(|| self.said(LineKind::Out, line)),
        }
    }

    /// Text from the agent itself; a "FREED 4.2 GB docker" line is a figure.
    fn said(&mut self, kind: LineKind, text: &str) -> Vec<TranscriptLine> {
        let mut out: Vec<TranscriptLine> = Vec::new();
        for l in text.lines() {
            if let Some((gb, cat)) = stated(l) {
                let mut t = TranscriptLine::new(LineKind::Out, l.trim().trim_matches(['*', '`']));
                (t.gb, t.cat, t.stated) = (Some(gb), Some(cat), true);
                out.push(t);
            } else if let Some(last) = out.last_mut().filter(|l| l.gb.is_none()) {
                last.text.push('\n');
                last.text.push_str(l);
            } else {
                out.push(TranscriptLine::new(kind, l));
            }
        }
        for l in &mut out {
            l.text = cut(l.text.trim_end());
        }
        out.retain(|l| !l.text.trim().is_empty());
        out
    }

    fn command(&mut self, text: &str) -> TranscriptLine {
        self.cat = category(text);
        TranscriptLine::new(LineKind::Cmd, cut(text))
    }

    fn result(&mut self, text: &str) -> Vec<TranscriptLine> {
        if text.trim().is_empty() {
            return vec![];
        }
        let mut t = TranscriptLine::new(LineKind::Out, cut(text.trim_end()));
        let gb: f64 = text.lines().filter_map(reclaimed).sum();
        if gb > 0.0 {
            t.gb = Some(gb);
            t.cat = Some(self.cat);
        }
        vec![t]
    }

    fn claude(&mut self, v: &Value) -> Vec<TranscriptLine> {
        let blocks = || v["message"]["content"].as_array().cloned().unwrap_or_default();
        match v["type"].as_str().unwrap_or("") {
            "assistant" => blocks()
                .iter()
                .flat_map(|b| match b["type"].as_str() {
                    Some("text") => self.said(LineKind::Say, b["text"].as_str().unwrap_or("")),
                    Some("tool_use") => {
                        let i = &b["input"];
                        let text = match i["command"].as_str() {
                            Some(c) => format!("$ {c}"),
                            None => {
                                let what = ["file_path", "path", "pattern", "description"].iter().find_map(|k| i[*k].as_str()).unwrap_or("");
                                format!("{} {what}", b["name"].as_str().unwrap_or("tool"))
                            }
                        };
                        vec![self.command(text.trim_end())]
                    }
                    _ => vec![],
                })
                .collect(),
            "user" => blocks()
                .iter()
                .filter(|b| b["type"] == "tool_result")
                .flat_map(|b| {
                    let text = match &b["content"] {
                        Value::String(s) => s.clone(),
                        Value::Array(a) => a.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n"),
                        _ => String::new(),
                    };
                    self.result(&text)
                })
                .collect(),
            // Success repeats the last message; a failure says why only here.
            "result" if v["is_error"] == true => self.said(LineKind::Out, v["result"].as_str().unwrap_or("error")),
            "result" | "system" | "rate_limit_event" | "stream_event" => vec![],
            _ => raw(v),
        }
    }

    fn codex(&mut self, v: &Value) -> Vec<TranscriptLine> {
        let item = &v["item"];
        match (v["type"].as_str().unwrap_or(""), item["type"].as_str().unwrap_or("")) {
            ("item.completed", "agent_message") => self.said(LineKind::Say, item["text"].as_str().unwrap_or("")),
            ("item.started", "command_execution") => vec![self.command(&format!("$ {}", unwrap_shell(item["command"].as_str().unwrap_or(""))))],
            ("item.completed", "command_execution") => {
                // Its output belongs to its own command, even when two overlap.
                self.cat = category(item["command"].as_str().unwrap_or(""));
                self.result(item["aggregated_output"].as_str().unwrap_or(""))
            }
            ("item.completed", "error") => self.said(LineKind::Out, item["message"].as_str().unwrap_or("error")),
            ("turn.failed", _) => self.said(LineKind::Out, v["error"]["message"].as_str().unwrap_or("error")),
            ("error", _) => self.said(LineKind::Out, v["message"].as_str().unwrap_or("error")),
            ("thread.started" | "turn.started" | "turn.completed" | "item.started" | "item.updated", _) => vec![],
            ("item.completed", "tool_call" | "reasoning" | "todo_list") => vec![],
            _ => raw(v),
        }
    }
}

/// It becomes an argument later, so it must not look like an option.
pub fn valid_session(s: &str) -> bool {
    s.len() <= 100 && s.starts_with(|c: char| c.is_ascii_alphanumeric()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// An event this version does not know is kept as it came.
fn raw(v: &Value) -> Vec<TranscriptLine> {
    vec![TranscriptLine::new(LineKind::Info, v.to_string().chars().take(500).collect::<String>())]
}

pub fn cut(s: &str) -> String {
    if s.len() <= MAX_TEXT {
        return s.to_string();
    }
    let end = (0..=MAX_TEXT).rev().find(|&i| s.is_char_boundary(i)).unwrap_or(0);
    format!("{}…", &s[..end])
}

/// `/bin/zsh -lc 'docker ps'` → `docker ps`.
fn unwrap_shell(c: &str) -> String {
    match shell_words::split(c) {
        Ok(w) if w.len() == 3 && w[1].starts_with('-') && w[1].ends_with('c') => w[2].clone(),
        _ => c.to_string(),
    }
}

/// The first size in `s`, in GB: "9.8GB", "812 MB", "1,234.5 kB", "3.1 GiB".
pub fn size_gb(s: &str) -> Option<f64> {
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let rest = &s[start..];
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(rest.len());
    let digits = &rest[..end];
    // "4,2" is a decimal comma; "1,234.5" and "1,234" group thousands.
    let decimal_comma = !digits.contains('.') && digits.split_once(',').is_some_and(|(_, d)| d.len() < 3);
    let n: f64 = if decimal_comma { digits.replace(',', ".") } else { digits.replace(',', "") }.trim_end_matches('.').parse().ok()?;
    let unit: String = rest[end..].trim_start().chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_ascii_uppercase();
    let bytes = match unit.as_str() {
        "B" | "BYTES" => 1.0,
        "K" | "KB" | "KO" => 1e3,
        "KIB" => 1024.0,
        "M" | "MB" | "MO" => 1e6,
        "MIB" => 1024f64.powi(2),
        "G" | "GB" | "GO" => 1e9,
        "GIB" => 1024f64.powi(3),
        "T" | "TB" | "TO" => 1e12,
        "TIB" => 1024f64.powi(4),
        _ => return None,
    };
    let gb = n * bytes / 1e9;
    // Nobody frees 100 TB; a figure like that is a misreading.
    (gb.is_finite() && gb < 1e5).then_some(gb)
}

/// What tools themselves say they freed.
fn reclaimed(line: &str) -> Option<f64> {
    let l = line.to_ascii_lowercase();
    ["total reclaimed space:", "has freed approximately", "total:\t"].iter().find_map(|m| l.find(m).and_then(|i| size_gb(&line[i + m.len()..])))
}

/// "FREED 4.2 GB docker", which the default prompt asks for.
fn stated(line: &str) -> Option<(f64, Category)> {
    let l = line.trim().trim_matches(['*', '`']);
    let rest = l.strip_prefix("FREED ")?;
    let gb = size_gb(rest)?;
    rest.starts_with(|c: char| c.is_ascii_digit()).then(|| (gb, category(rest)))
}

pub fn category(s: &str) -> Category {
    let l = s.to_ascii_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| l.contains(x));
    if has(&["docker", "podman", "colima", "orbstack"]) {
        Category::Docker
    } else if has(&["xcode", "simctl", "simulator", "deriveddata"]) {
        Category::Xcode
    } else if has(&["ollama", "huggingface", "lm-studio", "lmstudio", "lm studio", "models"]) {
        Category::Models
    } else if has(&["node_modules", "worktree", "/target", ".venv", "projects"]) {
        Category::Projects
    } else if has(&["cache", "npm", "yarn", "pip", "brew", "cargo", "gradle", "pod ", "uv ", "go clean", ".m2"]) {
        Category::Caches
    } else {
        Category::Other
    }
}

/// Freed GB by category. The agent's own figures win; what tools printed is
/// used only without them, or the same bytes would count twice.
#[derive(Debug, Default)]
pub struct Tally {
    stated: BTreeMap<Category, f64>,
    printed: BTreeMap<Category, f64>,
}

impl Tally {
    pub fn add(&mut self, l: &TranscriptLine) {
        if let (Some(gb), Some(cat)) = (l.gb, l.cat) {
            *if l.stated { &mut self.stated } else { &mut self.printed }.entry(cat).or_default() += gb;
        }
    }
    pub fn get(&self) -> &BTreeMap<Category, f64> {
        if self.stated.is_empty() { &self.printed } else { &self.stated }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(o: Output, text: &str) -> (Vec<TranscriptLine>, Tally) {
        let mut p = Parser::new(o);
        let lines: Vec<_> = text.lines().flat_map(|l| p.parse(l)).collect();
        let mut t = Tally::default();
        lines.iter().for_each(|l| t.add(l));
        (lines, t)
    }
    fn shape(l: &[TranscriptLine]) -> Vec<(LineKind, &str)> {
        l.iter().map(|l| (l.kind, l.text.as_str())).collect()
    }

    #[test]
    fn claude_2_1() {
        let (l, t) = run(Output::ClaudeStream, include_str!("../../tests/fixtures/claude-2.1.jsonl"));
        assert_eq!(shape(&l), [(LineKind::Cmd, "$ echo hi"), (LineKind::Out, "hi"), (LineKind::Say, "OK"), (LineKind::Cmd, "$ docker builder prune -f"), (LineKind::Out, "Total reclaimed space: 9.8GB"), (LineKind::Info, r#"{"type":"brand_new_event"}"#)]);
        assert_eq!(t.get().get(&Category::Docker), Some(&9.8));
    }

    #[test]
    fn codex_0_179() {
        let (l, _) = run(Output::CodexJson, include_str!("../../tests/fixtures/codex-0.179.jsonl"));
        assert_eq!(shape(&l), [(LineKind::Say, "I’ll run the command now."), (LineKind::Cmd, "$ echo hi"), (LineKind::Out, "hi"), (LineKind::Say, "OK")]);
    }

    #[test]
    fn the_conversation_is_remembered() {
        for (o, text, id) in [
            (Output::ClaudeStream, r#"{"type":"system","subtype":"init","session_id":"0b1c-2"}"#, Some("0b1c-2")),
            (Output::CodexJson, r#"{"type":"thread.started","thread_id":"t"}"#, Some("t")),
            (Output::ClaudeStream, r#"{"type":"system","session_id":"--yolo"}"#, None),
            (Output::Plain, r#"{"session_id":"x"}"#, None),
        ] {
            let mut p = Parser::new(o);
            p.parse(text);
            p.parse(r#"{"type":"system","session_id":"later","thread_id":"later"}"#);
            assert_eq!(p.session.as_deref(), id.or((o == Output::ClaudeStream).then_some("later")), "{text}");
        }
    }

    #[test]
    fn failures_say_why() {
        let (l, _) = run(Output::ClaudeStream, r#"{"type":"result","is_error":true,"result":"Not logged in"}"#);
        assert_eq!(shape(&l), [(LineKind::Out, "Not logged in")]);
        let (l, _) = run(Output::CodexJson, "Not inside a trusted directory\n{\"type\":\"turn.failed\",\"error\":{\"message\":\"quota\"}}");
        assert_eq!(shape(&l), [(LineKind::Out, "Not inside a trusted directory"), (LineKind::Out, "quota")]);
    }

    #[test]
    fn the_agents_own_figures_replace_what_tools_printed() {
        let (l, t) = run(Output::Plain, "Removing\nFREED 4.2 GB docker\n**FREED 800 MB npm cache**\nI freed 5 GB in total");
        assert_eq!(l.iter().filter(|l| l.gb.is_some()).count(), 2);
        assert_eq!(t.get()[&Category::Docker], 4.2);
        assert_eq!(t.get()[&Category::Caches], 0.8);
        let mut t = Tally::default();
        for (gb, stated) in [(9.8, false), (9.5, true)] {
            t.add(&TranscriptLine { gb: Some(gb), cat: Some(Category::Docker), stated, ..TranscriptLine::new(LineKind::Out, "") });
        }
        assert_eq!(t.get()[&Category::Docker], 9.5);
    }

    #[test]
    fn sizes() {
        for (s, gb) in [("9.8GB", 9.8), (" 812 MB", 0.812), ("4,2 Go", 4.2), ("1,234.5 kB", 0.0012345), ("2 GiB", 2.147483648)] {
            assert!((size_gb(s).unwrap() - gb).abs() < 1e-9, "{s}");
        }
        for s in ["", "38 images", "none", "GB 1.2.3.4 GB"] {
            assert_eq!(size_gb(s), None, "{s}");
        }
    }

    #[test]
    fn long_text_is_cut_on_a_character() {
        let c = cut(&"é".repeat(MAX_TEXT));
        assert!(c.len() <= MAX_TEXT + 4 && c.ends_with('…'));
    }
}
