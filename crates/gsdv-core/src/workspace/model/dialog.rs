use super::agent::AgentFocusMove;
use crate::agent::AgentKind;
use crate::data::*;
use crate::nmk_view::{NmkAction, NmkModelSettings};
use crate::workflow::*;
use crate::workspace::{agent_slots::AgentSlotId, outline::OutlineAction, terminal_host::*};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentHelixTarget {
    /// Helix 启动时使用的绝对工作目录。
    pub workdir: PathBuf,
    /// 可选文件目标，允许只记录工作目录。
    pub file: Option<PathBuf>,
    /// 可选一基索引行号。
    pub line: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// workflow target 打开后允许影响的 UI 范围。
pub enum WorkflowTargetOpenMode {
    /// 普通 workflow 工作台，可切换 center mode 和打开文档。
    Workspace,
    /// 全屏 quick modal，仅更新 modal 内部 workflow 状态。
    QuickModal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelixOpenRequest {
    /// Open Helix for the active workspace root.
    WorkspaceRoot,
    /// Open Helix for a terminal-detected file target.
    TerminalFile(HelixLaunchSpec),
}

/// 终端输出点击来自哪个前端，用于选择完成后的导航方式。
///
/// 适用场景：同一后台路径分类服务 GUI 与 TUI。示例：TUI 文件 -> Helix 主视图。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalOutputClickOrigin {
    /// egui terminal surface。
    Gui,
    /// 原生字符 TUI。
    Tui,
}

#[derive(Clone, PartialEq)]
pub enum AppDialog {
    RecentMarkdownOutline {
        nodes: Vec<OutlineNode>,
    },
    RecentAgentHelixTargets,
    UnsavedSwitch {
        target: PathBuf,
    },
    WorkflowUnsavedSwitch {
        target: WorkflowSelectionTarget,
        open_mode: WorkflowTargetOpenMode,
    },
    WorkflowQuickModal,
    WorkflowAddTask {
        spec_path: PathBuf,
        project_key: String,
        key: String,
    },
    WorkflowAddProject {
        spec_path: PathBuf,
        key: String,
    },
    WorkflowAddStep {
        task_path: PathBuf,
        key: String,
        desc: String,
    },
    WorkflowRenameProject {
        project_path: PathBuf,
        key: String,
    },
    WorkflowRenameTask {
        task_path: PathBuf,
        key: String,
    },
    WorkflowRenameStep {
        task_path: PathBuf,
        step_path: Vec<usize>,
        key: String,
    },
    WorkflowMergeSteps {
        task_path: PathBuf,
        step_paths: Vec<Vec<usize>>,
        title: String,
    },
    WorkflowDeleteConfirm {
        target: WorkflowDeleteTarget,
    },
    CreateMarkdown {
        dir: PathBuf,
        name: String,
    },
    CreateFolder {
        dir: PathBuf,
        name: String,
    },
    RenamePath {
        path: PathBuf,
        name: String,
    },
    DeletePath {
        path: PathBuf,
        is_dir: bool,
    },
    CloseWorkspace {
        index: usize,
    },
    CloseAgentColumn {
        index: usize,
        column_id: String,
    },
    CloseAgentSubagent {
        index: usize,
        id: String,
    },
    RenameSubagent {
        index: usize,
        id: String,
        name: String,
    },
    CloseAgentRow {
        index: usize,
        row_index: usize,
    },
    AddSubagent {
        index: usize,
        column_id: String,
        name: String,
        agent_kind: AgentKind,
        agent_model: String,
        agent_model_provider: String,
        model_providers: Vec<String>,
        agent_effort: String,
        agent_fast_mode: Option<bool>,
        agent_work_dir: String,
        helix_work_dir: String,
        session_id: String,
    },
    RestartAgent {
        index: usize,
        slot: AgentSlotId,
    },
    SwitchAgent {
        index: usize,
        slot: AgentSlotId,
        next_kind: AgentKind,
    },
    SetAgentModel {
        index: usize,
        slot: AgentSlotId,
        model: String,
    },
    SetAgentModelProvider {
        index: usize,
        slot: AgentSlotId,
        model_provider: String,
        model_providers: Vec<String>,
    },
    SetAgentWorkDir {
        index: usize,
        slot: AgentSlotId,
        work_dir: String,
    },
    SetAgentHelixWorkDir {
        index: usize,
        slot: AgentSlotId,
        work_dir: String,
    },
    ConfirmThemeSwitch {
        next_mode: ThemeMode,
    },
    AgentExitedAbnormally {
        exit: AgentProcessExit,
    },
    Help,
    Settings,
    About,
    Message {
        title: String,
        message: String,
    },
    /// 「新建 NS」 of the NMK view: the new NS's ID and name being typed, e.g. {/w, "search",
    /// "Search"}.
    NewNs {
        /// The NMK workspace the NS goes into, e.g. "/w".
        workspace: PathBuf,
        /// Its ID (letters, digits, -), e.g. "search".
        id: String,
        /// Its name; empty takes the ID, e.g. "Search".
        label: String,
    },
    /// 「改名」 of the NMK view: the new name being typed, e.g. {/w, Agent("m1"), "billing"}.
    NmkRename {
        /// The NMK workspace, e.g. "/w".
        workspace: PathBuf,
        /// What gets the name.
        of: crate::nmk_view::Named,
        /// The name, the present one at first.
        name: String,
    },
    /// The NMK role settings being edited.
    NmkSettings {
        /// The NMK workspace, e.g. "/w".
        workspace: PathBuf,
        /// The draft: every NS of the workspace and the global set.
        settings: Box<NmkModelSettings>,
        /// The set shown: an NS ID, or None for the global one.
        ns: Option<String>,
    },
    /// A question before an NMK action, e.g. "Stop m1? Its K stop with it, …".
    NmkConfirm {
        /// The NMK workspace, e.g. "/w".
        workspace: PathBuf,
        /// The question.
        message: String,
        /// What the confirmation runs, e.g. Agent {m1, Stop, confirmed}.
        action: NmkAction,
    },
    /// Quitting the app with unsaved documents.
    UnsavedQuit,
    /// Leaving the edited document of the NMK view with unsaved changes.
    NmkUnsaved {
        /// The NMK workspace, e.g. "/w".
        workspace: PathBuf,
        /// What leaves it, e.g. OpenDoc("shop#p2").
        action: NmkAction,
    },
}

/// workflow 删除确认弹窗中的删除目标。
#[derive(Clone, PartialEq)]
pub enum WorkflowDeleteTarget {
    /// 删除整个 project 目录。
    Project {
        /// 项目目录相对 workspace 的路径。
        project_path: PathBuf,
        /// 项目目录名。
        project_key: String,
    },
    /// 删除一个 task 文件。
    Task {
        /// task 文档相对 workspace 的路径。
        task_path: PathBuf,
        /// 弹窗里展示的 task 名称。
        label: String,
    },
    /// 删除一个 step 子树。
    Step {
        /// step 所在 task 文档相对 workspace 的路径。
        task_path: PathBuf,
        /// step 在 task 内的路径。
        step_path: Vec<usize>,
        /// 弹窗里展示的 step key。
        title: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlineFavoriteScope {
    Global,
    Workspace,
}

/// 工作区控件提交给 drain 的操作，例如点击 Md 页签进入编辑器。
pub enum WorkspaceAction {
    Switch,
    ToggleFocus,
    /// Unfold every row and column of the Agent grid.
    ExpandAgents,
    Close,
    ChangeDirectory,
    SetMode(CenterMode),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiCommand {
    CloseTopLayer,
    ToggleAppFullscreen,
    MoveAgentFocus(AgentFocusMove),
    /// Show the workspace's other view: Agents <-> N:M:K.
    SwitchView,
    /// Leave the open terminal or document, e.g. n1's terminal -> the view without it.
    Back,
    OpenHelp,
    SaveDocument,
    CopyWorkflowPath,
    CaptureScreenshot,
    ToggleWorkspaceTerminal,
    ToggleNotifications,
    ToggleRecentMarkdownOutline,
    ToggleOutlineWorkflowTab,
    ToggleWorkflowQuickModal,
    SetOutlinePanelCollapsed(bool),
    PasteRecentMarkdownDiffsToAgent,
    ToggleExtraTools,
    ToggleRecentAgentHelixTargets,
    AgentMarkdownShortcut,
    ToggleMarkdownEditorPreview,
    SetCenterMode(CenterMode),
    ToggleHelix,
    AddWorkspace,
    OpenSettings,
    SwitchActiveWorkspace,
    SwitchInactiveWorkspace,
    SelectAgentSlot(usize),
}
/// 根据用户操作提交给 drain 的弹窗变化，例如 工作流确认。
pub enum DialogAction {
    /// 下一份主弹窗草稿与可选按钮动作。
    App {
        target: Option<usize>,
        next: Option<AppDialog>,
        command: Option<DialogCommand>,
    },
    /// 关闭工作流确认层时执行的保存或丢弃动作。
    Quick(Option<DialogCommand>),
}

/// 主弹窗内的业务操作，例如确认重命名后由 drain 更新文档。
pub enum DialogCommand {
    Outline(OutlineAction),
    OpenRecentHelixTarget(RecentHelixTarget),
    SaveThenOpen(PathBuf),
    DiscardThenOpen(PathBuf),
    SaveWorkflowThenSelect(WorkflowSelectionTarget, WorkflowTargetOpenMode),
    DiscardWorkflowThenSelect(WorkflowSelectionTarget, WorkflowTargetOpenMode),
    MutateWorkflow(WorkflowMutationRequest),
    CreateMarkdown(PathBuf, String),
    CreateFolder(PathBuf, String),
    RenamePath(PathBuf, String),
    DeletePath(PathBuf, bool),
    CloseWorkspace(usize),
    CloseAgentColumn(usize, String),
    CloseAgent(usize, String),
    RenameAgent(usize, String, String),
    CloseAgentRow(usize, usize),
    /// Create an Agent in workspace `usize`, column `String` (or for the pending Workflow binding).
    AddAgent(usize, String, crate::workspace::controller::NewAgentSpec),
    RestartAgent(usize, AgentSlotId, bool),
    SwitchAgent(usize, AgentSlotId, AgentKind),
    SetAgentModel(usize, AgentSlotId, String),
    SetAgentModelProvider(usize, AgentSlotId, String),
    SetAgentWorkDir(usize, AgentSlotId, String),
    SetAgentHelixWorkDir(usize, AgentSlotId, String),
    ConfirmThemeSwitch(ThemeMode),
    RestartWithoutResume,
    /// An action of the NMK workspace at `PathBuf`, e.g. (/w, NewNs {search, Search}).
    Nmk(PathBuf, NmkAction),
    /// Leave the edited NMK document, saving it first (true) or not, then run the action.
    LeaveNmkDoc(PathBuf, NmkAction, bool),
    /// Close workspace `usize` (None: quit) with unsaved documents, saving them first (true) or not.
    CloseUnsaved(Option<usize>, bool),
}

impl AppDialog {
    /// 返回此操作引用的工作区索引，例如从 A 的侧栏确认关闭 B -> B 的索引。
    pub fn workspace_target_mut(&mut self) -> Option<&mut usize> {
        match self {
            Self::CloseWorkspace { index }
            | Self::CloseAgentColumn { index, .. }
            | Self::CloseAgentSubagent { index, .. }
            | Self::RenameSubagent { index, .. }
            | Self::CloseAgentRow { index, .. }
            | Self::AddSubagent { index, .. }
            | Self::RestartAgent { index, .. }
            | Self::SwitchAgent { index, .. }
            | Self::SetAgentModel { index, .. }
            | Self::SetAgentModelProvider { index, .. }
            | Self::SetAgentWorkDir { index, .. }
            | Self::SetAgentHelixWorkDir { index, .. } => Some(index),
            _ => None,
        }
    }
}
