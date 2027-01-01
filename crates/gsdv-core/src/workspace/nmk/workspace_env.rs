//! The runtime side of [`crate::workspace_env`]: one job task per workspace runs its gate's
//! file work in order, the only writer of those files: a check after a workflow load of a
//! workspace whose NMK engine passed its git check (keeping gsdv's set current), and
//! `gsdv lease setup` and `gsdv verify setup` from the socket. The drain owns the gate
//! ([`WorkspaceNodes`]'s `lease_gate`) and its 待确认 item in NS Main: raised when a check finds
//! something the user has to choose, saying what is left, withdrawn as soon as one passes. Until
//! then only Main's main dialogue runs.
use super::*;
use crate::lease_cli::Reply;
use crate::workspace::nmk_entry::EngineStage;
use crate::workspace_env::{Check, Gate, Missing};
use tokio::sync::{mpsc, oneshot};

/// One workspace's gate file work (runtime state of its NMK view).
#[derive(Default)]
pub struct EnvState {
    /// A check is queued or running.
    syncing: bool,
    /// Another load finished meanwhile: check once more after this one.
    again: bool,
    /// The job task, started by the first job.
    jobs: Option<mpsc::UnboundedSender<Job>>,
}

/// Records a choice of the user in the workspace root and returns the recorded line, e.g.
/// [`crate::workspace_env::setup_verify`].
type Record = Box<dyn FnOnce(&Path) -> std::io::Result<&'static str> + Send>;

/// Work for the job task, run in the order sent.
enum Job {
    /// Check the gate ([`crate::workspace_env::sync`]).
    Sync,
    /// Record the user's choice, then reply to the caller.
    Setup(Record, oneshot::Sender<Reply>),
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

    /// `gsdv lease setup` or `gsdv verify setup` arrived: queue it on the workspace's job task.
    /// Example: `setup(…, Local)` for an open NMK workspace -> AGENTS.md records local-only, the
    /// caller gets the line, the gate is checked again; a workspace not open -> Err at once.
    pub(super) fn workspace_env_setup(
        &mut self,
        workspace: &Path,
        record: impl FnOnce(&Path) -> std::io::Result<&'static str> + Send + 'static,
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
        self.workspace_env_job(index, Job::Setup(Box::new(record), reply));
    }

    /// A job finished. Example: Synced(Ok(Ask(both))) -> Discussing, the gate item d3 is raised;
    /// Synced(Ok(Passed)) -> every agent may start, d3 is gone; SetUp(Ok(line)) -> the caller
    /// gets the line, the gate is checked again.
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
                let missing = match check {
                    Check::Passed => None,
                    Check::Ask(missing) => Some(missing),
                };
                view.lease_gate = match missing {
                    None => Gate::Passed,
                    Some(_) => Gate::Discussing,
                };
                self.workspace_env_item(index, missing);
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

    /// Bring the gate's 待确认 item in line with what is `missing`; the ledger is edited only when
    /// it differs. Example: both missing without an item -> d3 in NS Main; then only the lease
    /// settled -> d3 says what is left; nothing missing with d3 pending -> d3 withdrawn by gsdv;
    /// the same missing with d3 (also from before a restart) -> nothing.
    fn workspace_env_item(&mut self, index: usize, missing: Option<Missing>) {
        let item = match self.nmk_ledger(index) {
            Ok(ledger) if ledger.gate_says(missing) => return,
            Ok(ledger) => ledger.pending_gate().map(str::to_owned),
            Err(_) => return,
        };
        let at = crate::file_sink::now_ms();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        let changed = match (missing, item) {
            (Some(missing), _) => ledger.raise_gate(missing, at).map(drop),
            (None, Some(id)) => ledger.withdraw(&id, "gsdv", "都定好了", at).map(drop),
            (None, None) => Ok(()),
        };
        if let Err(error) = changed {
            log::warn!("NMK could not update the workspace gate's item: {error}");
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
/// Example: [Sync, Setup(…)] -> Synced, then SetUp.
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
                Job::Setup(record, reply) => EnvDone::SetUp(
                    crate::task::spawn_blocking(move || record(&dir))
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
