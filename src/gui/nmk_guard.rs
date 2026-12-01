//! Host guards for NMK execution: free disk, sleep prevention and screen lock.
//!
//! Every probe here runs on the background runtime. The UI drain only receives
//! the finished [`TickReport`] and decides what to pause, park or grant.
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::watch;

/// Default free-space floor before NMK pauses, e.g. 8 GiB.
const DEFAULT_MIN_FREE_MB: u64 = 8 * 1024;
/// Default probe cadence, e.g. one report every five seconds.
const DEFAULT_TICK_MS: u64 = 5_000;

/// One background probe result, e.g. `/ws` has 1.2 GB free and the screen is unlocked.
#[derive(Debug, Clone, Default)]
pub(crate) struct TickReport {
    /// Free bytes per watched workspace. `None` means the probe itself failed.
    pub free: Vec<(PathBuf, Option<u64>)>,
    /// Screen lock state when a desktop queue asked for it, otherwise `None`.
    pub locked: Option<bool>,
}

/// What the tick task should probe, published by the UI owner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TickWatch {
    /// Workspaces with NMK enabled, e.g. `[/Users/me/me-nsh]`.
    pub paths: Vec<PathBuf>,
    /// True while a desktop reservation exists, so idle hosts skip `ioreg`.
    pub probe_lock: bool,
}

/// Free-space floor in bytes, e.g. `GSDV_NMK_MIN_FREE_MB=500` -> 524_288_000.
pub(crate) fn min_free_bytes() -> u64 {
    std::env::var("GSDV_NMK_MIN_FREE_MB")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_MIN_FREE_MB)
        .saturating_mul(1024 * 1024)
}

/// Probe cadence, e.g. `GSDV_NMK_TICK_MS=200` in E2E -> 200 ms.
pub(crate) fn tick_interval() -> Duration {
    let ms = std::env::var("GSDV_NMK_TICK_MS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|ms| *ms >= 50)
        .unwrap_or(DEFAULT_TICK_MS);
    Duration::from_millis(ms)
}

/// Free bytes for the volume holding `path`, e.g. `/` -> Some(36_000_000_000).
/// `GSDV_NMK_FAKE_FREE_FILE` (a file holding MiB) replaces the real value so E2E can fill the disk.
#[cfg(unix)]
pub(crate) fn free_bytes(path: &std::path::Path) -> Option<u64> {
    if let Some(fake) = std::env::var("GSDV_NMK_FAKE_FREE_FILE")
        .ok()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| text.trim().parse::<u64>().ok())
    {
        // Test hook: the file holds a free-space figure in MiB that E2E can change at runtime.
        return Some(fake.saturating_mul(1024 * 1024));
    }
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY: `path` is NUL-terminated and `stat` is a valid out pointer for statvfs.
    let rc = unsafe { libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    // SAFETY: statvfs returned success and initialized the struct.
    let stat = unsafe { stat.assume_init() };
    #[allow(clippy::unnecessary_cast)]
    Some((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
}

/// Report no figure on platforms without statvfs, e.g. Windows -> None.
#[cfg(not(unix))]
pub(crate) fn free_bytes(_path: &std::path::Path) -> Option<u64> {
    None
}

/// Check the console session lock, e.g. a locked Mac -> true.
/// `GSDV_NMK_SCREEN_LOCK_FILE` replaces the probe: the file existing means locked.
pub(crate) async fn screen_locked() -> bool {
    if let Some(file) = std::env::var_os("GSDV_NMK_SCREEN_LOCK_FILE") {
        return std::path::Path::new(&file).exists();
    }
    if !cfg!(target_os = "macos") {
        return false;
    }
    // The key only appears in IOConsoleUsers while the session is locked.
    tokio::process::Command::new("ioreg")
        .args(["-n", "Root", "-d1"])
        .kill_on_drop(true)
        .output()
        .await
        .is_ok_and(|out| {
            String::from_utf8_lossy(&out.stdout).contains("\"CGSSessionScreenIsLocked\"=Yes")
        })
}

/// Declare user activity so a passwordless lock screen and the display wake up.
/// Example: locked -> `caffeinate -u -t 1`. The test hook removes a lock file that says `wakeable`.
pub(crate) async fn wake_display() {
    if let Some(file) = std::env::var_os("GSDV_NMK_SCREEN_LOCK_FILE") {
        let path = std::path::Path::new(&file);
        if std::fs::read_to_string(path).is_ok_and(|text| text.trim() == "wakeable") {
            let _ = std::fs::remove_file(path);
        }
        return;
    }
    if cfg!(target_os = "macos") {
        let _ = tokio::process::Command::new("caffeinate")
            .args(["-u", "-t", "1"])
            .kill_on_drop(true)
            .status()
            .await;
    }
}

/// Run the periodic probe until the app closes, e.g. every 5 s send one report.
pub(crate) async fn run_ticks(
    mut watch: watch::Receiver<TickWatch>,
    send: impl Fn(TickReport) -> bool,
) {
    let interval = tick_interval();
    loop {
        tokio::time::sleep(interval).await;
        let current = watch.borrow_and_update().clone();
        let paths = current.paths;
        let free = tokio::task::spawn_blocking(move || {
            paths
                .into_iter()
                .map(|path| {
                    // Worktrees, build caches and each K's TMPDIR live under the NMK folder,
                    // which can sit on another volume than the workspace; the lower one counts.
                    let nmk = super::nmk_worktree::workspace_dir(&path)
                        .and_then(|dir| dir.ancestors().find(|a| a.exists()).map(Path::to_owned));
                    let free = [Some(path.as_path()), nmk.as_deref()]
                        .into_iter()
                        .flatten()
                        .filter_map(free_bytes)
                        .min();
                    (path, free)
                })
                .collect()
        })
        .await
        .unwrap_or_default();
        let locked = if current.probe_lock {
            Some(screen_locked().await)
        } else {
            None
        };
        if !send(TickReport { free, locked }) {
            return;
        }
    }
}

/// Own one `caffeinate` child while any NMK agent is busy, e.g. busy -> spawn, idle -> kill.
/// The UI only flips the watch value; spawning and killing happen on the runtime.
pub(crate) async fn hold_awake(mut busy: watch::Receiver<bool>) {
    let mut child: Option<tokio::process::Child> = None;
    loop {
        let want = *busy.borrow_and_update();
        if want && child.is_none() && cfg!(target_os = "macos") {
            // -d keeps the display on (display sleep locks the session and breaks screenshots and
            // AX trees), -i blocks idle sleep, -s system sleep on AC power, -w ties it to gsdv.
            child = tokio::process::Command::new("caffeinate")
                .args(["-d", "-i", "-s", "-w", &std::process::id().to_string()])
                .kill_on_drop(true)
                .spawn()
                .ok();
        } else if !want && let Some(mut running) = child.take() {
            let _ = running.kill().await;
        }
        if busy.changed().await.is_err() {
            return;
        }
    }
}

/// Recognize a write failure caused by a full disk, e.g. "No space left on device" -> true.
pub(crate) fn is_disk_full(error: &str) -> bool {
    let reason = error.to_ascii_lowercase();
    [
        "no space left on device",
        "enospc",
        "database or disk is full",
        "disk quota exceeded",
        "os error 28",
    ]
    .iter()
    .any(|needle| reason.contains(needle))
}
