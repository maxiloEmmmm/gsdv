use gsdv_core::workspace::remote::{RemoteAgentImage, RemoteApiResult, RemoteClipboard};
type PomodoroState = NativePomodoro;
use gsdv_core::workspace::controller as shared;
use shared::AppEvent as WorkspaceEvent;
use shared::lifecycle::*;
use shared::{
    AgentActions, CommandActions, DialogsActions, DispatchActions, DocumentActions,
    ExtraToolsActions, FsActions, FsWatchAppEvent, FsWatchDirtyState, FsWatcherService,
    LifecycleActions, LocalImageActions, MarkdownOutlinePanelResult, NavigationActions,
    NotificationsActions, OverlayActions, PanelActions, PomodoroActions, PomodoroClock,
    PomodoroPhase, RemoteServerActions, SpotlightActions, StoreActions, TasksActions,
    TerminalUiActions, Toast, WorkflowActions, WorkspaceHost, WorkspaceWatchSpec,
    WorkspacesActions,
};
type AppEventSender = uiloop::Sender<AppEvent>;
type AppLayer = shared::AppLayer<<WorkspaceApp as WorkspaceHost>::Overlay>;
type ScopedLayer = shared::ScopedLayer<<WorkspaceApp as WorkspaceHost>::Overlay>;
type AppRoute = shared::AppRoute<<WorkspaceApp as WorkspaceHost>::Page>;
type DocumentState = shared::DocumentState<<WorkspaceApp as WorkspaceHost>::Document>;
use shared::LayerKind;

use crate::workspace::agent::{AgentKind, AgentLaunchConfig};
use crate::workspace::data::{
    self, AppLanguage, CenterMode, FontSettings, InitialGuiData, NetworkSettings, OutlineNode,
    RemoteServerSettings, RuntimeSettings, WorkspaceActivity, WorkspaceViewData,
};
use crate::workspace::hook;
use crate::workspace::i18n;
use crate::workspace::local_image;
use gsdv_core::workspace::agent_slots::AgentSlotId;
use gsdv_core::workspace::fonts::SystemFontEntry;
use gsdv_core::workspace::markdown_outline::MarkdownOutlineEntry;
use gsdv_core::workspace::model::*;
use gsdv_core::workspace::nmk::{NmkInput, Presentation, RuntimeEvent, WorkspaceRuntime};
use gsdv_core::workspace::terminal_sessions::{AgentHostSlot, WorkspaceTerminalHosts};

use crate::workspace::outline::OutlineAction;
use crate::workspace::repaint_gate;
use crate::workspace::session_stream::{
    SessionStreamDescriptor, SessionStreamHub, SessionStreamMessage,
};
use crate::workspace::terminal_host::{
    AgentProcessExit, HelixLaunchSpec, TerminalFileLineClick, TerminalHost,
    TerminalInputShortcutScope, TerminalOutputClick, TerminalRemoteKey, TerminalRemoteOutputSource,
    TerminalRemoteOutputState, TerminalRemoteSnapshot, TerminalRemoteUpdate, TerminalRuntimeEvent,
    TerminalRuntimeEventKind, TerminalRuntimeEventSink, TerminalSessionMetadata,
    TerminalSessionSource, TerminalSurfaceKind, TerminalWorkspaceMetadata, WorkspaceTerminalHost,
    classify_terminal_output_path_click, classify_tui_terminal_output_path_click,
    terminal_agent_input_submit_bytes,
};
use crate::workspace::theme;
use crate::workspace::workflow::{
    WorkflowAgentBinding, WorkflowMutationRequest, WorkflowProjectNode, WorkflowSaveRequest,
    WorkflowSaveSuccess, WorkflowSelectionTarget, WorkflowStepEditor, WorkflowStepNode,
    WorkflowTaskEditor, WorkflowTaskNode, WorkflowTree, path_is_workflow_spec_path,
    workflow_project_state_key, workflow_project_state_key_from_path, workflow_projects,
    workflow_projects_for_display, workflow_root_missing_error, workflow_step_editor_from_node,
    workflow_steps_for_display, workflow_task_editor_from_node, workflow_tasks,
    workflow_tasks_for_display, workflow_trees, workflow_trees_for_display,
};

