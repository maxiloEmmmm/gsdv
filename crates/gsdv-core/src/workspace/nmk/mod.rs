//! NMK workspace processes, scheduler and background event dispatch.
use crate::agent::{AgentKind, AgentLaunchConfig};
use crate::data::{self, NetworkSettings, ThemeMode, WorkspaceViewData};
use crate::workspace::controller::{WorkspaceId, WorkspaceSlot};
use crate::workspace::terminal_host::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod amend;
mod answer;
mod audit;
mod auto_accept;
mod block;
mod branch;
mod cancel;
pub mod coord;
mod dispatch;
pub mod doc_change;
mod drop;
mod fact;
mod fresh;
mod git_check;
mod guard;
mod lane;
mod lease;
mod load_check;
mod mailbox;
mod nodes;
mod owner;
mod plan_spec;
mod prepare;
mod probe;
mod progress_stamp;
mod queue;
mod remote;
mod repos;
mod result;
mod route;
mod said;
mod scaffold;
mod schedule;
mod spec;
mod spec_agent;
mod stall;
mod trunk_move;
mod turn_check;
mod turn_end;
mod upgrade;
mod upper;
mod user_note;
mod verify;
mod worker_order;
mod workspace_env;
mod worktree;
mod worktree_check;
mod worktree_yield;
pub use lease::{LeaseEvent, LeaseSlot};
pub use nodes::{NmkInput, UNDELIVERED, WorkspaceNodes, worktree_wait_status};
pub(crate) use owner::owner_in;
pub use spec_agent::{TOKEN_ENV as SPEC_TOKEN_ENV, spec_token};
pub use workspace_env::{EnvDone, EnvState};

/// What one workflow load learned about the workspace's repositories, installed with the
/// requirement projection (single owner: the latest load). Example: two repos, one graph.
#[derive(Debug, Clone, Default)]
pub struct SpecFacts {
    /// Repositories found in the workspace (2.1).
    pub repos: Arc<crate::workspace_repos::Repos>,
    /// Reference graph over every repository's specs (2.3).
    pub graph: Arc<crate::spec_graph::Graph>,
    /// Branch `origin/HEAD` names per repository (relative path), where it is set.
    pub origin_heads: Arc<BTreeMap<PathBuf, String>>,
    /// A workflow load installed these facts (false before the first one).
    pub loaded: bool,
    /// 各仓库解析好的规格分支（加载任务单一负责：root.md 声明 > legacy > origin/HEAD）。
    pub spec_branches: Arc<BTreeMap<PathBuf, String>>,
    /// 读自规格检出的仓库：检出这次加载时所在的提交（加载任务单一负责）；派工时记成该 plan 的规格
    /// 快照（O-54）。例：`{"svc/a": "3f2a…"}`。
    pub spec_heads: Arc<BTreeMap<PathBuf, String>>,
    /// 这次没能从规格分支读到最新内容的仓库与原因（加载任务单一负责）：等提交的 spec 回复据此
    /// 说明原因、不再空等（`load_check`）。例：`{"svc/a": "规格检出同步失败：…"}`。
    pub unread: Arc<BTreeMap<PathBuf, String>>,
    /// 树里每个仓库的规格来源（加载任务单一负责）：没有的仓库这次加载还没有它的规格（例如 init 之前）。
    pub sources: Arc<BTreeMap<PathBuf, crate::workflow_load::SpecSource>>,
}

