//! Tests gsdv can run again: one interface with two makers behind it.
//!
//! The interface is three make targets of the workspace (`verify-list`, `verify-run`,
//! `verify-show`) that print one JSON object per line ([`line`]). A workspace either has them in
//! its own Makefile ([`own`]) or chose gsdv's ([`scripts`]: the scripts of the repository's
//! `tests/e2e/`, or any command). The NMK runtime calls [`list`] and [`run`] and knows no more:
//! not the framework, nor how the product gets onto a machine. Who holds the machine meanwhile is
//! settled before, by the workspace's leases ([`leases`]): tests on a machine wait in the queue of the
//! ledger and run in a process of their own ([`scene`], [`runner`]).
mod build;
mod child;
pub mod cli;
pub(crate) mod client;
mod found;
pub mod leases;
pub mod line;
mod own;
mod parent;
mod parts;
mod runner;
mod saved;
pub mod scene;
pub mod scripts;

use crate::lease::Claims;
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
    /// What the machine has to be, in the words of the machines' `tags`, e.g. ["x86"]; empty: any does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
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
    /// Longest all of them may take, e.g. 40.
    pub minutes: u64,
    /// The machine, e.g. Some("lab1"), or those of a test that needs several, the one under test first
    /// ([`crate::nmk_ledger::machines_of`]); None: on this computer.
    pub machine: Option<String>,
    /// What is taken of the machine under test, e.g. {"svc-a": Shared}; empty without one.
    pub takes: Claims,
    /// Who holds it, e.g. "ws/gsdv/c34".
    pub holder: String,
    /// Where what the tests need was built before ([`prepare`]), e.g. Some(<nmk dir>/builds/4be1…/files);
    /// None: nothing was.
    pub prepared: Option<PathBuf>,
    /// An existing directory for logs and whatever the tests leave, kept by the caller.
    pub out: PathBuf,
    /// `GSDV_NMK_PROC` of everything started ([`crate::nmk_procs::MARKER_ENV`]).
    pub marker: String,
}

impl Ask {
    /// The machine under test and the others the test uses with it, as it gets them in `MACHINE` and
    /// `PEERS`. Example: "lab1+lab2+lab3" -> ("lab1", "lab2,lab3"); "lab1" -> ("lab1", "");
    /// this computer -> ("", "").
    fn machines(&self) -> (String, String) {
        let place = self.machine.as_deref().unwrap_or_default();
        let mut names = crate::nmk_ledger::machines_of(place);
        let first = names.next().unwrap_or_default().to_owned();
        (first, names.collect::<Vec<_>>().join(","))
    }
}

/// Minutes of a test nobody said anything of.
pub(crate) const MINUTES: u64 = 30;

/// What is heard of a run while it goes on.
pub enum Heard<'a> {
    /// A line it printed, or one that says the same in gsdv's own words.
    Line(&'a Line),
    /// Nothing more comes of this test, which was asked for; the run may go on with others.
    Over(&'a str),
}

/// What a run is at, in the words shown. Example: after the first of three ended, a step of the second
/// -> "lab1 · 1/3 · 重启后还在：重启".
pub struct Progress {
    /// Where it runs, e.g. "lab1".
    place: String,
    /// How many tests it has.
    total: usize,
    /// How many ended.
    ended: usize,
}

impl Progress {
    /// Before the first line of `ask`'s run.
    pub fn new(ask: &Ask) -> Self {
        Self {
            place: crate::nmk_ledger::shown(ask.machine.as_deref().unwrap_or("本机")),
            total: ask.tests.len(),
            ended: 0,
        }
    }

    /// Take in what was heard: what it is at now; None: nothing to tell.
    pub fn heard(&mut self, one: &Heard<'_>) -> Option<String> {
        let what = match one {
            Heard::Line(Line::Stage { stage }) => stage.clone(),
            Heard::Line(Line::Step { test, step }) => format!("{test}：{step}"),
            Heard::Over(_) => {
                self.ended += 1;
                return None;
            }
            Heard::Line(_) => return None,
        };
        let (place, total) = (&self.place, self.total);
        let ended = self.ended.min(total);
        Some(format!("{place} · {ended}/{total} · {what}"))
    }
}

/// Every test of `dir`, e.g. By::Gsdv with tests/e2e/tasks.sh -> [tasks]. Err: why it cannot tell.
pub async fn list(by: By, ask: &Ask) -> Result<Vec<Listed>, String> {
    match by {
        By::Own => own::list(ask).await,
        By::Gsdv => scripts::list(&ask.dir).await,
    }
}

/// Build what `ask.tests` need on `machines` into `ask.prepared`, without touching one. `heard` gets
/// every line that is one of the interface. The machines it is built for: all, when the workspace does not say that it
/// chose some. Err: why it is not built.
/// Example: [lab1, lab2], it says {"machines": ["lab2"]} -> the folder holds what a run on lab2 puts there.
pub(crate) async fn prepare(
    ask: &Ask,
    machines: &[String],
    heard: &mut (dyn FnMut(&Line) + Send),
    kept: &mut Kept,
) -> Result<Vec<String>, String> {
    own::prepare(ask, machines, heard, kept).await
}

/// Run `ask.tests` once and report each of them, one that printed no result as [`Verdict::Broken`]
/// or Fail (it ran and said nothing). `heard` gets every line as it comes, and which test is over.
/// Err: nothing could be run at all, or `kept` ended (the run is stopped, the tests had time to
/// clean up).
/// Example: [tasks/重启后还在] -> Report {tests: {"tasks/重启后还在": Pass, 3 steps}}.
pub async fn run(
    by: By,
    ask: &Ask,
    heard: &mut (dyn FnMut(Heard<'_>) + Send),
    kept: &mut Kept,
) -> Result<Report, String> {
    match by {
        By::Own => own::run(ask, heard, kept).await,
        By::Gsdv => scripts::run(ask, heard, kept).await,
    }
}
