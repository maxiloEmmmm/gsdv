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
    fn apply_theme(&self, ctx: &Self::Context, mode: ThemeMode);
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
        ws: WorkspaceId,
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
        ws: WorkspaceId,
        path: PathBuf,
        absolute: PathBuf,
        markdown_outline_collapsed: bool,
    );
    fn stop_agent_slot(&mut self, index: usize, slot: AgentSlotId);
    fn sync_live_panel_overlay(&mut self);
    /// Stat the files charts read (`file=`, fetch data) and rebuild the changed blocks.
    ///
    /// Example: `data.csv` rewritten, window regains focus -> its chart rebuilds.
    fn check_chart_files(&self, mode: FileCheckMode);
}
/// Workspace data shared by both native event loops.
pub struct WorkspaceState<H: WorkspaceHost> {
    /// Send shared commands to the host's single queue.
    pub events: AppEventSender,
    /// Shared workspace records and live agent processes.
    pub workspace: WorkspaceRuntime<H::Document>,
    /// 当前完整页面与前进、后退历史。
    pub router: uiloop::Router<AppRoute<H::Page>>,
    /// Active overlay instances in opening order.
    pub overlays: uiloop::OverlayStack<ScopedLayer<H::Overlay>>,
    /// GUI/TUI 共用的本地图片解码与纹理缓存。
    pub local_images: H::Images,
    /// Live Panel：每个 workspace 的面板与生产者连接（运行时状态，不持久化）。
    pub panels: crate::panel::host::PanelHost,
    /// Modal fallback for each requested split layout at the current window size.
    pub panel_modal_fit: panel_actions::PanelModalFit,
    /// 打开的 NMK 全局视图面板及其更新状态。
    pub overviews: overview::Overviews,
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
    /// Route seen by the last route-change file check; a different route queues a check.
    pub file_check_route: Option<AppRoute<H::Page>>,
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
    /// Current snapshots of recently closed paths, including changes not yet saved by the writer.
    pub pending_closed_nmk: BTreeMap<PathBuf, Arc<crate::nmk_model::NmkState>>,
    /// 当前 workspace 写入任务；退出时按序等待它再保存最新 dirty 快照。
    pub workspace_store_writer: Option<tokio::task::JoinHandle<std::io::Result<()>>>,
    /// An asynchronous snapshot result has yet to reach the drain.
    pub workspace_store_save_pending: bool,
    /// Earliest retry after a failed snapshot, e.g. ENOSPC -> retry in two seconds.
    pub workspace_store_retry_at: Option<Instant>,
    /// 最近一次完整 UI frame 完成绘制的时间。
    /// 当前 frame 之后是否还需要再绘制一个完整 frame。
    pub render_dirty: bool,
    /// app 当前是否正在构建完整 UI frame。
    pub rendering_frame: bool,
    /// 后台任务完成后用于唤醒 app 的最近 egui context。
    pub app_repaint_ctx: Option<H::Context>,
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
    type Target = WorkspaceRuntime<H::Document>;
    fn deref(&self) -> &WorkspaceRuntime<H::Document> {
        &self.workspace
    }
}
impl<H: WorkspaceHost> std::ops::DerefMut for WorkspaceState<H> {
    fn deref_mut(&mut self) -> &mut WorkspaceRuntime<H::Document> {
        &mut self.workspace
    }
}

impl<H: WorkspaceHost> WorkspaceState<H> {
    /// Restore saved workspaces and attach their runtime to the frontend queue.
    pub fn new(
        value: InitialGuiData,
        agent_launch: crate::agent::AgentLaunchConfig,
        mode: ThemeMode,
        background_runtime: Arc<tokio::runtime::Runtime>,
        workspace_events: AppEventSender,
        pomodoro: H::Pomodoro,
    ) -> Self {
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
            panel_modal_fit: Default::default(),
            overviews: Default::default(),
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
            file_check_route: None,
            pending_runtime_settings_save: false,
            pending_language_settings_save: false,
            pending_network_settings_save: false,
            pending_remote_server_restart: false,
            pending_default_agent_kind_save: false,
            pending_closed_nmk: BTreeMap::new(),
            workspace_store_writer: None,
            workspace_store_save_pending: false,
            workspace_store_retry_at: None,
            render_dirty: true,
            rendering_frame: false,
            app_repaint_ctx: None,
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
