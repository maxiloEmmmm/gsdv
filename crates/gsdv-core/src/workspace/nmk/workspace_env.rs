//! The runtime side of [`crate::workspace_env`]: one job task per workspace runs its lease gate
//! file work in order, the only writer of those files: a check after a workflow load of a
//! workspace whose NMK engine passed its git check (keeping gsdv's set current), and
//! `gsdv lease setup` from the socket. The drain owns the gate in the ledger's runtime field
//! (`NmkState::lease_gate`). When nothing is chosen the workspace N gets a note (once per gsdv
//! run) to discuss it with the user; a setup and every N turn end check again, and M starts
//! once it passes.
use super::*;
use crate::lease_cli::Reply;
use crate::workspace_env::{Check, Gate, Setup};
use tokio::sync::{mpsc, oneshot};

/// The note n-ws gets when the workspace has no lease choice.
const NOTE: &str = "[测试机租约] 工作区还没定测试机怎么用：和用户讨论三种做法——gsdv 开箱即用（多台机器登记在 .gsdv/machines.json）、只在本机测试、工作区 Makefile 自带 lease-acquire/lease-release/lease-take/lease-list 四个目标。定了就运行 `gsdv lease setup gsdv` 或 `gsdv lease setup local`；自带的就和用户把 Makefile 的四个目标写好。选 gsdv 开箱即用的，再和用户确认有哪几台机器、各自地址，写进 .gsdv/machines.json。定下之前 M 和 K 不启动。";

/// One workspace's lease gate file work (runtime state of its NMK view).
#[derive(Default)]
pub struct EnvState {
    /// A check is queued or running.
    syncing: bool,
    /// Another load finished meanwhile: check once more after this one.
    again: bool,
    /// n-ws already got [`NOTE`] in this gsdv run.
    noted: bool,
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
    /// Check the gate after a workflow load, the git check, a setup or an N's turn, once the
    /// load and the git check both happened. Example: load while a check runs -> one more check
    /// after it.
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

    /// A job finished. Example: Synced(Ok(Ask)) -> Discussing, n-ws gets the note the first
    /// time; Synced(Ok(Passed)) after Discussing -> M starts; SetUp(Ok(line)) -> the caller gets
    /// the line, the gate is checked again.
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
        let gate = self.slots[index].data.nmk.lease_gate;
        let again = self.slots[index].nmk.as_mut().is_some_and(|view| {
            view.env.syncing = false;
            std::mem::take(&mut view.env.again)
        });
        if again {
            self.workspace_env_sync(path);
        }
        let next = match result {
            Ok(Check::Passed) => Gate::Passed,
            Ok(Check::Ask) => {
                self.workspace_env_hand_to_n(index);
                Gate::Discussing
            }
            Err(error) => {
                log::warn!("lease gate of {}: {error}", path.display());
                self.push_toast(format!("AGENTS.md / Makefile: {error}"), ToastLevel::Error);
                gate
            }
        };
        self.slots[index].data.nmk.lease_gate = next;
        if next.passed() && !gate.passed() {
            // M waited for the gate: it starts now if it has work.
            self.resume_nmk_workspace(index);
        }
    }

    /// Nothing is chosen: the first time in this gsdv run, the workspace N gets [`NOTE`] and is
    /// started to discuss it with the user. Example: n-ws not running -> started, its digest
    /// has the note; a later check -> nothing sent.
    fn workspace_env_hand_to_n(&mut self, index: usize) {
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        if std::mem::replace(&mut view.env.noted, true) {
            return;
        }
        let entry = crate::nmk_mailbox::MailEntry {
            dedupe: false,
            ..crate::nmk_mailbox::MailEntry::new(None, NOTE.to_owned())
        };
        let n = crate::nmk_model::WORKSPACE_N;
        self.nmk_notify(index, n, None, entry);
        if !self.nmk_host_running(index, n)
            && let Err(error) = self.launch_nmk_node(index, n, true)
        {
            self.push_toast(format!("{n}: {error}"), ToastLevel::Error);
        }
    }

    /// An N's turn ended while the gate is discussed: check again, since the N may have run
    /// `gsdv lease setup` or written the Makefile targets. Example: n-ws ran
    /// `gsdv lease setup local` and ended its turn -> the gate passes, M starts.
    pub(super) fn workspace_env_after_n_turn(&mut self, path: &Path, agent: &str) {
        let discussing = self
            .slot_index_by_path(path)
            .is_some_and(|index| self.slots[index].data.nmk.lease_gate == Gate::Discussing);
        if discussing && crate::nmk_model::NmkRole::of(agent) == Some(crate::nmk_model::NmkRole::N)
        {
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
