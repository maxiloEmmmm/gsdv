//! `WorkspaceController`: the state shared by both native event loops.
use super::*;
/// Workspace state shared by both native event loops; the single owner of routes,
/// overlay order and payloads, image pixels and the pomodoro clock.
pub struct WorkspaceController {
    /// Send shared commands to the host's single queue.
    pub events: AppEventSender,
    /// Shared workspace records and live agent processes.
    pub workspace: WorkspaceRuntime,
    /// 当前完整页面与前进、后退历史。
    pub router: uiloop::Router<AppRoute>,
    /// Active overlay instances in opening order.
    pub overlays: uiloop::OverlayStack<ScopedLayer>,
    /// GUI/TUI 共用的本地图片像素与 LRU；纹理由 GUI 按路径自持。
    pub local_images: local_image::LocalImageStore,
    /// Live Panel：每个 workspace 的面板与生产者连接（运行时状态，不持久化）。
    pub panels: crate::panel::host::PanelHost,
    /// Which open panels are on disk already, and the task that writes them.
    pub panel_store: super::panel_store::PanelStore,
    /// Node whose document was opened to be edited; its editor starts once the center shows it.
    pub edit_document: Option<String>,
    /// Modal fallback for each requested split layout at the current window size.
    pub panel_modal_fit: panel_actions::PanelModalFit,
    /// 面板绑定的 md 文件：(workspace, panel, file) -> 上次读取时的版本戳（未读过为 `None`）。
    pub panel_files: BTreeMap<(PathBuf, String, PathBuf), Option<FsStamp>>,
    /// 复用 AddSubagent 面板时暂存的 Workflow Agent 创建目标。
    pub pending_workflow_agent_binding: Option<(WorkspaceId, WorkflowAgentBinding)>,
    /// 按 (workspace 路径, sidecar) 合并的 Workflow Agent 后台写队列。
    ///
    /// 不放进 slot：sidecar 在项目目录里，关闭 workspace 后也要写完最新一代。
    pub workflow_agent_sidecar_saves: BTreeMap<(PathBuf, PathBuf), WorkflowAgentSidecarSaveState>,
    pub rail_collapsed: bool,
    /// Whether the workspace rail only shows focused workspaces.
    pub focus_filter_enabled: bool,
    /// Stable Agent ids mapped to persisted spotlight priority levels 1 through 3.
    pub spotlight_agents: BTreeMap<String, u8>,
    /// Whether spotlight follows the first Agent whenever ordering changes.
    pub spotlight_rank_mode: bool,
    /// Runtime stop sequence used to keep earlier stopped Agents ahead of later ones.
    pub spotlight_stopped_order: BTreeMap<String, u64>,
    /// Next runtime stop sequence assigned to an Agent entering a stopped state.
    pub spotlight_next_stopped_order: u64,
    /// First sorted Agent observed by rank mode before the latest ordering change.
    pub spotlight_leader_agent_id: Option<String>,
    /// Theme restored when spotlight mode exits after forcing its dark surface.
    pub spotlight_return_theme: Option<ThemeMode>,
    /// 用户设置的新 workspace 默认 agent。
    pub default_agent_kind: AgentKind,
    /// Local Claude profile titles loaded before rendering. Example: `work.json` -> `work`.
    pub claude_provider_names: Vec<String>,
    /// Codex `[model_providers.<name>]` names of ~/.codex/config.toml loaded before rendering,
    /// offered by the TUI provider menu next to the built-in `openai`. Example: ["acme"].
    pub codex_provider_names: Vec<String>,
    /// What Codex's config.toml says about its plugins and built-in skills, as last read; None before
    /// Settings was open. Written only by `AppEvent::CodexExtras`.
    pub codex_extras: Option<Result<crate::codex_extras::CodexExtras, String>>,
    /// That file is being read or written: nothing else starts on it, and Settings waits.
    pub codex_extras_busy: bool,
    /// View seen by the last view-change file check: the route and a key of what is shown
    /// inside it (NMK selection, the frontend's own view); a different view queues a check.
    pub file_check_route: Option<(AppRoute, u64)>,
    /// runtime settings 需要从事件阶段派发持久化。
    pub pending_runtime_settings_save: bool,
    /// 语言设置需要从事件阶段持久化。
    pub pending_language_settings_save: bool,
    /// network settings 需要从事件阶段派发持久化。
    pub pending_network_settings_save: bool,
    /// remote server 设置变化后需要从事件阶段重启 listener。
    pub pending_remote_server_restart: bool,
    /// 默认 agent 类型需要从事件阶段持久化。
    pub pending_default_agent_kind_save: bool,
    /// Ledgers of workspaces closed (or switched to another directory) before their last
    /// change was written, by workspace path; the store writer writes them, a reopen takes
    /// its own back. Example: /w closed with rev 3 unsaved -> {/w: write of rev 3}.
    pub pending_closed_ledgers: BTreeMap<PathBuf, crate::nmk_ledger::LedgerWrite>,
    /// 当前 workspace 写入任务；退出时按序等待它再保存最新 dirty 快照。
    pub workspace_store_writer:
        Option<crate::task::BlockingHandle<std::io::Result<Vec<crate::nmk_ledger::DoneWritten>>>>,
    /// An asynchronous snapshot result has yet to reach the drain.
    pub workspace_store_save_pending: bool,
    /// The ledger revisions the running snapshot writes, by workspace path; applied when it
    /// succeeds. Example: [(/w, 3)] -> /w's ledger is saved up to rev 3.
    pub workspace_store_saving_ledgers: Vec<(PathBuf, u64)>,
    /// Earliest retry after a failed snapshot, e.g. ENOSPC -> retry in two seconds.
    pub workspace_store_retry_at: Option<Instant>,
    /// Why the store file could not be read at start (path, line, column); set only by
    /// `AppEvent::StoreUnreadable`, shown as a warning banner for the whole session.
    pub store_unreadable: Option<String>,
    /// 当前 frame 之后是否还需要再绘制一个完整 frame：前端唯一的重绘信号。
    pub render_dirty: bool,
    /// 可见终端可能有新 PTY 输出（damage 提示）：只有终端内容真的变了才出帧。
    pub terminal_output_pending: bool,
    /// app 当前是否正在构建完整 UI frame。
    pub rendering_frame: bool,
    /// 前端在 attach 时填入的唤醒与剪贴板操作；未 attach 时全部为空操作。
    pub port: FrontendPort,
    /// 当前是否正在检查 `hx --version`。
    pub helix_binary_check_in_flight: bool,
    /// 等待 Helix binary 可用性结果的打开请求。
    pub pending_helix_open_request: Option<HelixOpenRequest>,
    pub helix_binary_available: bool,
    /// Agent 主界面的外置脚本工具状态。
    pub extra_tools: ExtraToolsState,
    pub notifications: NotificationCenter,
    pub notification_return_context: Option<NotificationReturnContext>,
    pub app_language: AppLanguage,
    pub runtime_settings: RuntimeSettings,
    pub network_settings_dialog_baseline: Option<NetworkSettings>,
    /// 当前 remote server listener 的配置代次。
    pub remote_server_generation: u64,
    /// 当前 remote server listener 后台任务。
    pub remote_server_task: Option<tokio::task::JoinHandle<()>>,
    /// Global in-memory pomodoro state for the current app session.
    pub pomodoro: PomodoroState,
    /// Frontend work left by core transitions; the frontend drains it after each event.
    pub(crate) effects: Vec<Effect>,
    /// Layer kinds this frontend routes input to, fixed at construction.
    pub(crate) input_layers: LayerMask,
}
impl WorkspaceController {
    /// Restore saved workspaces and attach their runtime to the frontend queue.
    ///
    /// `input_layers` is the frontend's constant input mask, e.g. the TUI routes only its own layers.
    pub fn new(
        value: InitialGuiData,
        agent_launch: crate::agent::AgentLaunchConfig,
        mode: ThemeMode,
        background_runtime: Arc<tokio::runtime::Runtime>,
        workspace_events: AppEventSender,
        input_layers: LayerMask,
    ) -> Self {
        // The banner reaches the UI state through the drain like every other notice.
        if let Some(reason) = value.store_error {
            let _ = workspace_events.send(AppEvent::StoreUnreadable(reason));
        }
        let workspace = WorkspaceRuntime::new(
            value.workspaces,
            agent_launch.clone(),
            mode,
            background_runtime.clone(),
            {
                let tx = workspace_events.clone();
                Arc::new(move |event| tx.send(AppEvent::Nmk(event)).is_ok())
            },
            {
                let tx = workspace_events.clone();
                Arc::new(move |event| {
                    let _ = tx.send(AppEvent::NmkPresentation(event));
                })
            },
        );
        Self {
            events: workspace_events.clone(),
            overlays: uiloop::OverlayStack::new(),
            router: uiloop::Router::new(AppRoute::remembered(
                value.active_workspace,
                &workspace.slots,
            )),
            workspace,
            local_images: Default::default(),
            panels: crate::panel::host::PanelHost::default(),
            panel_store: Default::default(),
            edit_document: None,
            panel_modal_fit: Default::default(),
            panel_files: BTreeMap::new(),
            pending_workflow_agent_binding: None,
            workflow_agent_sidecar_saves: BTreeMap::new(),
            rail_collapsed: value.rail_collapsed,
            focus_filter_enabled: value.focus_filter_enabled,
            spotlight_agents: value.spotlight_agents,
            spotlight_rank_mode: value.spotlight_rank_mode,
            spotlight_stopped_order: BTreeMap::new(),
            spotlight_next_stopped_order: 0,
            spotlight_leader_agent_id: None,
            spotlight_return_theme: None,
            default_agent_kind: agent_launch.kind,
            claude_provider_names: crate::claude_provider::names(),
            codex_provider_names: crate::data::load_codex_model_provider_names(),
            codex_extras: None,
            codex_extras_busy: false,
            file_check_route: None,
            pending_runtime_settings_save: false,
            pending_language_settings_save: false,
            pending_network_settings_save: false,
            pending_remote_server_restart: false,
            pending_default_agent_kind_save: false,
            pending_closed_ledgers: BTreeMap::new(),
            workspace_store_writer: None,
            workspace_store_save_pending: false,
            workspace_store_saving_ledgers: Vec::new(),
            workspace_store_retry_at: None,
            store_unreadable: None,
            render_dirty: true,
            terminal_output_pending: false,
            rendering_frame: false,
            port: FrontendPort::detached(),
            helix_binary_check_in_flight: false,
            pending_helix_open_request: None,
            helix_binary_available: false,
            extra_tools: ExtraToolsState::new(Instant::now()),
            notifications: NotificationCenter::default(),
            notification_return_context: None,
            app_language: data::load_app_language(),
            runtime_settings: data::load_runtime_settings(),
            network_settings_dialog_baseline: None,
            remote_server_generation: 0,
            remote_server_task: None,
            pomodoro: PomodoroState::new(Instant::now()),
            effects: Vec::new(),
            input_layers,
        }
    }
}
