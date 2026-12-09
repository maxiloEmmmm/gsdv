//! Native integration points and the state consumed by workspace actions.
use super::*;
/// Frontend operations which need a native window, overlay, or document renderer.
pub trait WorkspaceHost:
    std::ops::DerefMut<Target = WorkspaceState<Self>> + Sized + 'static
{
    type Context: Clone + Send + Sync + 'static;
    type Page: Copy + Eq + Default;
    type Overlay;
    type Document: Default;
    type Texture;
    type Images: Default + std::ops::DerefMut<Target = local_image::LocalImageStore<Self::Texture>>;
    type Pomodoro: PomodoroClock;
    fn handle_live_panel_command(
        &mut self,
        id: uiloop::OverlayId,
        command: crate::panel::host::PanelUiCommand,
    );
    fn apply_theme(&self, ctx: &Self::Context, mode: theme::ThemeMode);
    fn wake(&self, ctx: &Self::Context) -> FrontendWake;
    fn apply_local_image_loaded(
        &mut self,
        ctx: &Self::Context,
        path: PathBuf,
        result: Result<local_image::DecodedLocalImage, String>,
    );
    fn apply_nmk_presentation(&mut self, ctx: &Self::Context, event: Presentation);
    fn apply_workspace_add_result(
        &mut self,
        ctx: &Self::Context,
        result: Result<WorkspaceAddTaskResult, String>,
    );
    fn apply_workspace_close_sidecar_result(
        &mut self,
        _ctx: &Self::Context,
        index: usize,
        workspace_path: PathBuf,
        result: Result<(), String>,
    );
    fn close_overlay(&mut self, id: uiloop::OverlayId);
    fn enter_nmk_workspace(&mut self);
    fn handle_remote_agent_image(
        &mut self,
        ctx: &Self::Context,
        input: RemoteAgentImage,
    ) -> RemoteApiResult;
    fn next_live_panel_tick_delay(&self) -> Option<Duration>;
    fn nmk_view_visible(&self) -> bool;
    fn open_helix_drawer_for_active_workspace(&mut self);
    fn process_pending_settings_side_effects(&mut self, ctx: &Self::Context);
    fn remembered_workspace_route(&self, index: usize) -> AppRoute<Self::Page>;
    fn remote_clipboard(&self, ctx: &Self::Context) -> RemoteClipboard;
    fn reset_workspace_runtime_for_directory_change(&mut self, index: usize);
    fn schedule_timed_update(&self, ctx: &Self::Context, duration: Duration);
    fn spawn_document_load_task(
        &self,
        index: usize,
        path: PathBuf,
        absolute: PathBuf,
        markdown_outline_collapsed: bool,
    );
    fn stop_agent_slot(&mut self, index: usize, slot: AgentSlotId);
    fn sync_live_panel_overlay(&mut self);
}
/// Workspace data shared by both native event loops.
pub struct WorkspaceState<H: WorkspaceHost> {
    /// Send shared commands to the host's single queue.
    pub events: AppEventSender,
    /// Shared workspace records and live agent processes.
    pub workspace: WorkspaceRuntime,
    /// 当前完整页面与前进、后退历史。
    pub router: uiloop::Router<AppRoute<H::Page>>,
    /// Active overlay instances in opening order.
    pub overlays: uiloop::OverlayStack<ScopedLayer<H::Overlay>>,
    pub terminal_hosts: Vec<WorkspaceTerminalHosts>,
    /// 每个 workspace 最近通过 Agent 文件行打开过的 Helix 目标。
    pub recent_agent_helix_targets: Vec<Vec<RecentHelixTarget>>,
    /// Active agent terminal slot for each workspace.
    pub active_agent_slots: Vec<AgentSlotId>,
    /// 每个 workspace 的 Agent Busy 无输出守护状态。
    pub agent_busy_watchdogs: Vec<BTreeMap<AgentSlotId, AgentBusyWatchdogState>>,
    pub pending_agent_theme_restarts: Vec<Option<Instant>>,
    pub documents: Vec<DocumentState<H::Document>>,
    /// GUI/TUI 共用的本地图片解码与纹理缓存。
    pub local_images: H::Images,
    /// Live Panel：每个 workspace 的面板与生产者连接（运行时状态，不持久化）。
    pub panels: crate::panel::host::PanelHost,
    /// Modal fallback for each requested split layout at the current window size.
    pub panel_modal_fit: panel_actions::PanelModalFit,
    /// md 文件监听任务的停止标记：(workspace, panel, file) -> stop。
    pub panel_file_watches: BTreeMap<(PathBuf, String, PathBuf), Arc<AtomicBool>>,
    /// 复用 AddSubagent 面板时暂存的 Workflow Agent 创建目标。
    pub pending_workflow_agent_binding: Option<(usize, WorkflowAgentBinding)>,
    /// 按 (workspace 路径, sidecar) 合并的 Workflow Agent 后台写队列。
    ///
    /// 用路径而不是下标做键：关闭左侧 workspace 后在途结果仍能对上。
    pub workflow_agent_sidecar_saves: BTreeMap<(PathBuf, PathBuf), WorkflowAgentSidecarSaveState>,
    /// 每个 workspace 的左侧面板当前 tab。
    pub outline_panel_tabs: Vec<OutlinePanelTab>,
    /// 每个 workspace 的 workflow tree 和片段编辑状态。
    pub workflow_states: Vec<WorkflowUiState>,
    /// 每个 workspace 最近一次 memo 保存错误，用于底栏提示。
    pub memo_save_errors: Vec<Option<String>>,
    pub screenshot_sequence: u64,
    pub last_screenshot_path: Option<PathBuf>,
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
    pub spotlight_return_theme: Option<theme::ThemeMode>,
    /// 用户设置的新 workspace 默认 agent。
    pub default_agent_kind: AgentKind,
    /// Local Claude profile titles loaded before rendering. Example: `work.json` -> `work`.
    pub claude_provider_names: Vec<String>,
    pub fs_watcher: Arc<Mutex<FsWatcherService>>,
    pub fs_watch_dirty: FsWatchDirtyState,
    /// 上一次 UI pass 中 memo 文本变化的 workspace。
    pub pending_memo_saves: BTreeSet<usize>,
    /// runtime settings 需要从事件阶段派发持久化。
    pub pending_runtime_settings_save: bool,
    /// 语言设置需要从事件阶段持久化。
    pub pending_language_settings_save: bool,
    /// font settings 需要从事件阶段应用并派发持久化。
    pub pending_font_settings_save: bool,
    /// network settings 需要从事件阶段派发持久化。
    pub pending_network_settings_save: bool,
    /// remote server 设置变化后需要从事件阶段重启 listener。
    pub pending_remote_server_restart: bool,
    /// 默认 agent 类型需要从事件阶段持久化。
    pub pending_default_agent_kind_save: bool,
    /// debug 截图请求文件轮询是否启用。
    pub screenshot_request_poll_enabled: bool,
    /// Current snapshots of recently closed paths, including changes not yet saved by the writer.
    pub pending_closed_nmk: BTreeMap<PathBuf, Arc<crate::nmk_model::NmkState>>,
    /// 当前 workspace 写入任务；退出时按序等待它再保存最新 dirty 快照。
    pub workspace_store_writer: Option<tokio::task::JoinHandle<std::io::Result<()>>>,
    /// An asynchronous snapshot result has yet to reach the drain.
    pub workspace_store_save_pending: bool,
    /// Earliest retry after a failed snapshot, e.g. ENOSPC -> retry in two seconds.
    pub workspace_store_retry_at: Option<Instant>,
    /// 最近一次检查可选截图请求文件的时间。
    pub last_screenshot_request_poll: Instant,
    /// 最近一次完整 UI frame 完成绘制的时间。
    /// 当前 frame 之后是否还需要再绘制一个完整 frame。
    pub render_dirty: bool,
    /// app 当前是否正在构建完整 UI frame。
    pub rendering_frame: bool,
    /// 后台任务完成后用于唤醒 app 的最近 egui context。
    pub app_repaint_ctx: Option<H::Context>,
    /// 正在 UI 路径之外创建的 terminal host。
    pub pending_terminal_spawns: BTreeSet<TerminalSpawnKey>,
    /// 正在后台刷新 outline 的 workspace。
    pub outline_refreshes_in_flight: BTreeSet<usize>,
    /// 刷新期间再次收到 outline 请求的 workspace。
    pub pending_outline_refreshes: BTreeSet<usize>,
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
    pub pomodoro: H::Pomodoro,
}
impl<H: WorkspaceHost> std::ops::Deref for WorkspaceState<H> {
    type Target = WorkspaceRuntime;
    fn deref(&self) -> &WorkspaceRuntime {
        &self.workspace
    }
}
impl<H: WorkspaceHost> std::ops::DerefMut for WorkspaceState<H> {
    fn deref_mut(&mut self) -> &mut WorkspaceRuntime {
        &mut self.workspace
    }
}