use crate::workspace::frontend::Color32;

use notify::event::{CreateKind, EventKind, ModifyKind, RemoveKind};
use notify::{RecursiveMode, Watcher};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs};

#[path = "app_overlay.rs"]
mod app_overlay;

#[path = "app_dialogs.rs"]
mod app_dialogs;

#[path = "app_nmk.rs"]
mod app_nmk;
use gsdv_core::workspace::nmk_field as app_nmk_terminal;

#[path = "app_panel.rs"]
mod app_panel;

use shared::document as app_document;

#[path = "app_events.rs"]
mod app_events;

#[path = "app_commands.rs"]
mod app_commands;

mod app_extra_tools {
    use super::*;
    pub(super) use gsdv_core::workspace::extra_tools::*;
    pub(super) use shared::extra_tools::*;
}
use app_extra_tools::*;

#[path = "app_agent.rs"]
mod app_agent;

use app_chrome::*;
use gsdv_core::workspace::agent_slots as app_chrome;

use app_fonts::*;
use gsdv_core::workspace::fonts as app_fonts;

use app_helpers::*;
use gsdv_core::workspace::model::helpers as app_helpers;

use gsdv_core::workspace::markdown_outline as app_markdown;

#[path = "app_local_image.rs"]
mod app_local_image;

use app_markdown::*;
use gsdv_core::workspace::chart_watch;

use shared::notifications as app_notifications;

use shared::pomodoro as app_pomodoro;

#[path = "app_remote_server.rs"]
mod app_remote_server;

use shared::spotlight as app_spotlight;

#[path = "app_terminal_ui.rs"]
mod app_terminal_ui;

#[path = "app_router.rs"]
mod app_router;

#[path = "app_workspace.rs"]
mod app_workspace;

use shared::store as app_store;

#[path = "app_tasks.rs"]
mod app_tasks;

mod app_workflow {
    use super::*;
    pub(super) use gsdv_core::workspace::model::workflow::*;
    pub(super) use shared::workflow::*;
}

#[path = "tui.rs"]
mod tui_runtime;

#[allow(unused_imports)]
pub use tui_runtime::run_tui;

struct WorkspaceApp {
    common: shared::WorkspaceState<Self>,

    /// 每个 workspace 的 outline 是否只显示收藏项。
    outline_favorites_only: Vec<bool>,

    /// 上次把 Markdown diff 上下文粘贴给 Agent 的 Unix 毫秒时间。
    markdown_diff_paste_since_ms: u128,

    /// Whether spotlight keeps only its compact Agent selector strip visible.
    spotlight_sidebar_collapsed: bool,

    /// Whether F11 hides navigation chrome and keeps only center content plus bottom bar.
    app_fullscreen: bool,

    /// 需要重建 Markdown 派生缓存的 workspace。
    pending_markdown_reparse: BTreeSet<usize>,
    /// 需要折叠 Markdown 本地 outline 的 workspace。
    pending_markdown_outline_collapse: BTreeSet<usize>,
    /// IME fallback 输入是否请求了下一次 UI pass。
    pending_input_repaint: bool,

    /// 本帧 uiloop 帧闸门的等待时间（帧时间诊断用）。
    last_paint_gate_wait: Duration,

    /// 可选截图请求文件是否正在后台读取。
    screenshot_request_read_in_flight: bool,

