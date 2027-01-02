//! NMK workspace runtime: the ledger of each open workspace, the agent processes gsdv runs for
//! it (each NS's main dialogue, N and M), and the `gsdv nmk` commands they send.
use crate::agent::{AgentKind, AgentLaunchConfig};
use crate::data::{NetworkSettings, ThemeMode, WorkspaceViewData};
use crate::workspace::controller::{WorkspaceId, WorkspaceSlot};
use crate::workspace::terminal_host::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod action;
mod activate;
mod agent_op;
mod amend;
mod branch;
mod cancel;
mod case_ids;
mod click_due;
mod cmd;
mod doc_route;
mod doc_save;
mod done;
mod drop;
mod evidence;
mod fact;
mod guard;
mod hold;
mod identity;
mod joint;
mod lane;
mod lease;
mod ledger;
mod line;
mod listing;
mod load_check;
mod machines;
mod mail_archive;
mod node_n;
mod nodes;
mod ns;
mod overview;
mod panel_save;
pub use panel_save::PanelTarget;
mod pause;
mod pending;
mod phase;
mod plan_spec;
mod probe;
mod queue;
mod read_limit;
mod remote;
mod repos;
mod result;
mod review;
mod revision;
mod rewrite;
mod said;
mod scaffold;
mod settings;
mod spec;
mod spec_agent;
mod spec_commit;
mod spec_docs;
mod spec_document;
mod spec_event;
mod spec_reply;
mod stamp;
mod start_wait;
mod verify;
mod view;
mod workspace_env;
mod worktree;
pub use cmd::{Look, Texts, What};
pub use lease::{LeaseEvent, LeaseSlot};
pub use machines::MachineEvent;
pub use nodes::{NmkInput, RoleChoice, StopM, WorkspaceNodes};
pub(crate) use queue::{GateAsk, GateSaid, queue_gate};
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
    /// 读自规格检出的仓库：检出这次加载时所在的提交（加载任务单一负责）。例：`{"svc/a": "3f2a…"}`。
    pub spec_heads: Arc<BTreeMap<PathBuf, String>>,
    /// 这次没能从规格分支读到最新内容的仓库与原因（加载任务单一负责）。例：`{"svc/a": "规格检出同步失败：…"}`。
    pub unread: Arc<BTreeMap<PathBuf, String>>,
    /// 树里每个仓库的规格来源（加载任务单一负责）：没有的仓库这次加载还没有它的规格（例如 init 之前）。
    pub sources: Arc<BTreeMap<PathBuf, crate::workflow_load::SpecSource>>,
}

