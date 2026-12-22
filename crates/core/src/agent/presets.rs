//! One entry per supported CLI. Changing what a flag allows means raising
//! `model::CONSENT_VERSION`, so people are asked again.

use crate::model::AgentKind;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Output {
    ClaudeStream,
    CodexJson,
    Plain,
}

#[derive(Debug)]
pub struct Preset {
    pub name: &'static str,
    pub bin: &'static str,
    /// Arguments before the prompt, which is added as the last one.
    pub args: &'static [&'static str],
    /// Arguments when the prompt comes on stdin (Windows .cmd files).
    pub stdin_args: &'static [&'static str],
    /// The same for a reply in an earlier conversation, `{session}`; empty when
    /// the agent cannot continue one from the command line.
    pub resume: &'static [&'static str],
    pub resume_stdin: &'static [&'static str],
    /// The flag that stops it asking, shown in pink.
    pub flag: Option<&'static str>,
    /// What the consent covers; the flag, or the agent's own setting.
    pub consent: &'static str,
    pub output: Output,
    pub install: &'static str,
}

const CLAUDE: Preset = Preset {
    name: "Claude Code",
    bin: "claude",
    args: &["-p", "--dangerously-skip-permissions", "--output-format", "stream-json", "--verbose", "--"],
    stdin_args: &["-p", "--dangerously-skip-permissions", "--output-format", "stream-json", "--verbose"],
    resume: &["-p", "--dangerously-skip-permissions", "--output-format", "stream-json", "--verbose", "--resume", "{session}", "--"],
    resume_stdin: &["-p", "--dangerously-skip-permissions", "--output-format", "stream-json", "--verbose", "--resume", "{session}"],
    flag: Some("--dangerously-skip-permissions"),
    consent: "--dangerously-skip-permissions",
    output: Output::ClaudeStream,
    install: "npm i -g @anthropic-ai/claude-code",
};

// Codex refuses to start outside a git repository, and a run starts in the
// home folder, hence --skip-git-repo-check.
const CODEX: Preset = Preset {
    name: "Codex",
    bin: "codex",
    args: &["exec", "--yolo", "--skip-git-repo-check", "--json", "--"],
    stdin_args: &["exec", "--yolo", "--skip-git-repo-check", "--json", "-"],
    resume: &["exec", "resume", "--yolo", "--skip-git-repo-check", "--json", "{session}", "--"],
    resume_stdin: &["exec", "resume", "--yolo", "--skip-git-repo-check", "--json", "{session}", "-"],
    flag: Some("--yolo"),
    consent: "--yolo",
    output: Output::CodexJson,
    install: "npm i -g @openai/codex",
};

const GEMINI: Preset = Preset {
    name: "Gemini CLI",
    bin: "gemini",
    args: &["--yolo", "-p"],
    stdin_args: &["--yolo"],
    resume: &[],
    resume_stdin: &[],
    flag: Some("--yolo"),
    consent: "--yolo",
    output: Output::Plain,
    install: "npm i -g @google/gemini-cli",
};

const DEEPSEEK: Preset = Preset {
    name: "DeepSeek",
    bin: "opencode",
    args: &["run", "-m", "deepseek/deepseek-chat", "--"],
    stdin_args: &["run", "-m", "deepseek/deepseek-chat"],
    resume: &[],
    resume_stdin: &[],
    flag: None,
    consent: "opencode.json",
    output: Output::Plain,
    install: "npm i -g opencode-ai",
};

const CUSTOM: Preset = Preset { name: "", bin: "", args: &[], stdin_args: &[], resume: &[], resume_stdin: &[], flag: None, consent: "", output: Output::Plain, install: "" };

pub fn preset(k: AgentKind) -> &'static Preset {
    match k {
        AgentKind::Claude => &CLAUDE,
        AgentKind::Codex => &CODEX,
        AgentKind::Gemini => &GEMINI,
        AgentKind::Deepseek => &DEEPSEEK,
        AgentKind::Custom => &CUSTOM,
    }
}