    /// 等预览图表画好再截的调试截图（`preview` / `preview-scroll:`）：截图来源与最晚截止时间。
    pending_debug_capture: Option<(&'static str, Instant)>,

    /// app 主动 repaint 的无锁 FPS 控制器。
    repaint_controller: repaint_gate::RepaintController,

    suppress_editor_input: bool,

    /// 唯一渲染状态事件发送端，后台结果和外部信号都必须投递到这里。
    app_event_tx: AppEventSender,
    /// ```chart 块引用的外部文件（`file=`、fetch 数据）：改动后经 `ChartFilesChanged` 刷新。
    chart_file_watch: chart_watch::ChartFileWatch,
    /// 唯一 AppEvent 队列的消费端与定时器（uiloop）。
    ///
    /// 消费时临时取出，避免和 `&mut self` 的事件处理冲突；只在 UI 线程访问。
    event_loop: Option<uiloop::Runtime<AppEvent>>,

    global_outline_favorites: BTreeSet<PathBuf>,

    font_settings: FontSettings,
    system_fonts: Vec<SystemFontEntry>,
    /// Prepared filter for the default primary font picker.
    default_font_filter: FontPickerFilter,
    /// Prepared filter for the default fallback font picker.
    default_fallback_font_filter: FontPickerFilter,
    /// Prepared filter for the agent primary font picker.
    agent_font_filter: FontPickerFilter,
    /// Prepared filter for the agent fallback font picker.
    agent_fallback_font_filter: FontPickerFilter,
    /// Prepared filter for the terminal primary font picker.
    terminal_font_filter: FontPickerFilter,
    /// Prepared filter for the terminal fallback font picker.
    terminal_fallback_font_filter: FontPickerFilter,
    /// Prepared filter for the editor primary font picker.
    editor_font_filter: FontPickerFilter,
    /// Prepared filter for the editor fallback font picker.
    editor_fallback_font_filter: FontPickerFilter,

    suppress_default_agent_input: bool,
}

struct NativePomodoro {
    clock: shared::PomodoroState,
}
impl std::ops::Deref for NativePomodoro {
    type Target = shared::PomodoroState;
    fn deref(&self) -> &Self::Target {
        &self.clock
    }
}
impl std::ops::DerefMut for NativePomodoro {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.clock
    }
}
impl NativePomodoro {
    /// 为新的 app 会话创建非持久番茄钟状态。
    fn new(now: Instant) -> Self {
        Self {
            clock: shared::PomodoroState {
                phase: PomodoroPhase::Working,
                phase_started_at: now,
                last_animation_at: now,
                rest_quiet_animation_started_at: now,
                next_meow_at: now + POMODORO_MEOW_INTERVAL,
            },
        }
    }
}
impl shared::PomodoroClock for NativePomodoro {
    /// 休息结束或菜单手动触发后进入工作阶段。
    fn start_working(&mut self, now: Instant) {
        self.phase = PomodoroPhase::Working;
        self.phase_started_at = now;
        self.last_animation_at = now;
        self.rest_quiet_animation_started_at = now;
    }

    /// 休息期间检测到输入后进入等待安静阶段。
    fn wait_for_rest_quiet(&mut self, now: Instant) {
        let previous_phase = self.phase;
        let already_resting = matches!(
            previous_phase,
            PomodoroPhase::WaitingForRestQuiet | PomodoroPhase::Resting
        );
        self.phase = PomodoroPhase::WaitingForRestQuiet;
        self.phase_started_at = now;
        if !already_resting {
            self.last_animation_at = now;
            self.rest_quiet_animation_started_at = now;
        } else if previous_phase == PomodoroPhase::Resting {
            self.rest_quiet_animation_started_at = now;
        }
    }

    /// 开始回到工作前的短退场动画。
    fn start_returning_to_work(&mut self, now: Instant) {
        self.phase = PomodoroPhase::ReturningToWork;
        self.phase_started_at = now;
        self.last_animation_at = now;
        self.rest_quiet_animation_started_at = now;
    }
}

impl WorkspaceApp {
    /// 把 GUI 或 TUI 前端接入同一套后台服务生命周期。
    ///
    /// 适用场景：前端 Context 创建后。示例：TUI 启动 -> Web listener 可用。
    fn attach_frontend_runtime(&mut self, ctx: &FrontendWake) {
        self.common.app_repaint_ctx = Some(ctx.clone());
        let terminal_ctx = ctx.clone();
        let repaint = self.repaint_controller.clone();
        self.common.workspace.terminal_wake =
            Some(Arc::new(move || repaint.request_repaint(&terminal_ctx)));

        let chart_ctx = ctx.clone();
        let repaint = self.repaint_controller.clone();
        self.chart_file_watch
            .set_wake(move || repaint.request_repaint(&chart_ctx));
        self.set_fs_watch_repaint_context(ctx.clone());
        self.spawn_external_hook_server(ctx.clone());
        for index in 0..self.common.workspace.workspaces.len() {
            self.restore_nmk_mode(index);
        }
        self.restart_remote_server(ctx, false);
    }