/// Inputs addressed to the shared NMK runtime by either frontend or its background jobs.
#[derive(strum::EnumDiscriminants)]
#[strum_discriminants(name(RuntimeEventKind), derive(strum::VariantNames))]
pub enum RuntimeEvent {
    /// Change the view of the workspace that produced the rail click.
    Mode(PathBuf, crate::nmk_model::WorkspaceMode),
    /// The NMK engine's git check finished for one workspace: (workspace, generation, result).
    ModeChecked(PathBuf, u128, Result<(), crate::nmk_git::GitProblem>),
    /// Local listener is accepting agent requests.
    SocketReady,
    /// The user acted in the NMK view, e.g. (/w, Pending("d155")) for a 待确认 click.
    Action(PathBuf, crate::nmk_view::NmkAction),
    /// User keys, paste or quick reply for an agent's terminal; the only input route to it.
    Input(PathBuf, String, AgentKind, NmkInput),
    /// Look at an agent's input on its way again: (workspace, agent, process generation).
    DialogueDue(PathBuf, String, u128),
    /// The file of an agent's 待确认 items is written: (/w, "n3", Codex, ["d1", "d4"], the line to
    /// send).
    PendingSaid(
        PathBuf,
        String,
        AgentKind,
        Vec<String>,
        Result<String, String>,
    ),
    /// Detach the visible terminal without stopping its process, e.g. F7 on n1.
    Close(PathBuf, String, AgentKind),
    /// A real interactive PTY finished opening for this generation.
    TerminalSpawned(PathBuf, String, u128, Result<WorkspaceTerminalHost, String>),
    /// Coalesced output or exit signal from the agent's alacritty runtime.
    TerminalEvent(PathBuf, String, u128, TerminalRuntimeEvent),
    /// A `gsdv lease` call, or the files it needed read off the drain.
    Lease(Box<lease::LeaseEvent>),
    /// The machines of a workspace for the tab 「机器」: their next look is due or has ended.
    Machines(PathBuf, machines::MachineEvent),
    /// A job of the workspace's lease gate files finished: (workspace, outcome).
    WorkspaceEnv(PathBuf, workspace_env::EnvDone),
    /// A background job of the verification and landing line finished (worktree, `result`
    /// check, run of tests, lane job, repository look).
    Line(Box<line::LineDone>),
    /// A read command's blocking part (the file of `log` or `history`) finished off the drain.
    Read(Box<cmd::ReadDone>),
    /// Apply an agent command in the drain and return the result to its Unix caller: the
    /// command, the calling process with its ancestors (read at the socket), the reply.
    Request(
        crate::nmk_socket::Request,
        Vec<crate::process_ancestry::ProcId>,
        tokio::sync::oneshot::Sender<crate::nmk_socket::Reply>,
    ),
    /// The revision of a document change was read: (workspace, feed row, what came of it), e.g.
    /// (/w, 17, Read{…}).
    Revision(PathBuf, u64, crate::nmk_doc_diff::RevisionState),
    /// A background job of a document command finished (spec write, amend, branch).
    Spec(spec_event::SpecEvent),
    /// The phases the journal of a workspace holds were read for its overview.
    History(PathBuf, crate::nmk_history::History),
    /// The periodic upkeep tick (`GSDV_NMK_TICK_MS`, `guard.rs`): e.g. unshown idle N stop.
    Tick,
    /// Repositories were asked for the user's git identity: (workspace, [(repository, what is
    /// missing)]), e.g. (/w, [("svc/a", None)]).
    Identity(PathBuf, Vec<(PathBuf, Option<String>)>),
    /// Target branches were compared with their remotes, e.g. (/w, [(. · main, true, 3 behind)]).
    Remotes(PathBuf, Vec<remote::RemoteLook>),
    /// The heads of the workspace's spec branches were read, e.g. (/w, [("svc/a", "main",
    /// "1b42…")]).
    SpecHeads(PathBuf, Vec<probe::SpecHead>),
    /// A look at a workspace's `docs/` folders finished: each repository with its stamp.
    DocFolders(PathBuf, Vec<(PathBuf, u64)>),
    /// The transport's answer for an M's nudge: (workspace, M, process generation, result),
    /// e.g. (/w, "m1", g, Err("codex queue exited with 1: …")).
    Nudged(PathBuf, String, u128, Result<(), String>),
}

impl RuntimeEvent {
    /// The kind of the event, without its content, for the stall record.
    /// Example: Input(/w, "m1", …) -> "Input".
    pub fn name(&self) -> &'static &'static str {
        let kind = RuntimeEventKind::from(self) as usize;
        &<RuntimeEventKind as strum::VariantNames>::VARIANTS[kind]
    }
}

