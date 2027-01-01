//! Tests gsdv can run again: one interface with two makers behind it.
//!
//! The interface is three make targets of the workspace (`verify-list`, `verify-run`,
//! `verify-show`) that print one JSON object per line ([`line`]). A workspace either has them in
//! its own Makefile ([`own`]) or chose gsdv's ([`scripts`]: the scripts of the repository's
//! `tests/e2e/`, or any command). The NMK runtime calls [`list`] and [`run`] and knows no more:
//! not the framework, nor how the product gets onto a machine. Who holds the machine meanwhile is
//! settled before, by the workspace's leases ([`hold`]).
mod child;
pub mod cli;
mod found;
pub mod hold;
pub mod line;
mod own;
mod parent;
mod saved;
pub mod scripts;

use crate::nmk_verify::Kept;
pub use child::sweep_rooms;
pub use line::{Line, Metric, Report, Step, TestReport, Verdict};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Who runs the tests of a workspace, e.g. Own: the targets of its Makefile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// The workspace's own `verify-*` targets.
    Own,
    /// gsdv itself: scripts and commands of the repository.
    Gsdv,
}

/// One test that can be run, as `verify-list` prints it, e.g. {"name": "tasks", "minutes": 3}.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    /// What `--run` names, e.g. "tasks/重启后还在"; of gsdv's own also a script, e.g. "tasks".
    pub name: String,
    /// What it occupies on a machine, in the words of `gsdv lease`: {"svc-a": "shared"}; empty:
    /// the whole machine.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub resources: BTreeMap<String, String>,
    /// Longest it may take, e.g. 10; None: 30.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u64>,
}

/// One run: some tests of one tree on one machine, everything put there once.
/// Example: tasks/重启后还在 and tasks/重名 of runs/svc-…/r9c on lab1.
#[derive(Debug, Clone)]
pub struct Ask {
    /// Workspace root, e.g. /w.
    pub workspace: PathBuf,
    /// Root of the code to test, e.g. a checkout of the candidate.
    pub dir: PathBuf,
    /// What to run, each once, e.g. ["tasks/重启后还在", "make unit"].
    pub tests: Vec<String>,
    /// The machine, e.g. Some("lab1"); None: on this computer.
    pub machine: Option<String>,
    /// Who holds it, e.g. "ws/gsdv/c34".
    pub holder: String,
    /// An existing directory for logs and whatever the tests leave, kept by the caller.
    pub out: PathBuf,
    /// `GSDV_NMK_PROC` of everything started ([`crate::nmk_procs::MARKER_ENV`]).
    pub marker: String,
}

/// Every test of `dir`, e.g. By::Gsdv with tests/e2e/tasks.sh -> [tasks]. Err: why it cannot tell.
pub async fn list(by: By, ask: &Ask) -> Result<Vec<Listed>, String> {
    match by {
        By::Own => own::list(ask).await,
        By::Gsdv => scripts::list(&ask.dir).await,
    }
}

/// The entry `test` is run by, or None when `dir` has no such test. gsdv's own takes a script,
/// one test of a script, and everything else as a command.
/// Example: (Gsdv, [tasks], "tasks/重启后还在") -> tasks; (Own, [重启后还在], "重名") -> None.
pub fn find(by: By, listed: &[Listed], test: &str) -> Option<Listed> {
    match by {
        By::Own => listed.iter().find(|entry| entry.name == test).cloned(),
        By::Gsdv => Some(scripts::find(listed, test)),
    }
}

/// Run `ask.tests` once and report each of them, one that printed no result as [`Verdict::Broken`]
/// or Fail (it ran and said nothing). `heard` gets every line as it comes. Err: nothing could be
/// run at all, or `kept` ended (the run is stopped, the tests had time to clean up).
/// Example: [tasks/重启后还在] -> Report {tests: {"tasks/重启后还在": Pass, 3 steps}}.
pub async fn run(
    by: By,
    ask: &Ask,
    listed: &[Listed],
    heard: &mut (dyn FnMut(&Line) + Send),
    kept: &mut Kept,
) -> Result<Report, String> {
    match by {
        By::Own => own::run(ask, listed, heard, kept).await,
        By::Gsdv => scripts::run(ask, listed, heard, kept).await,
    }
}