    fn new_with_font_settings(
        mut value: InitialGuiData,
        agent_launch: AgentLaunchConfig,
        mut font_settings: FontSettings,
        system_fonts: Vec<SystemFontEntry>,
    ) -> Self {
        normalize_font_settings(&mut font_settings, &system_fonts);
        for workspace in &mut value.workspaces {
            if workspace.center_mode == CenterMode::Terminal {
                workspace.center_mode = CenterMode::Agent;
            }
            if workspace.previous_center_mode == CenterMode::Terminal {
                workspace.previous_center_mode = CenterMode::Agent;
            }
        }

        let outline_favorites_only = (0..value.workspaces.len()).map(|_| false).collect();

        let background_runtime = Arc::new(build_background_runtime());
        if !cfg!(test) {
            // Log and NMK journal lines queued since startup are written from here on.
            crate::workspace::file_sink::start(background_runtime.handle());
        }
        let event_loop = uiloop::Runtime::<AppEvent>::new(uiloop::Config::default());
        let repaint_controller = repaint_gate::RepaintController;
        let app_event_tx = event_loop.sender();
        let workspace_events = shared::AppEventSender(Arc::new({
            let tx = app_event_tx.clone();
            move |event| tx.send(AppEvent::Workspace(event))
        }));
        let mut app = Self {
            outline_favorites_only,

            markdown_diff_paste_since_ms: u128::from(current_unix_millis()),

            spotlight_sidebar_collapsed: false,

            app_fullscreen: false,

            pending_markdown_reparse: BTreeSet::new(),
            pending_markdown_outline_collapse: BTreeSet::new(),
            pending_input_repaint: false,

            last_paint_gate_wait: Duration::ZERO,

            screenshot_request_read_in_flight: false,

            pending_debug_capture: None,

            repaint_controller,

            suppress_editor_input: false,

            chart_file_watch: chart_watch::ChartFileWatch::new(background_runtime.clone(), {
                let events = app_event_tx.clone();
                move |owner, ids| {
                    let _ = events.send(AppEvent::ChartFilesChanged { owner, ids });
                }
            }),
            app_event_tx: app_event_tx.clone(),
            event_loop: Some(event_loop),

            global_outline_favorites: data::load_global_outline_favorites(),

            font_settings,
            system_fonts,
            default_font_filter: FontPickerFilter::default(),
            default_fallback_font_filter: FontPickerFilter::default(),
            agent_font_filter: FontPickerFilter::default(),
            agent_fallback_font_filter: FontPickerFilter::default(),
            terminal_font_filter: FontPickerFilter::default(),
            terminal_fallback_font_filter: FontPickerFilter::default(),
            editor_font_filter: FontPickerFilter::default(),
            editor_fallback_font_filter: FontPickerFilter::default(),

            suppress_default_agent_input: false,
            common: shared::WorkspaceState::new(
                value,
                agent_launch,
                theme::current_mode(),
                background_runtime,
                workspace_events,
                NativePomodoro::new(Instant::now()),
                false,
            ),
        };
        app.sync_fs_watches();
        app.initialize_spotlight_stopped_order();
        app
    }
}

/// 影响当前界面状态或触发界面状态更新任务的唯一 app 事件类型。
///
/// 只能表示“UI 状态如何变化”或“需要派发哪类后台工作”。
/// 非渲染业务副作用不要塞进这里；例如 store 持久化只标 dirty，
/// 由独立 writer 合并处理。
enum AppEvent {
    /// Event for the shared workspace controller.
    Workspace(WorkspaceEvent),
    /// Coalesced terminal wake, e.g. PTY damage.
    FrontendWake,

    /// TUI 前端的终端输入（键盘、鼠标、粘贴、尺寸变化）。
    ///
    /// 由 TUI 输入监听线程投递，TUI 事件循环在交给 `handle_app_event` 之前自己消费；
    /// GUI 不会产生这个事件。
    TuiInput(crossterm::event::Event),
    /// TUI 可见 terminal 有新输出（合并通知，处理时 reset）。GUI 不会产生。
    TuiTerminalOutput,
    /// TUI Markdown 预览的 chart 块在后台构建完成。由 TUI 循环消费；GUI 不会产生。
    TuiChartBuilt(tui_runtime::TuiChartBuilt),
    /// TUI 预览 / 面板 md 块里的 mermaid 图在后台排好。
    TuiDiagramBuilt(tui_runtime::TuiDiagramBuilt),
    /// A directory listing or creation finished off the TUI event loop.
    TuiDirectory(tui_runtime::TuiDirectoryEvent),
    /// chart 块引用的外部文件（`file=` spec、fetch 数据）变了（[`chart_watch`] 轮询）：重建这些块。
    /// `Tui` 归属由 TUI 循环消费。
    ChartFilesChanged {
        owner: chart_watch::ChartWatchOwner,
        ids: Vec<u64>,
    },