/// Requests for the owning frontend, e.g. an unsuccessful mode switch opens a workspace dialog.
pub enum Presentation {
    /// Opening the N:M:K view failed its git check; the frontend words the problem (modal).
    EntryError(PathBuf, crate::nmk_git::GitProblem),
    /// Refresh the workflow of the addressed workspace.
    Refresh(PathBuf),
    /// The user opened another agent in the center: what shows beside it follows.
    AgentOpened {
        /// The workspace, e.g. /w.
        path: PathBuf,
        /// The agent, e.g. "n6".
        agent: String,
        /// Its document, e.g. Some("shop#p1/t2"); None for an M or a main dialogue.
        node: Option<String>,
    },
    /// Show a transient notification at this severity.
    Toast(String, ToastLevel),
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
    pub nmk_defaults: crate::nmk_model::NmkModels,
    /// Include global overrides in the next atomic store write.
    pub(crate) nmk_defaults_dirty: bool,
    /// Open workspaces in rail order, each with its record and runtime state.
    pub slots: Vec<WorkspaceSlot>,
    /// Whether the agent command socket is accepting connections.
    pub nmk_socket_ready: bool,
    /// Commands whose caller was not found while an agent terminal was still opening: it may
    /// be that agent, whose process gsdv learns with `TerminalSpawned`. Written only by
    /// `nodes/caller.rs`.
    nmk_waiting: Vec<nodes::Waiting>,
    /// First unsaved workspace change.
    pub workspace_store_dirty_at: Option<std::time::Instant>,
    /// Why NMK is paused: the last workspace store or ledger write failed, e.g. Some("…:
    /// Permission denied"); None while writes succeed. Written only by the store writer.
    pub workspace_store_paused: tokio::sync::watch::Sender<Option<String>>,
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
    /// Holds the system awake while an agent is busy.
    nmk_awake: tokio::sync::watch::Sender<bool>,
    /// The minute (Unix) the views last painted their ages in, e.g. 29401200. Written only by
    /// `guard::nmk_age_views`.
    nmk_age_minute: u64,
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
            nmk_waiting: Vec::new(),
            workspace_store_dirty_at: None,
            workspace_store_paused: tokio::sync::watch::channel(None).0,
            network_settings: crate::data::load_network_settings(),
            terminal_wake: None,
            nmk_awake: tokio::sync::watch::channel(false).0,
            nmk_age_minute: 0,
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
    /// Live NMK state of the open workspace rooted at `path`; a closed one has none.
    pub fn nmk_view(&self, path: &Path) -> Option<&WorkspaceNodes> {
        self.slots
            .iter()
            .find(|slot| slot.data.path == path)
            .and_then(|slot| slot.nmk.as_ref())
    }
    /// Mutable live NMK state of the open workspace rooted at `path`.
    pub fn nmk_view_mut(&mut self, path: &Path) -> Option<&mut WorkspaceNodes> {
        self.slots
            .iter_mut()
            .find(|slot| slot.data.path == path)
            .and_then(|slot| slot.nmk.as_mut())
    }
    /// Live NMK state of the open workspace at `path`, created on first use; a closed one has
    /// none. Example: first mention in `/repo` -> empty state stored in its slot.
    pub fn nmk_view_entry(&mut self, path: &Path) -> Option<&mut WorkspaceNodes> {
        self.slots
            .iter_mut()
            .find(|slot| slot.data.path == path)
            .map(|slot| slot.nmk.get_or_insert_default())
    }
    /// Schedule a store snapshot, e.g. after a settings or ledger change.
    pub fn mark_workspace_store_dirty(&mut self) {
        self.workspace_store_dirty_at
            .get_or_insert_with(std::time::Instant::now);
    }
    /// Invalidate the owning view after a workspace change.
    fn mark_render_dirty(&self) {
        (self.present)(Presentation::Repaint);
    }
    /// Report a process or workflow result to the owning view.
    fn push_toast(&self, message: impl Into<String>, level: ToastLevel) {
        (self.present)(Presentation::Toast(message.into(), level));
    }
    /// Apply an event from the application's drain, whatever view the workspace shows; then
    /// bring what follows from the ledger in line with it: test runs nobody waits for end, the queue for
    /// the test machines goes on,
    /// changes stop and go on with their documents and get the time they entered their state, what no longer fits the documents is
    /// corrected, M processes start or stop, the phase everything is in goes to the journal, trees
    /// of closed changes go.
    /// Example: `SocketReady` -> the awake guard starts; a first mail to m1 -> m1
    /// starts.
    pub fn handle(&mut self, event: RuntimeEvent) {
        self.handle_event(event);
        self.nmk_retry_waiting();
        for index in 0..self.slots.len() {
            self.nmk_end_stale_runs(index);
            self.nmk_queue_follow(index);
            self.nmk_follow_active(index);
            self.nmk_stamp_states(index);
            self.nmk_follow_docs(index);
            self.nmk_follow_roles(index);
        }
        self.nmk_reconcile_all();
        for index in 0..self.slots.len() {
            self.nmk_note_phases(index);
            self.nmk_drop_closed_trees(index);
        }
    }

