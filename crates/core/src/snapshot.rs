//! `{disk_snapshot}`: a short list of the biggest folders, measured within a
//! budget of time and files. It suggests where to look and deletes nothing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::model::GB;

pub const BUDGET: Duration = Duration::from_secs(15);
pub const MAX_FILES: u64 = 200_000;
/// Below this a folder is not worth a line.
const MIN: u64 = GB / 10;
const TOP: usize = 10;

struct Budget {
    until: Instant,
    files: AtomicU64,
}
impl Budget {
    fn spent(&self) -> bool {
        self.files.load(Ordering::Relaxed) == 0 || Instant::now() >= self.until
    }
    fn take(&self) -> bool {
        Instant::now() < self.until && self.files.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_ok()
    }
}

/// Space really used on disk, so sparse files do not count at full length.
fn used(m: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::blocks(m) * 512;
    #[cfg(windows)]
    m.len()
}

struct Node {
    path: PathBuf,
    bytes: u64,
    kids: Vec<Node>,
}

/// Measures `path`, keeping sub-folders to `depth`. Links are not followed.
fn measure(path: &Path, depth: u32, b: &Budget, partial: &AtomicBool) -> Node {
    let mut n = Node { path: path.into(), bytes: 0, kids: vec![] };
    for e in std::fs::read_dir(path).into_iter().flatten().flatten() {
        if !b.take() {
            partial.store(true, Ordering::Relaxed);
            break;
        }
        let Ok(m) = e.path().symlink_metadata() else { continue };
        if m.is_dir() {
            if e.file_name() == ".git" {
                continue;
            }
            let k = measure(&e.path(), depth.saturating_sub(1), b, partial);
            n.bytes += k.bytes;
            if depth > 0 {
                n.kids.push(k);
            }
        } else if m.is_file() {
            n.bytes += used(&m);
        }
    }
    n
}

/// The folder that explains the size: `app/node_modules` rather than `app`
/// when most of it is in there.
fn narrow(n: &Node) -> &Node {
    match n.kids.iter().max_by_key(|k| k.bytes) {
        Some(k) if k.bytes * 10 >= n.bytes * 6 => narrow(k),
        _ => n,
    }
}

fn known(home: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = [".ollama/models", ".cache/huggingface", ".npm", ".pnpm-store", ".cargo/registry", ".gradle/caches"].iter().map(|d| home.join(d)).collect();
    match std::env::consts::OS {
        // Docker Desktop keeps everything in one disk file. Looking only at
        // that file avoids macOS asking about access to another app's data.
        "macos" => v.extend(["Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw", "Library/Caches", "Library/Developer/Xcode/DerivedData", "Library/Developer/Xcode/iOS DeviceSupport", "Library/pnpm/store"].iter().map(|d| home.join(d))),
        "windows" => v.extend(["AppData/Local/Docker/wsl", "AppData/Local/npm-cache", "AppData/Local/pnpm/store", "AppData/Local/pip/Cache", "AppData/Local/Temp"].iter().map(|d| home.join(d))),
        _ => v.extend([home.join(".cache/pip"), home.join(".local/share/pnpm/store"), home.join(".local/share/docker"), "/var/lib/docker".into()]),
    }
    v
}

pub fn roots(home: &Path, extra: &[String]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = ["code", "dev", "src", "Projects"].iter().map(|d| home.join(d)).chain(extra.iter().map(PathBuf::from)).filter(|p| p.is_dir()).collect();
    // "code" and "Code" are one folder on most Macs and on Windows.
    v.dedup_by_key(|p| std::fs::canonicalize(p).ok());
    v
}

