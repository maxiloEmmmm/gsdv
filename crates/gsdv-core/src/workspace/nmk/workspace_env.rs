//! The runtime side of [`crate::workspace_env`]: after a workflow load of a workspace whose NMK
//! engine passed its git check, one job task per workspace checks the test-machine lease gate
//! (and keeps gsdv's set current); the drain owns the gate in the ledger's runtime field
//! (`NmkState::lease_gate`), shows the question in 待确认 when it does not pass, and starts M
//! once it does. The user's click on a choice is written by the same task, in order.
use super::*;
use crate::workspace_env::{CHOICES, Check, Gate};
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
    /// A check finished: what it found; Err why the files could not be read or written.
    Synced(Result<Check, String>),
    /// The user's choice was written: what it leaves; Err why not.
    Answered(Result<Check, String>),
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

    /// A job finished. Example: Synced(Ok(Ask)) -> the question shows; Answered(Ok(Passed)) -> M
    /// starts; Answered(Ok(Providing)) -> the workspace N is started with a note.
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
                    Ok(Check::Passed) => Gate::Passed,
                    // A check that read the files before the user's choice was written.
                    Ok(_) if gate == Gate::Answering => gate,
                    Ok(Check::Ask) => Gate::Asking,
                    Ok(Check::Providing) => Gate::Providing,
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
            EnvDone::Answered(Ok(Check::Providing)) => {
                self.workspace_env_hand_to_n(index);
                Gate::Providing
            }
            EnvDone::Answered(Ok(_)) => Gate::Passed,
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

    /// The user chose to provide the lease targets: the workspace N gets a note and is started
    /// to work it out with the user. Example: n-ws not running -> started, its digest has the note.
    fn workspace_env_hand_to_n(&mut self, index: usize) {
        let note = "[测试机租约] 用户选择自己提供测试机租约。和用户商量他要怎样占用测试机，让工作区根目录的 Makefile 提供 lease-acquire、lease-release、lease-take、lease-list 四个目标（用户同意后可以由你来写）。四个目标都有后 gsdv 自动放行 M 和 K；在那之前它们不启动。";
        let entry = crate::nmk_mailbox::MailEntry {
            dedupe: false,
            ..crate::nmk_mailbox::MailEntry::new(None, note.to_owned())
        };
        let n = crate::nmk_model::WORKSPACE_N;
        self.nmk_notify(index, n, None, entry);
        if !self.nmk_host_running(index, n)
            && let Err(error) = self.launch_nmk_node(index, n, true)
        {
            self.push_toast(format!("{n}: {error}"), ToastLevel::Error);
        }
    }

    /// An N's turn ended while the user provides the lease targets: check the Makefile again.
    /// Example: n-ws wrote the four targets and ended its turn -> the gate passes, M starts.
    pub(super) fn workspace_env_after_n_turn(&mut self, path: &Path, agent: &str) {
        let providing = self
            .slot_index_by_path(path)
            .is_some_and(|index| self.slots[index].data.nmk.lease_gate == Gate::Providing);
        if providing && crate::nmk_model::NmkRole::of(agent) == Some(crate::nmk_model::NmkRole::N) {
            self.workspace_env_sync(path);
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
