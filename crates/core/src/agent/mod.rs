//! The agents Freeboard can start: what to run, how to find it, how to read
//! what it prints.

pub mod parse;
pub mod presets;
pub mod sessions;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::env::UserEnv;
use crate::model::{AgentKind, Autopilot, Consent, DetectedAgent, Settings, CONSENT_VERSION};
use presets::{preset, Preset};

/// Stands for the prompt in the command shown to people.
pub const PROMPT: &str = "\"$PROMPT\"";

/// How the prompt reaches the process.
#[derive(Debug, Clone, PartialEq)]
pub enum Feed {
    /// One argument, or a file path inside a custom command. stdin is closed.
    Args,
    /// On stdin. Windows starts npm-installed CLIs through a .cmd file, and
    /// those cannot take an argument with line breaks.
    Stdin,
}

#[derive(Debug, Clone)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub feed: Feed,
}

/// The flag or command the person agrees to.
pub fn consent_flag(a: &Autopilot) -> String {
    match a.agent {
        AgentKind::Custom => a.custom_command.trim().to_string(),
        k => preset(k).consent.to_string(),
    }
}

pub fn consent_for(a: &Autopilot, at: i64) -> Consent {
    Consent { agent: a.agent, flag: consent_flag(a), version: CONSENT_VERSION, at }
}

pub fn consent_ok(a: &Autopilot) -> bool {
    a.consent.as_ref().is_some_and(|c| *c == consent_for(a, c.at))
}

/// A custom command split into words, never run by a shell.
pub fn split_custom(cmd: &str) -> Option<Vec<String>> {
    // Backslashes are path separators on Windows, not escapes.
    let cmd = if cfg!(windows) { cmd.replace('\\', "\\\\") } else { cmd.to_string() };
    shell_words::split(&cmd).ok().filter(|w| !w.is_empty())
}

pub fn display_name(a: &Autopilot) -> String {
    match a.agent {
        AgentKind::Custom => split_custom(&a.custom_command)
            .and_then(|w| Path::new(&w[0]).file_stem().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "?".into()),
        k => preset(k).name.to_string(),
    }
}

/// The program to look for: a path set by hand, else the preset's name.
fn wanted(s: &Settings, kind: AgentKind) -> Option<String> {
    if kind == AgentKind::Custom {
        return split_custom(&s.autopilot.custom_command).map(|w| w[0].clone());
    }
    let manual = s.agent_paths.get(&kind).map(|p| p.trim()).filter(|p| !p.is_empty());
    Some(manual.unwrap_or(preset(kind).bin).to_string())
}

pub fn find(s: &Settings, env: &UserEnv, kind: AgentKind) -> Option<PathBuf> {
    env.find(&wanted(s, kind)?)
}

/// The command for a run, or for a reply in the conversation `session`. None
/// when the program is not there or cannot continue a conversation.
pub fn launch(s: &Settings, env: &UserEnv, prompt: &str, prompt_file: &Path, session: Option<&str>) -> Option<Launch> {
    let kind = s.autopilot.agent;
    let program = find(s, env, kind)?;
    if session.is_some() && preset(kind).resume.is_empty() {
        return None;
    }
    if kind == AgentKind::Custom {
        let words = split_custom(&s.autopilot.custom_command)?;
        let file = prompt_file.to_string_lossy();
        let args = words[1..].iter().map(|w| w.replace("{prompt_file}", &file).into()).collect();
        return Some(Launch { program, args, feed: Feed::Args });
    }
    let p: &Preset = preset(kind);
    let script = program.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let words = match (session, script) {
        (None, false) => p.args,
        (None, true) => p.stdin_args,
        (Some(_), false) => p.resume,
        (Some(_), true) => p.resume_stdin,
    };
    let args = words.iter().map(|w| OsString::from(if *w == "{session}" { session.unwrap_or_default() } else { w }));
    Some(if script {
        Launch { program, args: args.collect(), feed: Feed::Stdin }
    } else {
        Launch { program, args: args.chain([OsString::from(prompt)]).collect(), feed: Feed::Args }
    })
}

async fn version(env: &UserEnv, program: &Path) -> Option<String> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.arg("--version").env("PATH", env.path_for(program)).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let out = tokio::time::timeout(Duration::from_secs(5), cmd.output()).await.ok()?.ok()?;
    version_in(&String::from_utf8_lossy(&out.stdout))
}

