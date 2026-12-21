//! The person's own environment: a desktop app starts with a bare PATH, so
//! the login shell is asked once for the real one.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn home() -> PathBuf {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

pub fn os_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        _ => "Linux",
    }
}

const MARK: &str = "__FREEBOARD_PATH__";

/// PATH as a login shell sees it, or None within 2 seconds.
#[cfg(unix)]
async fn login_path() -> Option<OsString> {
    use std::os::unix::ffi::OsStringExt;
    let shell = std::env::var("SHELL").ok().filter(|s| Path::new(s).is_absolute()).unwrap_or_else(|| "/bin/zsh".into());
    let mut cmd = tokio::process::Command::new(shell);
    // printenv, not $PATH: fish would print its list with spaces. The marks
    // keep a greeting in the profile out of the answer.
    cmd.args(["-lc", &format!("echo {MARK}; printenv PATH; echo {MARK}")]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(2), cmd.output()).await.ok()?.ok()?;
    let text = out.stdout;
    let mark = MARK.as_bytes();
    let find = |from: usize| text[from..].windows(mark.len()).position(|w| w == mark).map(|i| i + from);
    let a = find(0)? + mark.len();
    let b = find(a)?;
    let path = text[a..b].trim_ascii().to_vec();
    (!path.is_empty()).then(|| OsString::from_vec(path))
}

#[cfg(windows)]
async fn login_path() -> Option<OsString> {
    let _ = (MARK, Duration::ZERO);
    None // A Windows app already has the person's PATH.
}

/// Folders where these CLIs are often installed but which a login shell may
/// not list (nvm and friends are usually set up for interactive shells only).
fn extra_dirs(home: &Path) -> Vec<PathBuf> {
    if cfg!(windows) {
        let mut v = vec![home.join(".local/bin"), home.join(".bun/bin")];
        v.extend(std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("npm")));
        return v;
    }
    let mut v: Vec<PathBuf> = [".local/bin", ".npm-global/bin", ".bun/bin", ".opencode/bin", ".volta/bin", ".local/share/mise/shims", ".asdf/shims", ".cargo/bin"].iter().map(|d| home.join(d)).collect();
    v.extend(nvm_bin(home));
    v.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(PathBuf::from));
    v
}

/// The bin folder of nvm's default Node version, else its newest.
fn nvm_bin(home: &Path) -> Option<PathBuf> {
    let nvm = home.join(".nvm");
    let parse = |s: &str| -> Option<Vec<u32>> { s.trim().trim_start_matches('v').split('.').map(|p| p.parse().ok()).collect() };
    let mut have: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(nvm.join("versions/node")).ok()?.flatten().filter_map(|e| Some((parse(e.file_name().to_str()?)?, e.path().join("bin")))).collect();
    have.sort();
    let want = std::fs::read_to_string(nvm.join("alias/default")).ok().and_then(|s| parse(&s));
    let pick = want.and_then(|w| have.iter().rev().find(|(v, _)| v.starts_with(&w))).or(have.last());
    pick.map(|(_, p)| p.clone())
}

#[derive(Debug, Clone, Default)]
pub struct UserEnv {
    pub dirs: Vec<PathBuf>,
}

impl UserEnv {
    pub async fn load() -> UserEnv {
        let base = login_path().await.or_else(|| std::env::var_os("PATH")).unwrap_or_default();
        let mut dirs = Vec::new();
        for d in std::env::split_paths(&base).chain(extra_dirs(&home())) {
            // A relative PATH entry would mean "whatever folder we run in".
            if d.is_absolute() && !dirs.contains(&d) {
                dirs.push(d);
            }
        }
        UserEnv { dirs }
    }

    /// PATH for a program: its own folder first, because npm-installed CLIs
    /// start `node` from the PATH and need the one they came with.
    pub fn path_for(&self, program: &Path) -> OsString {
        let own = program.parent().filter(|p| p.is_absolute()).map(Path::to_path_buf);
        std::env::join_paths(own.into_iter().chain(self.dirs.iter().cloned())).unwrap_or_default()
    }

    pub fn find(&self, bin: &str) -> Option<PathBuf> {
        if bin.is_empty() {
            return None;
        }
        let p = expand_home(bin);
        if p.is_absolute() {
            return runnable(&p).then_some(p);
        }
        if bin.contains(['/', '\\']) {
            return None;
        }
        let names: Vec<String> = if cfg!(windows) { [".exe", ".cmd", ".bat"].iter().map(|e| format!("{bin}{e}")).chain([bin.to_string()].into_iter().filter(|b| b.contains('.'))).collect() } else { vec![bin.into()] };
        self.dirs.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| runnable(p))
    }
}

pub fn expand_home(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None => PathBuf::from(p),
    }
}

/// `path` as people write it: "~/code/app".
pub fn tilde(path: &Path) -> String {
    match path.strip_prefix(home()) {
        Ok(r) if !r.as_os_str().is_empty() => format!("~{}{}", std::path::MAIN_SEPARATOR, r.display()),
        _ => path.display().to_string(),
    }
}

fn runnable(p: &Path) -> bool {
    let Ok(m) = std::fs::metadata(p) else { return false };
    #[cfg(unix)]
    let exec = std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0;
    #[cfg(windows)]
    let exec = true;
    m.is_file() && exec
}

/// Root, or an elevated Windows process. Freeboard never starts an agent then.
pub fn elevated() -> bool {
    #[cfg(unix)]
    // SAFETY: no arguments, cannot fail.
    unsafe {
        libc::geteuid() == 0
    }
    #[cfg(windows)]
    crate::proc::elevated()
}

pub fn on_battery() -> bool {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("/usr/bin/pmset").args(["-g", "batt"]).output();
        out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("'Battery Power'"))
    }
    #[cfg(target_os = "linux")]
    {
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap_or_default().trim().to_string();
        let mains: Vec<bool> = std::fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().map(|e| e.path()).filter(|p| read(p.join("type")) == "Mains").map(|p| read(p.join("online")) == "1").collect();
        !mains.is_empty() && !mains.contains(&true)
    }
    #[cfg(windows)]
    crate::proc::on_battery()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn nvm_default_wins_over_newest() {
        let t = tempfile::tempdir().unwrap();
        for v in ["v18.2.0", "v22.1.0", "v9.0.0"] {
            std::fs::create_dir_all(t.path().join(".nvm/versions/node").join(v).join("bin")).unwrap();
        }
        assert!(nvm_bin(t.path()).unwrap().ends_with("v22.1.0/bin"), "versions sort as numbers");
        std::fs::create_dir_all(t.path().join(".nvm/alias")).unwrap();
        std::fs::write(t.path().join(".nvm/alias/default"), "18\n").unwrap();
        assert!(nvm_bin(t.path()).unwrap().ends_with("v18.2.0/bin"));
    }

    #[test]
    fn finds_only_runnable_files() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        for d in [&a, &b] {
            std::fs::create_dir(d).unwrap();
            std::fs::write(d.join("claude"), "").unwrap();
        }
        std::fs::set_permissions(b.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let e = UserEnv { dirs: vec![a, b.clone()] };
        assert_eq!(e.find("claude"), Some(b.join("claude")));
        assert_eq!(e.find("../claude"), None);
        assert_eq!(e.find("codex"), None);
    }

    #[tokio::test]
    async fn the_login_shell_gives_a_path() {
        assert!(UserEnv::load().await.find("sh").is_some());
    }
}
