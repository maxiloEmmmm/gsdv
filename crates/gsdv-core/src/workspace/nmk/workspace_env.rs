//! The runtime side of [`crate::workspace_env`]: one job task per workspace runs its lease gate
//! file work in order, the only writer of those files: a check after a workflow load of a
//! workspace whose NMK engine passed its git check (keeping gsdv's set current), and
//! `gsdv lease setup` from the socket. The drain owns the gate ([`WorkspaceNodes`]'s
//! `lease_gate`) and its 待确认 item in NS Main: raised when a check finds the lease unsettled,
//! withdrawn as soon as one passes. Until then only Main's main dialogue runs.
use super::*;
use crate::lease_cli::Reply;
use crate::workspace::nmk_entry::EngineStage;
use crate::workspace_env::{Check, Gate, Setup};
use tokio::sync::{mpsc, oneshot};

/// One workspace's lease gate file work (runtime state of its NMK view).
#[derive(Default)]
pub struct EnvState {
    /// A check is queued or running.
    syncing: bool,
    /// Another load finished meanwhile: check once more after this one.
    again: bool,
    /// The job task, started by the first job.
    jobs: Option<mpsc::UnboundedSender<Job>>,
}

/// Work for the job task, run in the order sent.
enum Job {
    /// Check the gate ([`crate::workspace_env::sync`]).
    Sync,
    /// Record the user's choice ([`crate::workspace_env::setup`]), then reply to the caller.
    Setup(Setup, oneshot::Sender<Reply>),
}

/// A finished job, handed back to the drain.
pub enum EnvDone {
    /// A check finished: what it found; Err why the files could not be read or written.
    Synced(Result<Check, String>),
    /// A setup finished: the recorded line, or why not; and the waiting caller.
    SetUp(Result<&'static str, String>, oneshot::Sender<Reply>),
}

impl WorkspaceRuntime {
    /// Check the gate after a workflow load or a setup, once the engine is ready and the
    /// workflow loaded. Example: load while a check runs -> one more check after it.
    pub(super) fn workspace_env_sync(&mut self, path: &Path) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        if view.engine() != EngineStage::Ready || !view.facts.loaded {
            return;
        }
        if view.env.syncing {
            view.env.again = true;
            return;
        }
        view.env.syncing = true;
        self.workspace_env_job(index, Job::Sync);
    }

    /// `gsdv lease setup` arrived: queue it on the workspace's job task. Example: Local for an
    /// open NMK workspace -> AGENTS.md records local-only, the caller gets the line, the gate
    /// is checked again; a workspace not open -> Err at once.
    pub(super) fn workspace_env_setup(
        &mut self,
        workspace: &Path,
        choice: Setup,
        reply: oneshot::Sender<Reply>,
    ) {
        let open = self
            .slot_index_by_path(workspace)
            .filter(|&index| self.slots[index].nmk.is_some());
        let Some(index) = open else {
            let _ = reply.send(Err(format!(
                "{} is not an open NMK workspace in this gsdv",
                workspace.display()
            )));
            return;
        };
        self.workspace_env_job(index, Job::Setup(choice, reply));
    }

    /// A job finished. Example: Synced(Ok(Ask)) -> Discussing, the gate item d3 is raised;
    /// Synced(Ok(Passed)) -> every agent may start, d3 is gone; SetUp(Ok(line)) -> the caller gets the line, the gate is checked again.
    pub(super) fn workspace_env_done(&mut self, path: &Path, done: EnvDone) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let result = match done {
            EnvDone::Synced(result) => result,
            EnvDone::SetUp(written, reply) => {
                let ok = written.is_ok();
                let _ = reply.send(written.map(|line| serde_json::Value::String(line.to_owned())));
                if ok {
                    self.workspace_env_sync(path);
                }
                return;
            }
        };
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        view.env.syncing = false;
        let again = std::mem::take(&mut view.env.again);
        match result {
            Ok(check) => {
                view.lease_gate = match check {
                    Check::Passed => Gate::Passed,
                    Check::Ask => Gate::Discussing,
                };
                self.workspace_env_item(index);
                self.nmk_resume_held(index);
            }
            Err(error) => {
                let unchecked = view.lease_gate == Gate::Unchecked;
                self.nmk_drop_held(index, &error, |_| unchecked);
                log::warn!("lease gate of {}: {error}", path.display());
                self.push_toast(format!("AGENTS.md / Makefile: {error}"), ToastLevel::Error);
            }
        }
        if again {
            self.workspace_env_sync(path);
        }
        self.mark_render_dirty();
    }

    /// Bring the gate's 待确认 item in line with the gate; the ledger is edited only when it
    /// differs. Example: Discussing without an item -> d3 in NS Main; Passed with d3 pending
    /// -> d3 withdrawn by gsdv; Discussing with d3 (also from before a restart) -> nothing.
    fn workspace_env_item(&mut self, index: usize) {
        let passed = self.slots[index]
            .nmk
            .as_ref()
            .is_some_and(|view| view.lease_gate.passed());
        let item = match self.nmk_ledger(index) {
            Ok(ledger) => ledger.pending_gate().map(str::to_owned),
            Err(_) => return,
        };
        if passed == item.is_none() {
            return;
        }
        let at = crate::file_sink::now_ms();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let changed = match item {
            Some(id) => ledger.withdraw(&id, "gsdv", "测试机租约已定", at).map(drop),
            None => ledger.raise_gate(at).map(drop),
        };
        if let Err(error) = changed {
            log::warn!("NMK could not update the lease gate's item: {error}");
        }
    }

    /// Send a job to the workspace's job task, starting it on first use.
    /// Example: Job::Sync -> it runs after the jobs before it.
    fn workspace_env_job(&mut self, index: usize, job: Job) {
        let path = self.slots[index].data.path.clone();
        let tx = self.app_event_tx.clone();
        let runtime = self.background_runtime.clone();
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        let jobs = view
            .env
            .jobs
            .get_or_insert_with(|| spawn_jobs(&runtime, path, tx));
        let _ = jobs.send(job);
    }
}

/// The job task of one workspace: each job's blocking IO in order, its result to the drain.
/// Example: [Sync, Setup(Local)] -> Synced, then SetUp.
fn spawn_jobs(
    runtime: &Arc<tokio::runtime::Runtime>,
    path: PathBuf,
    tx: EventSink,
) -> mpsc::UnboundedSender<Job> {
    let (sender, mut receiver) = mpsc::unbounded_channel::<Job>();
    crate::task::spawn_on(runtime, async move {
        while let Some(job) = receiver.recv().await {
            let dir = path.clone();
            let done = match job {
                Job::Sync => EnvDone::Synced(
                    crate::task::spawn_blocking(move || crate::workspace_env::sync(&dir))
                        .await
                        .map_err(|error| error.to_string())
                        .and_then(|result| result.map_err(|error| error.to_string())),
                ),
                Job::Setup(choice, reply) => EnvDone::SetUp(
                    crate::task::spawn_blocking(move || crate::workspace_env::setup(&dir, choice))
                        .await
                        .map_err(|error| error.to_string())
                        .and_then(|result| result.map_err(|error| error.to_string())),
                    reply,
                ),
            };
            if !(tx)(RuntimeEvent::WorkspaceEnv(path.clone(), done)) {
                return;
            }
        }
    });
    sender
}
