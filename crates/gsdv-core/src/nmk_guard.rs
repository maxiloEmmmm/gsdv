//! Host guards for NMK execution: the tick cadence and sleep prevention. Both run on the
//! background runtime; the UI drain only receives the tick and flips the busy watch.
use std::time::Duration;
use tokio::sync::watch;

/// Default tick cadence, e.g. one tick every five seconds.
const DEFAULT_TICK_MS: u64 = 5_000;

/// Tick cadence, e.g. `GSDV_NMK_TICK_MS=200` in E2E -> 200 ms.
pub fn tick_interval() -> Duration {
    let ms = std::env::var("GSDV_NMK_TICK_MS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|ms| *ms >= 50)
        .unwrap_or(DEFAULT_TICK_MS);
    Duration::from_millis(ms)
}

/// Seconds from environment variable `name`, else `default`, e.g. ("GSDV_NMK_MAIL_NUDGE_SECS",
/// 30) unset -> 30 s.
pub fn seconds(name: &str, default: u64) -> Duration {
    let set = std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse().ok());
    Duration::from_secs(set.unwrap_or(default))
}

/// Own one `caffeinate` child while any NMK agent is busy, e.g. busy -> spawn, idle -> kill.
/// The UI only flips the watch value; spawning and killing happen on the runtime.
pub async fn hold_awake(mut busy: watch::Receiver<bool>) {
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