/// Inputs addressed to the shared NMK runtime by either frontend or its background jobs.
pub enum RuntimeEvent {
    /// Change the view of the workspace that produced the rail click.
    Mode(PathBuf, crate::nmk_model::WorkspaceMode),
    /// The NMK engine's git check finished for one workspace. Example: Git 2.39 -> show a message.
    ModeChecked(PathBuf, u128, Result<(), crate::nmk_git::GitProblem>),
    /// Apply the agent context menu to its originating workspace and node, e.g. restart k1.
    AgentAction(PathBuf, String, crate::nmk_model::NmkAgentAction),
    /// Save the workspace's NMK defaults and restart its live sessions if needed.
    WorkspaceModels(
        PathBuf,
        crate::nmk_model::NmkWorkspaceModels,
        crate::nmk_model::NmkDefaults,
    ),
    /// Directory lookup result tagged with the field and its edit generation.
    AgentDirectoryValidated(PathBuf, String, u64, Result<PathBuf, String>),
    /// Local listener is accepting agent requests, e.g. a restored workspace can start its managers.
    SocketReady,
    /// Apply a relationship graph click to its workspace.
    Canvas(PathBuf, crate::nmk_canvas::NmkCanvasAction),
    /// User keys, paste or quick reply for a node's terminal; the only input route to N/M/K.
    Input(PathBuf, String, AgentKind, NmkInput),
    /// Detach the visible terminal without stopping its provider, e.g. F7 on k1.
    Close(PathBuf, String, AgentKind),
    /// A real interactive PTY finished opening for this generation.
    TerminalSpawned(PathBuf, String, u128, Result<WorkspaceTerminalHost, String>),
    /// A legacy Codex session's provider read from its rollout before launch:
    /// (workspace, node, generation, session provider, configured provider).
    SessionProvider(
        PathBuf,
        String,
        u128,
        Option<String>,
        String,
        tokio::sync::oneshot::Sender<(String, Option<String>)>,
    ),
    /// Coalesced output or exit signal from the node's alacritty runtime.
    TerminalEvent(PathBuf, String, u128, TerminalRuntimeEvent),
    /// One routed peer message failed for this live provider.
    TerminalError(PathBuf, String, u128, String),
    /// The one-shot connect check of a launched generation is due: (workspace, node, generation).
    ConnectCheck(PathBuf, String, u128),
    /// A spec command committed, e.g. a new node `orbit-deploy#a1b2/c3d4` or an N's edit; its
    /// reply waits until a workflow load has the commit (O-56).
    SpecCommitted(Box<spec::SpecCommitted>),
    /// An agent command answered off the drain goes on the record (journal, last command).
    Answered(Box<answer::Answered>),
    /// A loaded spec head was compared with a spec commit a held spec reply waits for (git
    /// ancestry): the reply goes out only once the load has the commit.
    LoadChecked(Box<load_check::LoadChecked>),
    /// A target branch an N sets was looked up in its repository: set it and answer.
    BranchChecked(Box<branch::BranchChecked>),
    /// gsdv's commit removing the `目标分支：` lines left in a repository's documents finished.
    BranchStripped(Box<branch::BranchStripped>),
    /// A coalescing delay ended: hand this agent's mailbox over if it is idle.
    Flush(PathBuf, String),
    /// Something that decides prepare starts changed in this workspace (a node stopped, a
    /// turn ended, an item arrived): recompute which Ns gsdv starts to prepare.
    PrepareNs(PathBuf),
    /// How an agent's turn ended and when its end record was written, read from its Codex
    /// rollout (generation-tagged), e.g. a 429 -> its last batch is re-delivered after a
    /// backoff (O-21).
    TurnEnded(
        PathBuf,
        String,
        u128,
        Option<(crate::codex_turns::TurnEnd, chrono::DateTime<chrono::Utc>)>,
    ),
    /// The provider's record of a turn the user may have opened by a queued or steered message
    /// (O-22 / O-24): the prompts typed after that Enter, then the request runs again.
    TurnChecked(
        Box<crate::nmk_socket::Request>,
        tokio::sync::oneshot::Sender<crate::nmk_socket::Reply>,
        Vec<String>,
    ),
    /// Provider confirmed or refused a digest for this agent generation.
    Delivered(
        PathBuf,
        String,
        u128,
        Vec<crate::nmk_mailbox::MailEntry>,
        Result<(), String>,
    ),
    /// Background probe: free disk per workspace.
    Tick(crate::nmk_guard::TickReport),
    /// A worker's private worktree is ready (or the workspace is not a git repo).
    WorktreeReady(PathBuf, String, worktree::WorktreeReady),
    /// The check of a K's ledger worktree entry finished (passed, or why it is not trusted).
    TreeChecked(Box<worktree_check::TreeChecked>),
    /// One lane job (landing, check-off or trial rebuild) of a lane finished.
    Merged(
        PathBuf,
        crate::nmk_model::LaneKey,
        lane::LaneJob,
        lane::LaneDone,
    ),
    /// A gate or landing `--cmd` run recorded in the ledger finished.
    VerifyDone(Box<verify::VerifyDone>),
    /// The read-only fetch of a lane's remote finished (O-64): (workspace, lane, outcome).
    RemoteFetched(
        PathBuf,
        crate::nmk_model::LaneKey,
        crate::nmk_remote::Fetched,
    ),
    /// The git check of a workspace finished: Ok, or the reason NMK pauses with.
    GitChecked(PathBuf, Result<(), String>),
    /// The on-demand look at lane heads and repositories' uncommitted paths.
    ReposProbed(PathBuf, probe::RepoProbe),
    /// The git check of a K's branch for `result` finished; the caller is answered now.
    ResultChecked(Box<result::ResultCheck>),
    /// Finished reading the step requirements for a development submission.
    SubmitChecked(Box<spec::SubmitChecked>),
    /// Finished reading the cases an amend names from its plan's spec.
    AmendChecked(Box<amend::AmendChecked>),
    /// A plain agent's first provider user message after the user's Enter (Codex rollout).
    SpecPrompt(
        PathBuf,
        String,
        Option<chrono::DateTime<chrono::Utc>>,
        String,
    ),
    /// Shared checkout audit of one N turn completed.
    Audited(PathBuf, String, crate::nmk_audit::Findings),
    /// Startup work of a workspace progressed (None: it is over).
    Startup(PathBuf, Option<crate::nmk_startup::StartupTask>),
    /// A `gsdv lease` call, or the files it needed read off the drain.
    Lease(Box<lease::LeaseEvent>),
    /// A job of the workspace's lease gate files finished: (workspace, outcome).
    WorkspaceEnv(PathBuf, workspace_env::EnvDone),
    /// Apply a workspace agent command in the drain and return the result to its Unix caller.
    Request(
        crate::nmk_socket::Request,
        tokio::sync::oneshot::Sender<crate::nmk_socket::Reply>,
    ),
}