    /// 单个 workspace 的 Markdown 文件加载和解析完成。
    DocumentLoaded {
        index: usize,
        path: PathBuf,
        absolute: PathBuf,
        markdown_outline_collapsed: bool,
        result: Result<LoadedDocument, String>,
    },

    /// TUI 输入解析后的业务动作。
    TuiAction(tui_runtime::TuiAppAction),
}

#[derive(Debug)]
struct LoadedDocument {
    /// File text read from disk.
    text: String,
    /// Heading outline parsed off the UI thread.
    outline_entries: Vec<MarkdownOutlineEntry>,
}

impl WorkspaceApp {
    /// 调度业务 deadline 唤醒，最终 repaint 仍由无参 FPS 闸门消费。
    fn schedule_timed_update(&self, ctx: &FrontendWake, duration: Duration) {
        // TuiLoop::batch_end registers this deadline with uiloop.
    }
}

use gsdv_core::workspace::workflow_paths as app_shell_ui;

/// One coalesced wake for a terminal batch, e.g. ten PTY damage signals -> one wake.
#[derive(Clone)]
pub(crate) struct FrontendWake {
    /// Coalesced terminal redraw signal.
    wake: uiloop::Coalescer<AppEvent>,
    /// Runs native clipboard calls outside the event drain.
    runtime: tokio::runtime::Handle,
    /// Shared ownership keeps the selection alive between reads on X11.
    clipboard: Arc<tokio::sync::Mutex<Option<arboard::Clipboard>>>,
}

impl FrontendWake {
    /// Attach to the workspace queue, e.g. repeated PTY damage → one wake.
    fn new(wake: uiloop::Coalescer<AppEvent>, runtime: tokio::runtime::Handle) -> Self {
        Self {
            wake,
            runtime,
            clipboard: Default::default(),
        }
    }
    /// Re-arm the signal when the loop consumes its event.
    pub(crate) fn reset(&self) {
        self.wake.reset();
    }
    /// Wake the terminal once for a pending batch.
    pub(crate) fn request_repaint(&self) {
        self.wake.trigger();
    }
    /// Queue a system clipboard update, e.g. copy session → session id.
    pub(crate) fn copy_text(&self, text: String) {
        let clipboard = self.clipboard.clone();
        self.runtime.spawn_blocking(move || {
            let mut owner = clipboard.blocking_lock();
            if owner.is_none() {
                *owner = arboard::Clipboard::new().ok();
            }
            if let Some(clipboard) = owner.as_mut() {
                let _ = clipboard.set_text(text);
            }
        });
    }
}

impl std::ops::Deref for WorkspaceApp {
    type Target = shared::WorkspaceState<Self>;
    fn deref(&self) -> &Self::Target {
        &self.common
    }
}
impl std::ops::DerefMut for WorkspaceApp {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.common
    }
}

