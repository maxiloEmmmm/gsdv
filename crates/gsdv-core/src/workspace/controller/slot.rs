//! One open workspace and every piece of runtime state that belongs to it.
use super::*;
use crate::workspace::nmk::WorkspaceNodes;
use std::sync::atomic::AtomicU64;

/// Process-unique handle of an open workspace; survives closes on its left and directory changes.
///
/// Example: closing rail entry 0 keeps `WorkspaceId(7)` pointing at the same workspace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkspaceId(pub u64);

/// Placeholder route target before any workspace is open; never allocated to a slot.
pub const NO_WORKSPACE: WorkspaceId = WorkspaceId(0);

/// Last allocated id; ids start at 1 so [`NO_WORKSPACE`] never matches a slot.
static NEXT_WORKSPACE_ID: AtomicU64 = AtomicU64::new(0);

impl WorkspaceId {
    /// Allocate a fresh id when a workspace opens. Example: first call -> `WorkspaceId(1)`.
    pub fn next() -> Self {
        Self(NEXT_WORKSPACE_ID.fetch_add(1, Ordering::Relaxed) + 1)
    }
}

/// Background refresh progress of one workspace, e.g. a file event during a scan -> `RunningAgain`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RefreshState {
    /// No refresh is running.
    #[default]
    Idle,
    /// One refresh is running.
    Running,
    /// A refresh is running and another was requested meanwhile.
    RunningAgain,
}

/// File check progress of one workspace, e.g. focus returns during a check -> `pending = Stat`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileCheckState {
    /// A background stat pass is running.
    pub running: bool,
    /// Strongest check requested while one was running; runs next.
    pub pending: Option<FileCheckMode>,
    /// Stamps from the last finished check; `None` before the first one.
    pub stamps: Option<FileStamps>,
    /// The workflow changed while its scan was running; reload once it lands.
    pub workflow_reload: bool,
}

/// Everything owned by one open workspace, in rail order inside the runtime.
pub struct WorkspaceSlot {
    /// Stable handle used by events, routes and background results.
    pub id: WorkspaceId,
    /// Persisted workspace record.
    pub data: WorkspaceViewData,
    /// Live NMK nodes, created by the first NMK or workflow activity of this workspace.
    ///
    /// `None` keeps untouched workspaces out of the NMK tick (no git check for a plain folder).
    pub nmk: Option<WorkspaceNodes>,
    /// Agent, shell and Helix terminal hosts.
    pub terminals: WorkspaceTerminalHosts,
    /// Terminal surfaces being created off the UI path.
    pub terminal_spawns: BTreeSet<TerminalSpawnKey>,
    /// Helix targets recently opened from Agent file lines.
    pub helix_recent: Vec<RecentHelixTarget>,
    /// Agent slot shown in the Agent view.
    pub agent_slot: AgentSlotId,
    /// Busy-without-output guard for each Agent slot.
    pub busy_watchdogs: BTreeMap<AgentSlotId, AgentBusyWatchdogState>,
    /// Deadline of the Agent restart scheduled by a theme change.
    pub theme_restart_at: Option<Instant>,
    /// Open Markdown document (text, paths, outline); frontends key their own buffers by `id`.
    pub document: DocumentState,
    /// Current tab of the left panel.
    pub outline_tab: OutlinePanelTab,
    /// Workflow tree and fragment editor state.
    pub workflow: WorkflowUiState,
    /// Latest memo save error shown in the bottom bar.
    pub memo_error: Option<String>,
    /// The memo text changed during the last UI pass.
    pub memo_save_pending: bool,
    /// Background outline refresh progress.
    pub outline_refresh: RefreshState,
    /// On-demand file check of the visible outline, workflow and document.
    pub file_check: FileCheckState,
    /// Test-machine leases of this workspace (`gsdv lease`).
    pub leases: crate::workspace::nmk::LeaseSlot,
}

impl WorkspaceSlot {
    /// Open a slot for a loaded record. Example: restored `/repo` -> slot with a main Agent watchdog.
    pub fn new(data: WorkspaceViewData) -> Self {
        Self {
            id: WorkspaceId::next(),
            document: DocumentState {
                markdown_outline_collapsed: data.markdown_outline_collapsed,
                ..DocumentState::default()
            },
            data,
            nmk: None,
            terminals: WorkspaceTerminalHosts::default(),
            terminal_spawns: BTreeSet::new(),
            helix_recent: Vec::new(),
            agent_slot: AgentSlotId::Main,
            busy_watchdogs: BTreeMap::from([(
                AgentSlotId::Main,
                AgentBusyWatchdogState::default(),
            )]),
            theme_restart_at: None,
            outline_tab: OutlinePanelTab::Outline,
            workflow: WorkflowUiState::default(),
            memo_error: None,
            memo_save_pending: false,
            outline_refresh: RefreshState::Idle,
            file_check: FileCheckState::default(),
            leases: Default::default(),
        }
    }

    /// Drop state tied to the old root after the directory changed; id, record and Agent choice stay.
    ///
    /// Example: Agent running in `/repo/a`, switch to `/repo/b` -> no terminal host, idle refresh.
    pub fn reset_for_directory_change(&mut self) {
        self.data.activity = WorkspaceActivity::Unknown;
        for subagent in &mut self.data.subagents {
            subagent.activity = WorkspaceActivity::Unknown;
        }
        self.nmk = None;
        self.terminals = WorkspaceTerminalHosts::default();
        self.terminal_spawns.clear();
        self.helix_recent.clear();
        self.busy_watchdogs =
            BTreeMap::from([(AgentSlotId::Main, AgentBusyWatchdogState::default())]);
        self.busy_watchdogs
            .extend(self.data.subagents.iter().map(|subagent| {
                (
                    AgentSlotId::Subagent(subagent.id.clone()),
                    AgentBusyWatchdogState::default(),
                )
            }));
        self.theme_restart_at = None;
        self.document = DocumentState::default();
        self.outline_tab = OutlinePanelTab::Outline;
        self.workflow = WorkflowUiState::default();
        self.memo_error = None;
        self.memo_save_pending = false;
        self.outline_refresh = RefreshState::Idle;
        self.file_check = FileCheckState::default();
        self.leases = Default::default();
    }
}
