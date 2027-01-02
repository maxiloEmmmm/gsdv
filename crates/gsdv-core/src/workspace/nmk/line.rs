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
    /// The run of tests going on here per change, e.g. c34 -> attempt 81.
    pub(super) verifies_live: BTreeMap<String, super::verify::LiveRun>,
    /// Lanes with a job running, e.g. (., main) -> Land(c30).
    pub(super) merging: BTreeMap<LaneKey, super::lane::LaneJob>,
    /// Lanes that failed, not tried again before this instant.
    pub(super) lane_retry_at: BTreeMap<LaneKey, Instant>,
    /// The last lane error shown, so a repeat is not toasted again.
    pub(super) lane_error: Option<String>,
    /// Lanes whose trial worktree was checked since gsdv started.
    pub(super) trials_checked: BTreeSet<LaneKey>,
    /// Lanes whose owed check-offs could not go in, not tried again before this instant unless
    /// something happens that may have cleared the way (a landing, a `continue`, a load).
    pub(super) tick_retry_at: BTreeMap<LaneKey, Instant>,
    /// A look at the lanes' branch heads is running.
    pub(super) probing: bool,
    /// What test runs of an earlier gsdv left running is being ended (once per start).
    pub(super) sweeping: bool,
    /// That is done and the recorded runs were started again; no run starts before.
    pub(super) resumed: bool,
    /// What goes on here for the queue for the test machines. Written only by `queue.rs`.
    pub(super) queue: super::queue::QueueState,
}

/// A finished background job of the line, e.g. the worktree of c34 is ready.
pub enum LineDone {
    /// Worktrees of one command were returned or rebuilt.
    Worktree(Box<super::worktree::TreeDone>),
    /// The git check of a `result` finished.
    Result(Box<super::result::ResultCheck>),
    /// A run of tests finished.
    Verify(Box<super::verify::VerifyDone>),
    /// A run of tests goes on to something else.
    VerifyAt(Box<super::verify::VerifyAt>),
    /// The queue for the test machines goes on, e.g. a look at the machines ended.
    Queue(PathBuf, Box<super::queue::QueueEvent>),
    /// A lane job finished: (workspace, lane, job, outcome).
    Lane(
        PathBuf,
        LaneKey,
        super::lane::LaneJob,
        super::lane::LaneDone,
    ),
    /// A look at the lanes' branch heads finished.
    Probe(PathBuf, super::probe::RepoProbe),
    /// What test runs of an earlier gsdv left running is gone.
    Swept(PathBuf),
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
            Self::VerifyAt(_) => write!(f, "VerifyAt"),
            Self::Queue(..) => write!(f, "Queue"),
            Self::Lane(_, key, _, _) => write!(f, "Lane({key})"),
            Self::Probe(..) => write!(f, "Probe"),
            Self::Swept(_) => write!(f, "Swept"),
            Self::Retry(_) => write!(f, "Retry"),
        }
    }
}

impl WorkspaceRuntime {
    /// Apply a finished job of the line, then release holds whose waits are done.
    /// Example: Verify(c34 passed) -> k13's delivery recorded, the lanes run.
    pub(super) fn nmk_line_done(&mut self, done: LineDone) {
        // No wait of a change ends with these.
        let done = match done {
            LineDone::VerifyAt(told) => return self.nmk_verify_at(*told),
            LineDone::Queue(path, event) => return self.nmk_queue_event(&path, *event),
            done => done,
        };
        let path = match &done {
            LineDone::Worktree(done) => done.path.clone(),
            LineDone::Result(check) => check.path.clone(),
            LineDone::Verify(done) => done.path.clone(),
            LineDone::Lane(path, ..)
            | LineDone::Probe(path, _)
            | LineDone::Swept(path)
            | LineDone::Retry(path) => path.clone(),
            LineDone::VerifyAt(_) | LineDone::Queue(..) => return,
        };
        match done {
            LineDone::Worktree(done) => self.nmk_worktree_done(*done),
            LineDone::Result(check) => self.nmk_result_checked(*check),
            LineDone::Verify(done) => self.nmk_verify_done(*done),
            LineDone::VerifyAt(_) | LineDone::Queue(..) => {}
            LineDone::Lane(path, key, job, result) => self.nmk_merged(&path, key, job, result),
            LineDone::Probe(path, probe) => self.nmk_repos_probed(&path, probe),
            LineDone::Swept(path) => {
                if let Some(index) = self.slot_index_by_path(&path) {
                    self.nmk_line(index).resumed = true;
                    self.nmk_verify_resume(index);
                }
            }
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

    /// A workflow load was installed: once the engine is in, recorded test runs resume
    /// (whether or not the workspace's gate passed) as soon as what an earlier gsdv's runs left
    /// running is gone, the lanes look at their branch heads, landings
    /// held for prerequisites try again and the lanes run. Checkouts such a gsdv left are deleted
    /// in the background.
    /// Example: restart with c34's gate recorded as running -> it runs again from the start.
    pub(super) fn nmk_line_loaded(&mut self, index: usize) {
        if !self.nmk_line_ready(index) {
            return;
        }
        let path = self.slots[index].data.path.clone();
        let line = self.nmk_line(index);
        line.tick_retry_at.clear();
        if !std::mem::replace(&mut line.sweeping, true) {
            let sink = self.nmk_line_sink();
            crate::task::spawn_on(&self.background_runtime, async move {
                crate::nmk_runs::stop_orphans(&path).await;
                sink(LineDone::Swept(path.clone()));
                // The recorded runs start in checkouts of their own meanwhile.
                crate::nmk_runs::remove_orphans(&path).await;
            });
        }
        self.nmk_retry_prerequisites(index);
        self.nmk_release_joint(index);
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
