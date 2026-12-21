//! Samples free space on a schedule. It never decides anything.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::model::DiskSample;

pub const NORMAL: u64 = 60;
pub const UNDER_LOW: u64 = 10;
pub const RUNNING: u64 = 5;

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Where samples come from; tests use a fake disk.
pub type Source = Arc<dyn Fn() -> Option<DiskSample> + Send + Sync>;

pub fn system() -> Source {
    Arc::new(|| {
        let (free, total) = crate::disk::read()?;
        Some(DiskSample { free, total, at: now(), on_battery: crate::env::on_battery() })
    })
}

/// Whether the wall clock ran ahead of our own timer: the computer slept.
fn slept(wall_before: i64, wall_now: i64, ticked: u64) -> bool {
    wall_now - wall_before > ticked as i64 + 10
}

/// Calls `send` with each sample, or None when the disk could not be read,
/// until it returns false. `interval` is in seconds and may change any time.
/// Waking from sleep shows as a jump in the clock and samples at once.
pub async fn watch(source: Source, interval: Arc<AtomicU64>, step: Duration, mut send: impl FnMut(Option<DiskSample>) -> bool) {
    let mut since = u64::MAX;
    let mut wall = now();
    loop {
        let t = now();
        if since >= interval.load(Ordering::Relaxed) || slept(wall, t, RUNNING) {
            let src = source.clone();
            let sample = tokio::task::spawn_blocking(move || src()).await.ok().flatten();
            if sample.is_none() {
                tracing::warn!("could not read free space");
            }
            if !send(sample) {
                return;
            }
            since = 0;
        }
        wall = now();
        tokio::time::sleep(step).await;
        since = since.saturating_add(RUNNING);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clock_jump_is_a_wake() {
        assert!(!slept(100, 105, 5));
        assert!(!slept(100, 90, 5));
        assert!(slept(100, 4000, 5));
    }
}
