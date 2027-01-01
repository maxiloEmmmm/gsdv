//! Workspace commands delivered through the native event loop.
use super::*;
/// Native-independent workspace command or background completion.
#[derive(strum::EnumDiscriminants)]
#[strum_discriminants(name(AppEventKind), derive(strum::VariantNames))]
pub enum AppEvent {
    /// Workspace command or agent background result.
    Nmk(RuntimeEvent),
    /// A presentation requested by the shared workspace runtime.
    NmkPresentation(Presentation),
    /// Report asynchronous snapshot completion, e.g. ENOSPC -> pause workflow dispatch.
    /// Ok names the finished work the ledgers may let go of.
    WorkspaceStoreSaved(Result<Vec<crate::nmk_ledger::DoneWritten>, String>),
    /// The store file could not be read at start: it is kept as is and nothing is saved this
    /// session, e.g. "~/.gsdv/store: unknown variant `merged` … at line 3 column 20".
    StoreUnreadable(String),
    /// Turn what Codex brings along on or off, asked for in Settings of either front end.
    SetCodexExtras(crate::codex_extras::CodexExtras),
    /// What Codex's config.toml says about it now, read or just written; Err names the file and why.
    CodexExtras(Result<crate::codex_extras::CodexExtras, String>),
    /// Change the desktop layout in drain, e.g. choose Spotlight from the rail.
    SetSpotlight(bool),
    /// Reorder the Spotlight list in drain, as a leader change can navigate to another workspace.
    SetSpotlightRank(bool),
    /// Select the Spotlight entry that generated the click, even after rail indices shift.
    SelectSpotlightAgent {
        /// Workspace root at the time of the click.
        workspace: PathBuf,
        /// Agent row or subagent in that workspace.
        slot: AgentSlotId,
        /// Optional action selected from the same row's menu.
        action: Option<AgentTabAction>,
    },
    /// Close the instance identified at the time of input.
    CloseOverlay(uiloop::OverlayId),
    /// Move within the image viewer that received the original keyboard or pointer action.
    MoveImageGallery(uiloop::OverlayId, isize),
    /// 请求在后台加载一张本地图片。
    RequestLocalImage {
        /// 已解析的绝对图片路径。
        path: PathBuf,
        /// 加载成功后是否加入顶层画廊。
        gallery: bool,
    },
    /// 本地图片后台解码完成。
    LocalImageLoaded {
        /// 请求对应的绝对图片路径。
        path: PathBuf,
        /// 解码像素或安全校验错误。
        result: Result<local_image::DecodedLocalImage, String>,
    },
    /// 单个 workspace 的 memo 保存完成。
    MemoSaved {
        ws: WorkspaceId,
        error: Option<String>,
    },
    /// 单个 workspace 的 outline 刷新完成。
    WorkspaceOutlineRefreshed {
        /// Workspace that scheduled the refresh.
        ws: WorkspaceId,
        /// Workspace path used to discard stale refresh results.
        workspace_path: PathBuf,
        /// Newly built visible outline tree.
        outline: Vec<OutlineNode>,
        /// Selected Markdown file after fallback selection.
        selected_file: Option<PathBuf>,
    },
    /// 单个 workspace 的 workflow tree 刷新完成。
    WorkflowTreeLoaded {
        /// Prepared workflow projection shared by the NMK canvas and routing.
        requirements: Vec<crate::nmk_model::NmkRequirement>,
        /// Repositories found in the workspace (NMK multi-repo, 2.1).
        repos: std::sync::Arc<crate::workspace_repos::Repos>,
        /// Reference graph over every repository's specs (2.3).
        graph: std::sync::Arc<crate::spec_graph::Graph>,
        /// Branch `origin/HEAD` names per repository (relative path), where it is set.
        origin_heads: std::sync::Arc<std::collections::BTreeMap<PathBuf, String>>,
        /// 各仓库解析好的规格分支（加载任务单一负责；拿不到的不放）。
        spec_branches: std::sync::Arc<std::collections::BTreeMap<PathBuf, String>>,
        /// 读自规格检出的仓库：检出这次加载时所在的提交（plan 的规格快照，O-54）。
        spec_heads: std::sync::Arc<std::collections::BTreeMap<PathBuf, String>>,
        /// 这次没能从规格分支读到最新内容的仓库与原因（`workflow_load::Loaded::unread`）。
        unread: std::sync::Arc<std::collections::BTreeMap<PathBuf, String>>,
        /// 这次加载发现的目标分支改写（O-66）：NMK 记 journal、给在途的变更发信。
        rewrites: Vec<crate::workflow_load::SpecRewrite>,
        /// 树里每个仓库的规格来源（仓库目录或规格检出）。
        sources:
            std::sync::Arc<std::collections::BTreeMap<PathBuf, crate::workflow_load::SpecSource>>,
        /// 不致命的加载提示（顶层规格不参与 NMK、退回读目录的原因等）。
        notices: Vec<String>,
        ws: WorkspaceId,
        workspace_path: PathBuf,
        /// 本次加载是否执行了子 repo 发现扫描。
        scanned_sub_workflows: bool,
        result: Result<WorkflowTree, String>,
    },
    /// 编辑器写入规格检出后，提交到规格分支的结果（Ok(None)：没有改动）。
    SpecCheckoutCommitted {
        ws: WorkspaceId,
        workspace_path: PathBuf,
        result: Result<Option<String>, String>,
    },
    /// 添加 workspace 的后台准备完成。
    WorkspaceAddPrepared {
        result: Result<WorkspaceAddTaskResult, String>,
    },
    /// 切换本地 workspace 目录的后台准备完成。
    WorkspaceDirectoryChangePrepared {
        result: Result<WorkspaceDirectoryChangeTaskResult, String>,
    },
    /// 外置工具目录扫描和初始 value 加载完成。
    ExtraToolsScanned {
        workspace_path: Option<PathBuf>,
        result: Result<ExtraToolsScanResult, String>,
    },
    /// 单个外置工具 value 刷新完成。
    ExtraToolValueLoaded {
        key: ExtraToolKey,
        result: Result<String, String>,
    },
    /// 单个外置工具 action 执行完成。
    ExtraToolActionFinished {
        key: ExtraToolKey,
        action: String,
        result: ExtraToolActionResult,
    },
    /// 用户请求执行单个外置工具 action。
    ExtraToolActionRequested { key: ExtraToolKey, action: String },
    /// 用户请求中断单个外置工具 action。
    ExtraToolInterruptRequested { key: ExtraToolKey },
    /// 单个 workspace 的 Markdown 文件保存完成。
    DocumentSaved {
        ws: WorkspaceId,
        path: PathBuf,
        text: String,
        result: Result<(), String>,
        diff_history_error: Option<String>,
    },
    /// workflow step 左右片段保存完成。
    WorkflowStepSaved {
        ws: WorkspaceId,
        /// 保存请求发出时的 workspace 路径，用于丢弃过期结果。
        workspace_path: PathBuf,
        target: WorkflowSelectionTarget,
        result: Result<WorkflowSaveSuccess, String>,
    },
    /// workflow tree 右键菜单文件修改完成。
    WorkflowMutationFinished {
        ws: WorkspaceId,
        /// mutation 发出时的 workspace 路径，用于隔离过期异步结果。
        workspace_path: PathBuf,
        request: WorkflowMutationRequest,
        result: Result<(), String>,
    },
    /// Workflow Agent 分层 sidecar 后台保存完成。
    WorkflowAgentSidecarSaved {
        /// 所属 workspace 的根路径（写入时的快照）。
        workspace_path: PathBuf,
        /// 保存或删除的 workspace 相对 sidecar 路径。
        sidecar_path: PathBuf,
        /// 本次后台写入使用的快照代次。
        revision: u64,
        /// 本地 writer 的结果。
        result: Result<(), String>,
    },
    /// Recent Markdown diff context prepared for the active Agent input.
    MarkdownDiffPromptBuilt { result: Result<String, String> },
    /// UI 显式命令触发的文件系统修改完成。
    FileMutationFinished(FileMutationResult),
    /// workspace close 前的 sidecar 删除完成。
    WorkspaceCloseSidecarsDeleted {
        ws: WorkspaceId,
        result: Result<(), String>,
    },
    /// Terminal host 创建完成。
    TerminalHostSpawned {
        key: TerminalSpawnKey,
        result: Result<WorkspaceTerminalHost, String>,
    },
    /// 用户请求立即停止一个 Agent 进程，但保留 tab 和会话配置。
    AgentStopRequested {
        /// Agent 所属 workspace。
        ws: WorkspaceId,
        /// 需要停止的 main 或 subagent 槽位。
        agent_slot: AgentSlotId,
    },
    /// 用户请求重新启动一个手动停止的 Agent 进程。
    AgentStartRequested {
        /// Agent 所属 workspace。
        ws: WorkspaceId,
        /// 需要启动的 main 或 subagent 槽位。
        agent_slot: AgentSlotId,
    },
    /// terminal runtime 投递的粗粒度 UI 状态通知。
    TerminalRuntime(TerminalRuntimeEvent),
    /// 终端文件点击的 Helix 启动参数构建完成。
    TerminalFileHelixSpecBuilt {
        ws: WorkspaceId,
        spec: HelixLaunchSpec,
    },
    /// 终端路径点击的文件系统分类完成。
    TerminalOutputPathClassified {
        /// 目标 workspace。
        ws: WorkspaceId,
        /// 后台分类后的输出目标。
        click: TerminalOutputClick,
        /// 可选 Helix 工作目录覆盖。
        helix_work_dir: Option<PathBuf>,
        /// 发起点击的前端。
        origin: TerminalOutputClickOrigin,
    },
    /// Helix 可执行文件可用性检查完成。
    HelixBinaryChecked { available: bool },
    /// 文件管理器定位命令完成。
    RevealPathFinished { result: Result<(), String> },
    /// remote server listener 成功绑定到目标地址。
    RemoteServerStarted { generation: u64, address: String },
    /// remote server listener 启动或接收连接失败。
    RemoteServerFailed { generation: u64, error: String },
    /// remote HTTP API 通过唯一队列请求 GUI 状态或 agent 侧效果。
    RemoteApiRequest(remote::RemoteApiEnvelope),
    /// 明确时机（焦点回来、切换视图、agent 写文件或一轮结束、刷新图标）检查一个 workspace 的文件。
    CheckFiles {
        /// 被检查的 workspace。
        ws: WorkspaceId,
        /// stat 后变了才重读，或强制全部重读。
        mode: FileCheckMode,
    },
    /// 后台 stat 完成，带回本次版本戳。
    FilesChecked {
        /// 被检查的 workspace。
        ws: WorkspaceId,
        /// 派发时的 root；切换目录后结果作废。
        workspace_path: PathBuf,
        /// 派发时的检查方式。
        mode: FileCheckMode,
        /// 本次 stat 得到的版本戳。
        stamps: FileStamps,
    },
    /// 外置工具产生一行通知。
    Notification(String),
    /// 鼠标侧键请求全局历史导航，例如前侧键前进一页。
    NavigateHistory {
        /// true 前进，false 后退。
        forward: bool,
    },
    /// 点击工作区控件产生的动作；路径标识绘制该控件时的工作区。

