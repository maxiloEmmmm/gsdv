//! The verification and landing line of a workspace: its runtime state (what runs in this
//! process), the background job outcomes that come back through the one event queue, and the
//! moments it is driven from a workflow load.
use super::*;
use crate::nmk_ledger::LaneKey;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// What the line runs in this process (never saved: a restart starts it again from the
/// ledger). Example: c34's gate running, lane (., main) squashing c30.
#[derive(Default)]
pub struct LineState {
    /// Changes whose recorded `--cmd` run is running here, e.g. {"c34"}.
    pub(super) verifies_live: BTreeSet<String>,
    /// Lanes with a job running, e.g. {(., main)}.
    pub(super) merging: BTreeSet<LaneKey>,
    /// Lanes that failed, not tried again before this instant.
    pub(super) lane_retry_at: BTreeMap<LaneKey, Instant>,
    /// The last lane error shown, so a repeat is not toasted again.
    pub(super) lane_error: Option<String>,
    /// Lanes whose trial worktree was checked since gsdv started.
    pub(super) trials_checked: BTreeSet<LaneKey>,
    /// A deferred check-off may be tried on the next lane pass (one try per trigger).
    pub(super) tick_retry: bool,
    /// A look at the lanes' branch heads is running.
    pub(super) probing: bool,
    /// Recorded runs were resumed after this start (once the engine and the first load are in).
    pub(super) resumed: bool,
}

/// A finished background job of the line, e.g. the worktree of c34 is ready.
pub enum LineDone {
    /// Worktrees of one command were returned or rebuilt.
    Worktree(Box<super::worktree::TreeDone>),
    /// The git check of a `result` finished.
    Result(Box<super::result::ResultCheck>),
    /// A `--cmd` run finished.
    Verify(Box<super::verify::VerifyDone>),
    /// A lane job finished: (workspace, lane, job, outcome).
    Lane(
        PathBuf,
        LaneKey,
        super::lane::LaneJob,
        super::lane::LaneDone,
    ),
    /// A look at the lanes' branch heads finished.
    Probe(PathBuf, super::probe::RepoProbe),
    /// A failed lane's pause is over: run the lanes again, e.g. after 30 s.
    Retry(PathBuf),
}

impl std::fmt::Debug for LineDone {
    /// Name the job, e.g. "Lane(. · main)".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Worktree(_) => write!(f, "Worktree"),
            Self::Result(_) => write!(f, "Result"),
            Self::Verify(_) => write!(f, "Verify"),
            Self::Lane(_, key, _, _) => write!(f, "Lane({key})"),
            Self::Probe(..) => write!(f, "Probe"),
            Self::Retry(_) => write!(f, "Retry"),
        }
    }
}

impl WorkspaceRuntime {
    /// Apply a finished job of the line, then release holds whose waits are done.
    /// Example: Verify(c34 passed) -> k13's delivery recorded, the lanes run.
    pub(super) fn nmk_line_done(&mut self, done: LineDone) {
        let path = match &done {
            LineDone::Worktree(done) => done.path.clone(),
            LineDone::Result(check) => check.path.clone(),
            LineDone::Verify(done) => done.path.clone(),
            LineDone::Lane(path, ..) | LineDone::Probe(path, _) | LineDone::Retry(path) => {
                path.clone()
            }
        };
        match done {
            LineDone::Worktree(done) => self.nmk_worktree_done(*done),
            LineDone::Result(check) => self.nmk_result_checked(*check),
            LineDone::Verify(done) => self.nmk_verify_done(*done),
            LineDone::Lane(path, key, job, result) => self.nmk_merged(&path, key, job, result),
            LineDone::Probe(path, probe) => self.nmk_repos_probed(&path, probe),
            LineDone::Retry(path) => {
                if let Some(index) = self.slot_index_by_path(&path) {
                    self.nmk_run_merge(index);
                }
            }
        }
        if let Some(index) = self.slot_index_by_path(&path) {
            self.nmk_release_waits(index);
        }
        self.mark_render_dirty();
    }

    /// A workflow load was installed: once the engine is in, recorded `--cmd` runs resume
    /// (whether or not the lease gate passed), the lanes look at their branch heads, landings
    /// held for prerequisites try again and the lanes run.
    /// Example: restart with c34's gate recorded as running -> it runs again from the start.
    pub(super) fn nmk_line_loaded(&mut self, index: usize) {
        if !self.nmk_line_ready(index) {
            return;
        }
        let view = self.slots[index].nmk.get_or_insert_default();
        let first = !std::mem::replace(&mut view.line.resumed, true);
        view.line.tick_retry = true;
        if first {
            self.nmk_verify_resume(index);
        }
        self.nmk_retry_prerequisites(index);
        self.nmk_probe_repos(index);
        self.nmk_run_merge(index);
    }

    /// The line's state of a workspace, created on first use, e.g. to mark a lane busy.
    pub(super) fn nmk_line(&mut self, index: usize) -> &mut LineState {
        &mut self.slots[index].nmk.get_or_insert_default().line
    }

    /// Post a finished job to the app's one event queue, e.g. from a background task.
    pub(super) fn nmk_line_sink(&self) -> impl Fn(LineDone) + Send + Sync + 'static {
        let tx = self.app_event_tx.clone();
        move |done| {
            (tx)(RuntimeEvent::Line(Box::new(done)));
        }
    }
}