/// "  41.8 GB  ~/Library/…" lines, biggest first.
pub fn scan(home: &Path, project_roots: &[PathBuf], budget: Duration, max_files: u64) -> String {
    let partial = AtomicBool::new(false);
    let until = Instant::now() + budget;
    let known = known(home);
    let projects: Vec<PathBuf> = project_roots.iter().flat_map(|r| std::fs::read_dir(r).into_iter().flatten().flatten().map(|e| e.path())).filter(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir())).collect();
    let found = std::sync::Mutex::new(Vec::<(u64, PathBuf, bool)>::new());
    let half = |n: u64| Budget { until, files: AtomicU64::new(n) };
    // Each half has its own files, so one huge folder cannot starve the other.
    let (kb, pb) = (half(max_files / 2), half(max_files / 2));
    std::thread::scope(|s| {
        for (list, b, is_project) in [(&known, &kb, false), (&projects, &pb, true)] {
            let (found, partial) = (&found, &partial);
            s.spawn(move || {
                // And no folder may take more than its share of what is left.
                for (i, p) in list.iter().enumerate() {
                    if b.spent() {
                        partial.store(true, Ordering::Relaxed);
                        break;
                    }
                    let Ok(m) = p.symlink_metadata() else { continue };
                    if m.is_file() {
                        found.lock().unwrap().push((used(&m), p.clone(), false));
                        continue;
                    }
                    let left = b.files.load(Ordering::Relaxed);
                    let share = (left / (list.len() - i) as u64).max(left / 4).max(1);
                    let own = Budget { until: b.until, files: AtomicU64::new(share) };
                    let cut = AtomicBool::new(false);
                    let n = measure(p, if is_project { 2 } else { 0 }, &own, &cut);
                    b.files.fetch_sub(share - own.files.load(Ordering::Relaxed), Ordering::Relaxed);
                    let cut = cut.load(Ordering::Relaxed);
                    let shown = if is_project { narrow(&n) } else { &n };
                    found.lock().unwrap().push((shown.bytes, shown.path.clone(), cut));
                }
            });
        }
    });
    let mut v = found.into_inner().unwrap();
    v.retain(|x| x.0 >= MIN);
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    let mut in_projects = 0;
    v.retain(|x| {
        let p = project_roots.iter().any(|r| x.1.starts_with(r));
        in_projects += p as usize;
        !p || in_projects <= TOP
    });
    let mut out: Vec<String> = v.iter().map(|(b, p, cut)| format!("{:>8.1} GB  {}{}", *b as f64 / GB as f64, crate::env::tilde(p), if *cut { " (at least)" } else { "" })).collect();
    if out.is_empty() {
        out.push("  (nothing over 0.1 GB in the usual places)".into());
    }
    if partial.into_inner() {
        out.push("  (partial)".into());
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: PathBuf, mb: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![1u8; mb * 1_000_000]).unwrap();
    }

    #[test]
    fn lists_the_folder_that_holds_the_size() {
        let t = tempfile::tempdir().unwrap();
        let code = t.path().join("code");
        write(code.join("app/node_modules/x.bin"), 130);
        write(code.join("app/src/a.js"), 1);
        write(code.join("app/.git/pack"), 150);
        write(code.join("small/a"), 1);
        write(t.path().join(".npm/c"), 110);
        let s = scan(t.path(), &roots(t.path(), &[]), BUDGET, MAX_FILES);
        let l: Vec<&str> = s.lines().collect();
        assert_eq!(l.len(), 2, "{s}");
        assert!(l[0].contains("0.1 GB") && l[0].ends_with("node_modules"), "{s}");
        assert!(l[1].ends_with(".npm"), "{s}");
    }

    #[test]
    fn a_spent_budget_says_so() {
        let t = tempfile::tempdir().unwrap();
        for i in 0..50 {
            write(t.path().join(format!("code/p{i}/f")), 0);
        }
        assert!(scan(t.path(), &roots(t.path(), &[]), BUDGET, 20).ends_with("(partial)"));
        assert!(scan(t.path(), &roots(t.path(), &[]), Duration::ZERO, MAX_FILES).ends_with("(partial)"));
    }
}