/// "2.1.354 (Claude Code)" and "codex-cli 0.179.0" → the number.
fn version_in(s: &str) -> Option<String> {
    s.split_whitespace().map(|w| w.trim_start_matches('v')).find(|w| w.starts_with(|c: char| c.is_ascii_digit()) && w.contains('.')).map(|w| w.chars().take(24).collect())
}

async fn detect_one(s: &Settings, env: &UserEnv, kind: AgentKind) -> DetectedAgent {
    let path = find(s, env, kind);
    let p = preset(kind);
    let custom = kind == AgentKind::Custom;
    // A custom command is never started just to ask its version.
    let version = match &path {
        Some(prog) if !custom => version(env, prog).await,
        _ => None,
    };
    let command = if custom {
        split_custom(&s.autopilot.custom_command).unwrap_or_default()
    } else {
        std::iter::once(p.bin).chain(p.args.iter().copied().filter(|a| *a != "--")).chain([PROMPT]).map(String::from).collect()
    };
    DetectedAgent {
        id: kind,
        name: if custom { display_name(&Autopilot { agent: kind, ..s.autopilot.clone() }) } else { p.name.into() },
        bin: p.bin.into(),
        found: path.is_some(),
        version,
        path: path.map(|p| crate::env::tilde(&p)),
        command,
        flag: p.flag.map(String::from),
        install: (!custom).then(|| p.install.to_string()),
    }
}

pub async fn detect(s: &Settings, env: &UserEnv) -> Vec<DetectedAgent> {
    let [a, b, c, d, e] = AgentKind::ALL;
    let (a, b, c, d, e) = tokio::join!(detect_one(s, env, a), detect_one(s, env, b), detect_one(s, env, c), detect_one(s, env, d), detect_one(s, env, e));
    vec![a, b, c, d, e]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_from_real_output() {
        assert_eq!(version_in("2.1.354 (Claude Code)\n").as_deref(), Some("2.1.354"));
        assert_eq!(version_in("codex-cli 0.179.0").as_deref(), Some("0.179.0"));
        assert_eq!(version_in("no idea"), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_prompt_is_one_argument_and_never_a_shell_word() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        for b in ["claude", "codex", "mine"] {
            std::fs::write(t.path().join(b), "").unwrap();
            std::fs::set_permissions(t.path().join(b), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let env = UserEnv { dirs: vec![t.path().into()] };
        let evil = "--help; rm -rf ~ $(id)\nline two";
        let mut s = Settings::default();
        let l = launch(&s, &env, evil, Path::new("/x/p.md"), None).unwrap();
        assert_eq!(l.args.last().unwrap(), evil);
        assert_eq!(l.args[l.args.len() - 2], "--", "a prompt that starts with a dash is not an option");
        assert!(l.args.iter().any(|a| a == "--dangerously-skip-permissions"));
        let l = launch(&s, &env, evil, Path::new("/x"), Some("abc-1")).unwrap();
        assert_eq!(l.args[l.args.len() - 4..], ["--resume", "abc-1", "--", evil]);
        s.autopilot.agent = AgentKind::Codex;
        let l = launch(&s, &env, evil, Path::new("/x"), Some("abc-1")).unwrap();
        assert_eq!((&l.args[1], &l.args[l.args.len() - 3..]), (&"resume".into(), &["abc-1".into(), "--".into(), evil.into()][..]));
        assert!(launch(&s, &env, "p", Path::new("/x"), None).unwrap().args.iter().any(|a| a == "--skip-git-repo-check"), "home is not a git repository");
        s.autopilot.agent = AgentKind::Custom;
        s.autopilot.custom_command = "mine --f={prompt_file} 'two words' ; echo".into();
        let l = launch(&s, &env, evil, Path::new("/x y/p.md"), None).unwrap();
        assert_eq!(l.args, ["--f=/x y/p.md", "two words", ";", "echo"]);
        assert!(launch(&s, &env, "p", Path::new("/x"), Some("abc-1")).is_none(), "a custom command has no conversation to continue");
        s.autopilot.agent = AgentKind::Gemini;
        assert!(launch(&s, &env, "p", Path::new("/x"), None).is_none(), "never falls back to another agent");
    }
}