impl From<InitialGuiData> for WorkspaceApp {
    fn from(value: InitialGuiData) -> Self {
        Self::new(value, AgentLaunchConfig::default())
    }
}
impl WorkspaceApp {
    fn new(value: InitialGuiData, agent_launch: AgentLaunchConfig) -> Self {
        Self::new_with_font_settings(
            value,
            agent_launch,
            data::load_font_settings(),
            scan_system_fonts(),
        )
    }
    /// Send a native or workspace command to the same event drain.
    fn queue_app_event(&self, event: AppEvent) {
        gsdv_core::perf_log::count("app.queue_event");
        let _ = self.app_event_tx.send(event);
    }
}
impl WorkspaceHost for WorkspaceApp {
    type Context = FrontendWake;
    type Page = Option<tui_runtime::TuiMainView>;
    type Overlay = Box<tui_runtime::TuiOverlay>;
    type Document = ();
    type Images = local_image::LocalImageStore;
    type Texture = ();
    type Pomodoro = NativePomodoro;
    fn handle_live_panel_command(
        &mut self,
        id: uiloop::OverlayId,
        command: gsdv_core::panel::host::PanelUiCommand,
    ) {
        let top = if self.common.router.current().page.is_some() {
            self.tui_input_layer()
        } else {
            self.top_input_layer()
        };
        if top == Some((id, LayerKind::LivePanel)) {
            self.handle_panel_event(crate::workspace::panel::host::PanelAppEvent::Ui(command));
        }
    }
    fn apply_theme(&self, ctx: &FrontendWake, mode: theme::ThemeMode) {
        theme::set_mode(ctx, mode);
    }
    fn wake(&self, ctx: &FrontendWake) -> shared::FrontendWake {
        let window = ctx.clone();
        let clipboard = ctx.clone();
        let repaint = self.repaint_controller.clone();
        shared::FrontendWake {
            repaint: Arc::new(move || repaint.request_repaint(&window)),
            copy: Arc::new(move |text| clipboard.copy_text(text)),
        }
    }
    fn apply_local_image_loaded(
        &mut self,
        ctx: &FrontendWake,
        path: PathBuf,
        result: Result<local_image::DecodedLocalImage, String>,
    ) {
        self.apply_local_image_loaded(ctx, path, result)
    }
    fn apply_nmk_presentation(&mut self, ctx: &FrontendWake, event: Presentation) {
        self.apply_nmk_presentation(ctx, event)
    }
    fn apply_workspace_add_result(
        &mut self,
        ctx: &FrontendWake,
        result: Result<WorkspaceAddTaskResult, String>,
    ) {
        self.apply_workspace_add_result(ctx, result)
    }
    fn apply_workspace_close_sidecar_result(
        &mut self,
        _ctx: &FrontendWake,
        index: usize,
        workspace_path: PathBuf,
        result: Result<(), String>,
    ) {
        self.apply_workspace_close_sidecar_result(_ctx, index, workspace_path, result)
    }
    fn close_overlay(&mut self, id: uiloop::OverlayId) {
        self.close_overlay(id)
    }
    fn enter_nmk_workspace(&mut self) {
        self.enter_nmk_workspace()
    }
    fn handle_remote_agent_image(
        &mut self,
        ctx: &FrontendWake,
        input: RemoteAgentImage,
    ) -> RemoteApiResult {
        self.handle_remote_agent_image(ctx, input)
    }
    fn next_live_panel_tick_delay(&self) -> Option<Duration> {
        self.next_live_panel_tick_delay()
    }
    fn nmk_view_visible(&self) -> bool {
        self.nmk_view_visible()
    }
    fn open_helix_drawer_for_active_workspace(&mut self) {
        self.open_helix_drawer_for_active_workspace()
    }
    fn process_pending_settings_side_effects(&mut self, ctx: &FrontendWake) {
        self.process_pending_settings_side_effects(ctx)
    }
    fn remembered_workspace_route(&self, index: usize) -> AppRoute {
        self.remembered_workspace_route(index)
    }
    fn remote_clipboard(&self, ctx: &FrontendWake) -> RemoteClipboard {
        self.remote_clipboard(ctx)
    }
    fn reset_workspace_runtime_for_directory_change(&mut self, index: usize) {
        self.reset_workspace_runtime_for_directory_change(index)
    }
    fn schedule_timed_update(&self, ctx: &FrontendWake, duration: Duration) {
        self.schedule_timed_update(ctx, duration)
    }
    fn spawn_document_load_task(
        &self,
        index: usize,
        path: PathBuf,
        absolute: PathBuf,
        markdown_outline_collapsed: bool,
    ) {
        self.spawn_document_load_task(index, path, absolute, markdown_outline_collapsed)
    }
    fn stop_agent_slot(&mut self, index: usize, slot: AgentSlotId) {
        self.stop_agent_slot(index, slot)
    }
    fn sync_live_panel_overlay(&mut self) {
        self.sync_live_panel_overlay()
    }
}
