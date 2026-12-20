//! The runtime side of [`crate::workspace_env`]: after a workflow load of a workspace whose NMK
//! engine passed its git check, one job task per workspace checks the test-machine lease gate
//! (and keeps gsdv's set current); the drain owns the gate in the ledger's runtime field
//! (`NmkState::lease_gate`), shows the question in 待确认 when it does not pass, and starts M
//! once it does. The user's click on a choice is written by the same task, in order.
use super::*;
use crate::workspace_env::{CHOICES, Gate};
use tokio::sync::mpsc;

/// One workspace's root-file jobs (runtime state of its NMK view).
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
    /// Write the user's choice ([`crate::workspace_env::answer`]).
    Answer(String),
}

/// A finished job, handed back to the drain.
pub enum EnvDone {
    /// A check finished: whether the gate passes; Err why the files could not be read or written.
    Synced(Result<bool, String>),
    /// The user's choice was written; Err why not.
    Answered(Result<(), String>),
}

impl WorkspaceRuntime {
    /// Check the gate after a workflow load or the git check, once both happened.
    /// Example: load while a check runs -> one more check after it.
    pub fn workspace_env_sync(&mut self, path: &Path) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let facts = self.nmk_facts(index);
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        if !view.git_ready || !facts.loaded {
            return;
        }
        if view.env.syncing {
            view.env.again = true;
            return;
        }
        view.env.syncing = true;
        self.workspace_env_job(index, Job::Sync);
    }

    /// The user clicked a choice of the gate's question in 待确认.
    /// Example: "只在本机测试" while asking -> AGENTS.md is written, then M starts.
    pub(super) fn workspace_env_choose(&mut self, index: usize, choice: &str) {
        let gate = &mut self.slots[index].data.nmk.lease_gate;
        if *gate != Gate::Asking || !CHOICES.contains(&choice) {
            return;
        }
        *gate = Gate::Answering;
        self.workspace_env_job(index, Job::Answer(choice.to_owned()));
    }

    /// A job finished. Example: Synced(Ok(false)) -> the question shows; Answered(Ok) -> M starts.
    pub(super) fn workspace_env_done(&mut self, path: &Path, done: EnvDone) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let gate = self.slots[index].data.nmk.lease_gate;
        let next = match done {
            EnvDone::Synced(result) => {
                let again = self.slots[index].nmk.as_mut().is_some_and(|view| {
                    view.env.syncing = false;
                    std::mem::take(&mut view.env.again)
                });
                if again {
                    self.workspace_env_sync(path);
                }
                match result {
                    Ok(true) => Gate::Passed,
                    // A check that read the files before the user's choice was written.
                    Ok(false) if gate == Gate::Answering => gate,
                    Ok(false) => Gate::Asking,
                    Err(error) => {
                        log::warn!("lease gate of {}: {error}", path.display());
                        self.push_toast(
                            format!("AGENTS.md / Makefile: {error}"),
                            ToastLevel::Error,
                        );
                        gate
                    }
                }
            }
            EnvDone::Answered(Ok(())) => Gate::Passed,
            EnvDone::Answered(Err(error)) => {
                self.push_toast(format!("AGENTS.md / Makefile: {error}"), ToastLevel::Error);
                Gate::Asking
            }
        };
        self.slots[index].data.nmk.lease_gate = next;
        if next.passed() && !gate.passed() {
            // M waited for the gate: it starts now if it has work.
            self.resume_nmk_workspace(index);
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
/// Example: [Sync, Answer] -> Synced, then Answered.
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
                Job::Answer(choice) => EnvDone::Answered(
                    crate::task::spawn_blocking(move || {
                        crate::workspace_env::answer(&dir, &choice)
                    })
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|result| result.map_err(|error| error.to_string())),
                ),
            };
            if !(tx)(RuntimeEvent::WorkspaceEnv(path.clone(), done)) {
                return;
            }
        }
    });
    sender
}