impl<H: WorkspaceHost> WorkspaceState<H> {
    /// Restore saved workspaces and attach their runtime to the frontend queue.
    pub fn new(
        value: InitialGuiData,
        agent_launch: crate::agent::AgentLaunchConfig,
        mode: theme::ThemeMode,
        background_runtime: Arc<tokio::runtime::Runtime>,
        workspace_events: AppEventSender,
        pomodoro: H::Pomodoro,
        screenshot_request_poll_enabled: bool,
    ) -> Self {
        let terminal_hosts = (0..value.workspaces.len())
            .map(|_| WorkspaceTerminalHosts::default())
            .collect();
        let recent_agent_helix_targets = (0..value.workspaces.len()).map(|_| Vec::new()).collect();
        let active_agent_slots = (0..value.workspaces.len())
            .map(|_| AgentSlotId::Main)
            .collect();
        let agent_busy_watchdogs = (0..value.workspaces.len())
            .map(|_| BTreeMap::from([(AgentSlotId::Main, AgentBusyWatchdogState::default())]))
            .collect();
        let pending_agent_theme_restarts = (0..value.workspaces.len()).map(|_| None).collect();
        let documents = value
            .workspaces
            .iter()
            .map(|workspace| DocumentState {
                markdown_outline_collapsed: workspace.markdown_outline_collapsed,
                ..DocumentState::default()
            })
            .collect();
        let outline_panel_tabs = (0..value.workspaces.len())
            .map(|_| OutlinePanelTab::Outline)
            .collect();
        let workflow_states = (0..value.workspaces.len())
            .map(|_| WorkflowUiState::default())
            .collect();
        let memo_save_errors = (0..value.workspaces.len()).map(|_| None).collect();
        Self {
            events: workspace_events.clone(),
            overlays: uiloop::OverlayStack::new(),
            router: uiloop::Router::new(AppRoute::remembered(
                value.active_workspace,
                &value.workspaces,
            )),
            workspace: WorkspaceRuntime::new(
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
            ),
            terminal_hosts,
            recent_agent_helix_targets,
            active_agent_slots,
            agent_busy_watchdogs,
            pending_agent_theme_restarts,
            documents,
            local_images: Default::default(),
            panels: crate::panel::host::PanelHost::default(),
            panel_modal_fit: Default::default(),
            panel_file_watches: BTreeMap::new(),
            pending_workflow_agent_binding: None,
            workflow_agent_sidecar_saves: BTreeMap::new(),
            outline_panel_tabs,
            workflow_states,
            memo_save_errors,
            screenshot_sequence: 0,
            last_screenshot_path: None,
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
            fs_watcher: Arc::new(Mutex::new(FsWatcherService::new(workspace_events.clone()))),
            fs_watch_dirty: FsWatchDirtyState::new(),
            pending_memo_saves: BTreeSet::new(),
            pending_runtime_settings_save: false,
            pending_language_settings_save: false,
            pending_font_settings_save: false,
            pending_network_settings_save: false,
            pending_remote_server_restart: false,
            pending_default_agent_kind_save: false,
            screenshot_request_poll_enabled,
            pending_closed_nmk: BTreeMap::new(),
            workspace_store_writer: None,
            workspace_store_save_pending: false,
            workspace_store_retry_at: None,
            last_screenshot_request_poll: Instant::now(),
            render_dirty: true,
            rendering_frame: false,
            app_repaint_ctx: None,
            pending_terminal_spawns: BTreeSet::new(),
            outline_refreshes_in_flight: BTreeSet::new(),
            pending_outline_refreshes: BTreeSet::new(),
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
            pomodoro: pomodoro,
        }
    }
}