    /// 切换全局工作区过滤器，必要时导航到首个可见工作区。
    ToggleWorkspaceFocusFilter,
    /// input runtime 解析出的 terminal 输入字节。
    InputTerminalBytes {
        ws: WorkspaceId,
        target: TerminalSurfaceKind,
        agent_slot: AgentSlotId,
        bytes: Vec<u8>,
    },
    /// input runtime 检测到番茄钟相关输入。
    PomodoroInputDetected,
    /// 派发 settings 保存副作用。
    ProcessPendingSettingsSideEffects,
    /// 派发 memo 保存任务。
    ProcessPendingMemoSaves,
    /// 完成主题变化触发的延迟 Agent 重启。
    FinishPendingAgentThemeRestarts,
    /// 更新当前 route 的终端 repaint gate。
    SyncTerminalEventRepaintFlags,
    /// 处理 busy agent watchdog 截止时间。
    ProcessAgentBusyWatchdogs,
    /// 用户手动重启工作计时，例如点击工作台 Reset。
    StartPomodoroWork,
    /// 用户手动开始休息，例如点击工作台 Rest。
    StartPomodoroRest,
    /// 推进番茄钟状态。
    ProcessPomodoroState,
    /// 派发外置工具扫描、刷新和 action 后续工作。
    ProcessExtraTools,
    /// 提示在 drain 时创建，例如保存操作完成后显示消息。
    ShowToast(String, ToastLevel),
    /// 到期后按实例移除提示，例如先打开的保存提示先消失。
    ExpireToast(uiloop::OverlayId),
    /// 外部 hook 通过 socket/pipe 投递的数据。
    ExternalHook(hook::ExternalHookEvent),
    /// Live Panel：连接、事件批、断开、后台结果与用户操作。
    Panel(crate::panel::host::PanelAppEvent),
    /// Geometry thresholds changed after laying out the GUI workspace.
    LivePanelFit(panel_actions::PanelModalFit),
    /// A command addressed to a particular open panel modal.
    LivePanelCommand(uiloop::OverlayId, crate::panel::host::PanelUiCommand),
}

impl AppEvent {
    /// The kind of the event, without its content, for the stall record.
    /// Example: CheckFiles{ws, mode} -> "CheckFiles"; Nmk(Tick) -> "Tick".
    pub fn name(&self) -> &'static &'static str {
        match self {
            Self::Nmk(event) => event.name(),
            event => {
                let kind = AppEventKind::from(event) as usize;
                &<AppEventKind as strum::VariantNames>::VARIANTS[kind]
            }
        }
    }
}

/// Typed adapter onto the native event loop. A closed loop returns the undelivered event.
#[derive(Clone)]
pub struct AppEventSender(pub Arc<dyn Fn(AppEvent) -> Result<(), uiloop::Closed> + Send + Sync>);
impl AppEventSender {
    /// Enqueue a workspace event, for example an asynchronous file reload.
    pub fn send(&self, event: AppEvent) -> Result<(), uiloop::Closed> {
        (self.0)(event)
    }
}
