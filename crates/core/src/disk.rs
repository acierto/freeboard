//! Free space on the system volume.

use std::path::{Path, PathBuf};

/// (free for this user, total) in bytes. Purgeable space is not counted: it
/// is not free until macOS decides to purge it.
#[cfg(unix)]
fn stat(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: valid NUL-terminated path and a zeroed out-parameter.
    let st = unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut st) != 0 {
            return None;
        }
        st
    };
    #[allow(clippy::unnecessary_cast)] // the field types differ per system
    let (unit, avail, blocks) = (st.f_frsize as u64, st.f_bavail as u64, st.f_blocks as u64);
    Some((avail.saturating_mul(unit), blocks.saturating_mul(unit)))
}

#[cfg(windows)]
fn stat(path: &Path) -> Option<(u64, u64)> {
    let list = sysinfo::Disks::new_with_refreshed_list().ok()?;
    let d = list.iter().find(|d| d.mount_point() == path)?;
    Some((d.available_space(), d.total_space()))
}

/// The volumes that count as "the system volume".
fn volumes() -> Vec<PathBuf> {
    match std::env::consts::OS {
        "macos" => vec!["/System/Volumes/Data".into(), "/".into()],
        "windows" => vec![format!("{}\\", std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())).into()],
        // Docker fills /, caches fill /home; often they are separate.
        _ => vec!["/".into(), crate::env::home()],
    }
}

/// Free and total bytes. On Linux with a separate home volume, whichever of
/// the two is fuller.
pub fn read() -> Option<(u64, u64)> {
    let found = volumes().into_iter().filter_map(|v| stat(&v)).filter(|(_, total)| *total > 0);
    if cfg!(target_os = "macos") {
        return { found }.next();
    }
    found.min_by(|a, b| (a.0 as f64 / a.1 as f64).total_cmp(&(b.0 as f64 / b.1 as f64)))
}

pub fn volume_name() -> String {
    if cfg!(windows) {
        return std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    }
    let name = sysinfo::Disks::new_with_refreshed_list().ok().and_then(|l| l.iter().find(|d| d.mount_point() == Path::new("/")).map(|d| d.name().to_string_lossy().into_owned()));
    match name {
        Some(n) if cfg!(target_os = "macos") && !n.is_empty() => n,
        _ => "/".into(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_real_disk() {
        let (free, total) = super::read().expect("a system volume");
        assert!(free <= total && total > 1_000_000_000);
        assert!(!super::volume_name().is_empty());
    }
}