/// Requests for the owning frontend, e.g. an unsuccessful mode switch opens a workspace dialog.
pub enum Presentation {
    /// Opening the N:M:K view failed its git check; the frontend words the problem (modal).
    EntryError(PathBuf, crate::nmk_git::GitProblem),
    /// NMK could not start for a plain agent's submit or a restored ledger; the frontend words
    /// the problem as a notice and the Agents view goes on.
    EngineUnavailable(PathBuf, crate::nmk_git::GitProblem),
    /// Open the model settings for the active workspace.
    Models(PathBuf),
    /// Refresh the workflow of the addressed workspace.
    Refresh(PathBuf),
    /// Rescan the workspace's repositories, then reload its workflow (an unknown repository
    /// name was referenced; design 2.1).
    Rescan(PathBuf),
    /// Check the addressed workspace's visible files, e.g. after a landing or an agent's turn.
    CheckFiles(PathBuf),
    /// The runtime resumed; a visible N:M:K view may restore its previously open N.
    Resume(PathBuf, Option<String>),
    /// Show a transient notification at this severity.
    Toast(String, ToastLevel),
    /// Show the outcome of a Step menu command in the frontend's language.
    Steps(crate::nmk_canvas::StepsOutcome),
    /// Invalidate the current frame.
    Repaint,
}

/// Severity of a [`Presentation::Toast`]; each frontend picks the color.
pub use crate::workspace::model::ToastLevel;

/// Publishes events directly to the owning application's single event queue.
pub type EventSink = Arc<dyn Fn(RuntimeEvent) -> bool + Send + Sync>;

