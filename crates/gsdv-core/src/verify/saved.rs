//! `<out>/report.json`: what came of a run, for `gsdv verify show`.
use super::Report;
use std::path::{Path, PathBuf};

/// The report's file in the output directory `out`. Example: /tmp/o -> /tmp/o/report.json.
fn path(out: &Path) -> PathBuf {
    out.join("report.json")
}

/// Keep `report` beside the logs; a failure costs only `verify show` and is logged.
pub(super) async fn save(out: &Path, report: &Report) {
    let text = serde_json::to_vec_pretty(report).unwrap_or_default();
    if let Err(error) = tokio::fs::write(path(out), text).await {
        log::warn!("{}: {error}", path(out).display());
    }
}

/// Read it back (blocking). Example: a directory without a run -> Err naming the missing file.
pub(super) fn load(out: &Path) -> Result<Report, String> {
    let path = path(out);
    let text =
        std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}