    /// Apply one event. Example: `Tick` -> idle unshown N stop.
    fn handle_event(&mut self, event: RuntimeEvent) {
        match event {
            RuntimeEvent::ModeChecked(path, generation, result) => {
                self.finish_nmk_entry(&path, generation, result)
            }
            RuntimeEvent::Mode(path, mode) => self.set_nmk_mode(&path, mode),
            RuntimeEvent::SocketReady => {
                self.nmk_socket_ready = true;
                self.start_nmk_guards();
            }
            RuntimeEvent::Action(path, action) => self.nmk_action(&path, action),
            RuntimeEvent::Input(path, id, kind, input) => self.nmk_input(&path, &id, kind, input),
            RuntimeEvent::DialogueDue(path, id, generation) => {
                self.nmk_dialogue_due(&path, &id, generation)
            }
            RuntimeEvent::PendingSaid(path, agent, kind, ids, line) => {
                self.nmk_pending_said(&path, &agent, kind, ids, line);
            }
            RuntimeEvent::Close(path, id, kind) => self.nmk_close(&path, &id, kind),
            RuntimeEvent::TerminalSpawned(path, id, generation, result) => {
                self.nmk_terminal_spawned(&path, &id, generation, result)
            }
            RuntimeEvent::TerminalEvent(path, id, generation, event) => match event.kind {
                TerminalRuntimeEventKind::StateChanged => {
                    self.nmk_terminal_changed(&path, &id, generation)
                }
                TerminalRuntimeEventKind::Activity(activity) => {
                    self.nmk_set_activity(&path, &id, generation, activity)
                }
                TerminalRuntimeEventKind::Output | TerminalRuntimeEventKind::Repaint => {}
            },
            RuntimeEvent::Lease(event) => self.nmk_lease(*event),
            RuntimeEvent::Machines(path, event) => self.nmk_machines(&path, event),
            RuntimeEvent::WorkspaceEnv(path, done) => self.workspace_env_done(&path, done),
            RuntimeEvent::Line(done) => self.nmk_line_done(*done),
            RuntimeEvent::Spec(event) => self.nmk_spec_event(event),
            RuntimeEvent::Revision(path, id, state) => self.nmk_revision_read(&path, id, state),
            RuntimeEvent::Request(request, peer, reply) => self.nmk_request(request, peer, reply),
            RuntimeEvent::Read(done) => self.nmk_read_done(*done),
            RuntimeEvent::History(path, history) => self.nmk_history_read(&path, history),
            RuntimeEvent::Tick => self.nmk_tick(),
            RuntimeEvent::Identity(path, found) => self.nmk_identity_checked(&path, found),
            RuntimeEvent::Remotes(path, looks) => self.nmk_remotes_looked(&path, looks),
            RuntimeEvent::SpecHeads(path, heads) => self.nmk_specs_looked(&path, heads),
            RuntimeEvent::DocFolders(path, stamps) => self.nmk_docs_looked(&path, stamps),
            RuntimeEvent::Nudged(path, id, generation, result) => {
                self.nmk_nudged(&path, &id, generation, result)
            }
        }
    }
}