/// Process and ledger state for all open workspaces.
pub struct WorkspaceRuntime {
    /// Store-wide NMK settings used when a new generation starts.
    pub nmk_defaults: crate::nmk_model::NmkDefaults,
    /// Include global overrides in the next atomic store write.
    pub(crate) nmk_defaults_dirty: bool,
    /// Open workspaces in rail order, each with its record and runtime state.
    pub slots: Vec<WorkspaceSlot>,
    /// Whether the agent command socket is accepting connections.
    pub nmk_socket_ready: bool,
    /// First unsaved workspace change.
    pub workspace_store_dirty_at: Option<Instant>,
    /// Bumped by every ledger change (each one schedules a store snapshot); views that derive
    /// from the ledger, e.g. the NMK overview panel, compare it to notice a change.
    pub ledger_rev: u64,
    /// `ledger_rev` at the last progress stamp ([`Self::stamp_progress`]); u64::MAX before the
    /// first, so the loaded ledgers are stamped on the first event.
    progress_rev: u64,
    /// Pauses delivery after a failed store write.
    pub workspace_store_paused: tokio::sync::watch::Sender<bool>,
    /// Current network preferences for agent launches.
    pub network_settings: NetworkSettings,
    /// Current UI theme passed to child terminals.
    pub theme_mode: ThemeMode,
    /// Current agent launch settings, including provider defaults.
    pub agent_launch: AgentLaunchConfig,
    /// Runtime for asynchronous launches and background work.
    pub background_runtime: Arc<tokio::runtime::Runtime>,
    /// Frontend wake installed when a terminal surface attaches.
    pub terminal_wake: Option<TerminalWake>,
    /// Background job completions go to the application's event queue.
    app_event_tx: EventSink,
    /// Frontend owns native dialogs, rendering and navigation.
    present: Arc<dyn Fn(Presentation) + Send + Sync>,
    /// Updates the set of workspaces checked for available disk space.
    nmk_tick_watch: tokio::sync::watch::Sender<crate::nmk_guard::TickWatch>,
    /// Holds the system awake while an agent is busy.
    nmk_awake: tokio::sync::watch::Sender<bool>,
    /// Plain agents' prompt lines and `ok` turns for `gsdv spec` writes (2.11).
    spec_agents: spec_agent::SpecAgents,
    /// `ledger_rev` at the last scheduling pass: a pass runs when the ledger moved or on a tick.
    schedule_rev: u64,
}
impl WorkspaceRuntime {
    /// Bind workspaces and agent jobs to the frontend's existing event queue at startup.
    pub fn new(
        workspaces: Vec<WorkspaceViewData>,
        agent_launch: AgentLaunchConfig,
        theme_mode: ThemeMode,
        background_runtime: Arc<tokio::runtime::Runtime>,
        app_event_tx: EventSink,
        present: Arc<dyn Fn(Presentation) + Send + Sync>,
    ) -> Self {
        let nmk_defaults = crate::data::load_nmk_defaults();
        Self {
            slots: workspaces.into_iter().map(WorkspaceSlot::new).collect(),
            agent_launch,
            theme_mode,
            background_runtime,
            app_event_tx,
            present,
            nmk_defaults,
            nmk_defaults_dirty: false,
            nmk_socket_ready: false,
            workspace_store_dirty_at: None,
            ledger_rev: 0,
            progress_rev: u64::MAX,
            workspace_store_paused: tokio::sync::watch::channel(false).0,
            network_settings: crate::data::load_network_settings(),
            terminal_wake: None,
            nmk_tick_watch: tokio::sync::watch::channel(Default::default()).0,
            nmk_awake: tokio::sync::watch::channel(false).0,
            spec_agents: Default::default(),
            schedule_rev: u64::MAX,
        }
    }
    /// Rail position of an open workspace. Example: id of the second entry -> `Some(1)`.
    pub fn slot_index(&self, ws: WorkspaceId) -> Option<usize> {
        self.slots.iter().position(|slot| slot.id == ws)
    }
    /// Rail position of the workspace rooted at `path`. Example: `/repo/b` -> `Some(1)`.
    pub fn slot_index_by_path(&self, path: &Path) -> Option<usize> {
        self.slots.iter().position(|slot| slot.data.path == path)
    }
    /// Live NMK nodes of the open workspace rooted at `path`; a closed one has none.
    pub fn nmk_view(&self, path: &Path) -> Option<&WorkspaceNodes> {
        self.slots
            .iter()
            .find(|slot| slot.data.path == path)
            .and_then(|slot| slot.nmk.as_ref())
    }
    /// Mutable live NMK nodes of the open workspace rooted at `path`.
    pub fn nmk_view_mut(&mut self, path: &Path) -> Option<&mut WorkspaceNodes> {
        self.slots
            .iter_mut()
            .find(|slot| slot.data.path == path)
            .and_then(|slot| slot.nmk.as_mut())
    }
    /// Live NMK nodes of the open workspace at `path`, created on first use; a closed one has none.
    ///
    /// Example: first mention in `/repo` -> empty nodes stored in its slot.
    pub fn nmk_view_entry(&mut self, path: &Path) -> Option<&mut WorkspaceNodes> {
        self.slots
            .iter_mut()
            .find(|slot| slot.data.path == path)
            .map(|slot| slot.nmk.get_or_insert_default())
    }
    /// Schedule a store snapshot after a ledger change.
    pub fn mark_workspace_store_dirty(&mut self) {
        self.ledger_rev = self.ledger_rev.wrapping_add(1);
        self.workspace_store_dirty_at
            .get_or_insert_with(Instant::now);
    }
    /// Invalidate the owning view after a workspace change.
    fn mark_render_dirty(&self) {
        (self.present)(Presentation::Repaint);
    }
    /// Report a process or workflow result to the owning view.
    fn push_toast(&self, message: impl Into<String>, level: ToastLevel) {
        (self.present)(Presentation::Toast(message.into(), level));
    }
    /// Apply an event from the application's drain, whatever view the workspace shows.
    /// Example: `SocketReady` -> every engaged workspace resumes.
    pub fn handle(&mut self, event: RuntimeEvent) {
        let tick = matches!(event, RuntimeEvent::Tick(_));
        match event {
            RuntimeEvent::ModeChecked(path, generation, result) => {
                self.finish_nmk_entry(&path, generation, result)
            }
            RuntimeEvent::Mode(path, mode) => self.set_nmk_mode(&path, mode),
            RuntimeEvent::AgentAction(path, id, action) => {
                self.apply_nmk_agent_action(&path, &id, action);
            }
            RuntimeEvent::WorkspaceModels(path, models, defaults) => {
                self.apply_nmk_defaults(defaults);
                self.apply_nmk_workspace_models(&path, models);
            }
            RuntimeEvent::AgentDirectoryValidated(path, id, generation, result) => {
                self.nmk_directory_validated(&path, &id, generation, result);
            }
            RuntimeEvent::SocketReady => {
                self.nmk_socket_ready = true;
                self.start_nmk_guards();
                // The runtime does not depend on the view: every engaged workspace resumes.
                for index in 0..self.slots.len() {
                    self.resume_nmk_workspace(index);
                }
            }
            RuntimeEvent::Canvas(path, action) => self.nmk_canvas_action(&path, action),
            RuntimeEvent::Input(path, id, kind, input) => self.nmk_input(&path, &id, kind, input),
            RuntimeEvent::Close(path, id, kind) => self.nmk_close(&path, &id, kind),
            RuntimeEvent::TerminalSpawned(path, id, generation, result) => {
                self.nmk_terminal_spawned(&path, &id, generation, result)
            }
            RuntimeEvent::ConnectCheck(path, id, generation) => {
                self.nmk_connect_check(&path, &id, generation)
            }
            RuntimeEvent::SpecCommitted(committed) => self.nmk_spec_committed(*committed),
            RuntimeEvent::Answered(answered) => self.nmk_answered_later(*answered),
            RuntimeEvent::LoadChecked(checked) => self.nmk_spec_reply_checked(*checked),
            RuntimeEvent::BranchChecked(checked) => self.nmk_branch_checked(*checked),
            RuntimeEvent::BranchStripped(stripped) => self.nmk_branch_stripped(*stripped),
            RuntimeEvent::SessionProvider(path, id, generation, found, configured, reply) => {
                if let Some(selection) =
                    self.nmk_session_provider(&path, &id, generation, found, configured)
                {
                    let _ = reply.send(selection);
                }
            }
            RuntimeEvent::TerminalEvent(path, id, generation, event) => {
                if event.kind == TerminalRuntimeEventKind::StateChanged {
                    self.nmk_terminal_changed(&path, &id, generation);
                }
            }
            RuntimeEvent::TerminalError(path, id, generation, error) => {
                self.nmk_terminal_error(&path, &id, generation, error)
            }
            RuntimeEvent::Flush(path, agent) => self.nmk_flush(&path, &agent),
            RuntimeEvent::PrepareNs(path) => {
                if let Some(index) = self.slot_index_by_path(&path) {
                    self.nmk_prepare_pump(index);
                }
            }
            RuntimeEvent::TurnEnded(path, agent, generation, end) => {
                self.nmk_turn_ended(&path, &agent, generation, end);
                // The N may have run `gsdv lease setup` or written the Makefile targets.
                self.workspace_env_after_n_turn(&path, &agent);
            }
            RuntimeEvent::TurnChecked(request, reply, prompts) => {
                self.nmk_turn_checked(*request, reply, prompts)
            }
            RuntimeEvent::Delivered(path, agent, generation, entries, result) => {
                self.nmk_delivered(&path, &agent, generation, entries, result)
            }
            RuntimeEvent::Tick(report) => self.nmk_tick(report),
            RuntimeEvent::WorktreeReady(path, worker, result) => {
                self.nmk_worktree_ready(&path, &worker, result)
            }
            RuntimeEvent::TreeChecked(checked) => self.nmk_tree_checked(*checked),
            RuntimeEvent::Merged(path, key, job, result) => {
                self.nmk_merged(&path, key, job, result)
            }
            RuntimeEvent::VerifyDone(done) => self.nmk_verify_done(*done),
            RuntimeEvent::RemoteFetched(path, key, fetched) => {
                self.nmk_remote_fetched(&path, key, fetched)
            }
            RuntimeEvent::GitChecked(path, checked) => self.nmk_git_checked(&path, checked),
            RuntimeEvent::ReposProbed(path, probe) => self.nmk_repos_probed(&path, probe),
            RuntimeEvent::ResultChecked(check) => self.nmk_result_checked(*check),
            RuntimeEvent::SubmitChecked(check) => self.nmk_submit_checked(*check),
            RuntimeEvent::AmendChecked(check) => self.nmk_amend_checked(*check),
            RuntimeEvent::Audited(path, actor, findings) => {
                self.nmk_audited(&path, &actor, findings)
            }
            RuntimeEvent::SpecPrompt(path, agent, time, prompt) => {
                self.spec_agent_prompt(&path, &agent, time, &prompt)
            }
            RuntimeEvent::Startup(path, task) => self.nmk_startup_progress(&path, task),
            RuntimeEvent::Lease(event) => self.nmk_lease(*event),
            RuntimeEvent::WorkspaceEnv(path, done) => self.workspace_env_done(&path, done),
            RuntimeEvent::Request(request, reply) => {
                self.reply_to_nmk_request(request, reply);
            }
        }
        // A ledger change may free a K or change who waits on whom (a tick catches what time
        // and turn ends free): waiting dispatches go to Ks.
        if tick || self.schedule_rev != self.ledger_rev {
            self.schedule_rev = self.ledger_rev;
            for index in 0..self.slots.len() {
                self.nmk_schedule(index);
            }
        }
        // Any event may start or end a turn, queue a K or change its work: regroup the K lists.
        self.nmk_rank_workers();
    }
}
