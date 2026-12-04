use crate::BranchInfo;
use crate::gui::agent::{AgentKind, AgentLaunchConfig};
use crate::gui::data::{
    self, AppLanguage, CenterMode, FontSettings, InitialGuiData, NetworkSettings, OutlineNode,
    RemoteServerSettings, ReviewerMode, Route, RuntimeSettings, WorkspaceActivity,
    WorkspaceViewData,
};
use crate::gui::hook;
use crate::gui::i18n;
use crate::gui::local_image;
use crate::gui::markdown_chart;
use crate::gui::markdown_diagram;
use crate::gui::markdown_preview;
#[cfg(test)]
use crate::gui::outline::tree_row_content_width_from_label_width;
use crate::gui::outline::{
    OutlineAction, TreeRowMarker, collapse_outline_to_first_level, compact_tree_row,
    outline_path_is_global, recent_markdown_outline_dialog_content, recent_markdown_outline_nodes,
    render_favorite_outline_node, render_outline_node, toggle_path_in_set,
};
use crate::gui::repaint_gate;
use crate::gui::reviewer_adapter::{ReviewerAdapter, ReviewerBranchTarget};
use crate::gui::session_stream::{SessionStreamDescriptor, SessionStreamHub, SessionStreamMessage};
use crate::gui::terminal_host::{
    AgentProcessExit, GuiTerminalHost, HelixLaunchSpec, TerminalFileLineClick, TerminalHost,
    TerminalInputShortcutScope, TerminalOutputClick, TerminalRemoteKey, TerminalRemoteOutputSource,
    TerminalRemoteOutputState, TerminalRemoteSnapshot, TerminalRemoteUpdate, TerminalRuntimeEvent,
    TerminalRuntimeEventKind, TerminalRuntimeEventSink, TerminalSessionMetadata,
    TerminalSessionSource, TerminalSurfaceKind, TerminalWorkspaceMetadata,
    agent_input_bytes_from_events_with_kitty_protocol, classify_terminal_output_path_click,
    classify_tui_terminal_output_path_click, terminal_agent_input_submit_bytes,
};
use crate::gui::theme;
use crate::gui::workflow::{
    WorkflowAgentBinding, WorkflowMutationRequest, WorkflowProjectNode, WorkflowSaveRequest,
    WorkflowSaveSuccess, WorkflowSelectionTarget, WorkflowStepEditor, WorkflowStepNode,
    WorkflowTaskEditor, WorkflowTaskNode, WorkflowTree, path_is_workflow_spec_path,
    workflow_project_state_key, workflow_project_state_key_from_path, workflow_projects,
    workflow_projects_for_display, workflow_root_missing_error, workflow_step_editor_from_node,
    workflow_steps_for_display, workflow_task_editor_from_node, workflow_tasks,
    workflow_tasks_for_display, workflow_trees, workflow_trees_for_display,
};
use crate::reviewer::app::{GuiReviewerRowTone, ReviewerGitDataResult};
use eframe::egui::text_edit::{TextEditOutput, TextEditState};
use eframe::egui::{
    self, Align, Align2, Button, CentralPanel, Color32, CornerRadius, Frame, Layout, Margin, Panel,
    Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2,
};
use egui_extras::{Size, StripBuilder};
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
use app_overlay::{AppLayer, LayerKind, ScopedLayer};

#[path = "app_dialogs.rs"]
mod app_dialogs;

#[path = "app_nmk.rs"]
mod app_nmk;
#[path = "app_nmk_audit.rs"]
mod app_nmk_audit;
#[path = "app_nmk_dispatch.rs"]
mod app_nmk_dispatch;
#[path = "app_nmk_draft.rs"]
pub(super) mod app_nmk_draft;
#[path = "app_nmk_guard.rs"]
mod app_nmk_guard;
#[path = "app_nmk_lane.rs"]
mod app_nmk_lane;
#[path = "app_nmk_mailbox.rs"]
mod app_nmk_mailbox;
#[path = "app_nmk_migrate.rs"]
mod app_nmk_migrate;
#[path = "app_nmk_profile.rs"]
mod app_nmk_profile;
#[path = "app_nmk_queue.rs"]
mod app_nmk_queue;
#[path = "app_nmk_result.rs"]
mod app_nmk_result;
#[path = "app_nmk_spec.rs"]
mod app_nmk_spec;
#[path = "app_nmk_terminal_ui.rs"]
mod app_nmk_terminal;
#[path = "app_nmk_worktree.rs"]
mod app_nmk_worktree;

#[path = "app_panel.rs"]
mod app_panel;

#[path = "app_live_panel.rs"]
mod app_live_panel;

#[path = "app_document.rs"]
mod app_document;

#[path = "app_events.rs"]
mod app_events;

#[path = "app_commands.rs"]
mod app_commands;

#[path = "app_extra_tools.rs"]
mod app_extra_tools;
use app_extra_tools::*;

#[path = "app_agent.rs"]
mod app_agent;

#[path = "app_chrome.rs"]
mod app_chrome;
use app_chrome::*;

#[path = "app_fonts.rs"]
mod app_fonts;
use app_fonts::*;

#[path = "app_fs.rs"]
mod app_fs;

#[path = "app_helpers.rs"]
mod app_helpers;
use app_helpers::*;

#[path = "app_input.rs"]
mod app_input;
use app_input::{process_input_runtime_request, read_base_route_command_for_input};
#[path = "app_markdown.rs"]
mod app_markdown;

#[path = "app_local_image.rs"]
mod app_local_image;

#[path = "app_markdown_chart.rs"]
mod app_markdown_chart;

#[path = "chart_watch.rs"]
mod chart_watch;
use app_markdown::*;

#[path = "app_notifications.rs"]
mod app_notifications;

#[path = "app_pomodoro.rs"]
mod app_pomodoro;

#[path = "app_reviewer_ui.rs"]
mod app_reviewer_ui;
use app_reviewer_ui::{ReviewerDiffCopyKind, apply_reviewer_diff_selection_override};

#[path = "app_reviewer_state.rs"]
mod app_reviewer_state;

#[path = "app_remote_server.rs"]
mod app_remote_server;

#[path = "app_shell_ui.rs"]
mod app_shell_ui;

#[path = "app_spotlight.rs"]
mod app_spotlight;

#[path = "app_screenshot.rs"]
mod app_screenshot;

#[path = "app_terminal_ui.rs"]
mod app_terminal_ui;

#[path = "app_router.rs"]
mod app_router;
use app_router::AppRoute;

#[path = "app_workspace.rs"]
mod app_workspace;

#[path = "app_store.rs"]
mod app_store;

#[path = "app_tasks.rs"]
mod app_tasks;

#[path = "app_workflow.rs"]
mod app_workflow;

#[path = "app_workflow_columns.rs"]
mod app_workflow_columns;

#[cfg(test)]
use app_input::{agent_tab_own_shortcut_pressed, read_reviewer_command, read_ui_command};

const SCREENSHOT_REQUEST_FILE: &str = "capture.request";
const WORKSPACE_RAIL_WIDTH: f32 = 152.0;
const COMPACT_WORKSPACE_RAIL_WIDTH: f32 = 36.0;
/// Outline 折叠后与 Agent col 相同的恢复条宽度。
const COLLAPSED_OUTLINE_WIDTH: f32 = 28.0;
const RAIL_EDGE_INSET: f32 = 2.0;
const BOTTOM_BAR_HEIGHT: f32 = 22.0;
const AGENT_THEME_RESTART_DELAY: Duration = Duration::from_millis(900);
const SCREENSHOT_REQUEST_POLL_INTERVAL: Duration = Duration::from_millis(250);
const FS_WATCH_DEBOUNCE: Duration = Duration::from_millis(250);
const EXTRA_TOOLS_SCAN_INTERVAL: Duration = Duration::from_secs(5);
const WORKSPACE_STORE_SAVE_DEBOUNCE: Duration = Duration::from_millis(120);
const WORKSPACE_STORE_RETRY_DELAY: Duration = Duration::from_secs(2);
const AGENT_INPUT_TRANSLATION_IDLE_DEBOUNCE: Duration = Duration::from_millis(500);
const AGENT_BUSY_AUTO_GO_INPUT: &[u8] = b"go\r";
const AGENT_QUICK_REPLIES: [&str; 9] = [
    "ok",
    "next",
    "go",
    "hi?",
    "showMeCode",
    "showMeFiles-Lines",
    "WDYT?",
    "markItDone",
    "markItDoneAndNext",
];
const MARKDOWN_OUTLINE_WIDTH_FRACTION: f32 = 0.20;
const MARKDOWN_OUTLINE_SCROLL_TOP_PADDING: f32 = 48.0;
const NOTIFICATION_MAX_LINES: usize = 2000;
const RECENT_MARKDOWN_LIMIT: usize = 200;
const MARKDOWN_DIFF_HISTORY_LIMIT: usize = 2000;
const MARKDOWN_NAME_SUGGESTIONS: &[&str] = &["AGENTS.md", "README.md", "PLAN.md", "TODO.md"];
const APP_NAME: &str = "gsdv";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const APP_COPYRIGHT: &str = "Copyright 2026 gsdv contributors.";
const APP_DESCRIPTION: &str = "Single-process egui workspace for Markdown projects, reviewer data, embedded agents, and terminal surfaces.";
const SCREENSHOT_REQUEST_POLL_ENV: &str = "GSDV_SCREENSHOT_REQUEST_POLL";
const POMODORO_CAT_SIZE: Vec2 = Vec2::new(220.0, 220.0);
const POMODORO_MEOW_INTERVAL: Duration = Duration::from_millis(1450);
const POMODORO_ANIMATION_FRAME: Duration = Duration::from_millis(33);
const POMODORO_RETURN_TO_WORK_DURATION: Duration = Duration::from_millis(3_000);
const POMODORO_RETURN_QUESTION_RAMP: Duration = Duration::from_millis(1_200);
const POMODORO_RETURN_QUESTION_COUNT: usize = 5;
const POMODORO_REST_QUIET_DURATION: Duration = Duration::from_secs(10);
const POMODORO_REST_QUIET_QUESTION_COUNT: usize = 5;
const POMODORO_PEEK_ORBIT_TEXT: &str = "差不多到时间咯";
const POMODORO_GRAVITY_LENS_RADIUS: f32 = 260.0;
const WORKSPACE_WATCH_IGNORED_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".jj",
    ".gsdv",
    ".idea",
    ".vscode",
    ".direnv",
    ".cache",
    ".pnpm-store",
    ".yarn",
    ".npm",
    ".next",
    ".nx",
    ".nuxt",
    ".svelte-kit",
    ".parcel-cache",
    ".turbo",
    ".terraform",
    ".terraform.d",
    ".serverless",
    ".aws-sam",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    ".venv",
    "venv",
    "vendor",
    "dist",
    "build",
    "coverage",
    "target",
    "node_modules",
];

pub fn run() -> eframe::Result<()> {
    crate::gui::frame_stats::mark_process_start();
    configure_platform_about_metadata();
    let mut agent_launch = AgentLaunchConfig::from_env_args();
    if !agent_launch.kind_explicit {
        agent_launch.kind = data::load_default_agent_kind().unwrap_or_else(|| {
            let agent_kind = default_agent_kind_from_available_commands();
            data::save_default_agent_kind(agent_kind);
            agent_kind
        });
    }
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: crate::gui::gpu::wgpu_options(),
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1560.0, 980.0])
            .with_min_inner_size([1280.0, 800.0])
            .with_title("gsdv")
            .with_icon(app_icon_data()),
        ..Default::default()
    };

    let result = eframe::run_native(
        "gsdv",
        options,
        Box::new(|cc| {
            let system_fonts = scan_system_fonts();
            let mut font_settings = if data::has_saved_font_settings() {
                data::load_font_settings()
            } else {
                let font_settings = initial_font_settings(&system_fonts);
                data::save_font_settings(&font_settings);
                font_settings
            };
            if normalize_font_settings(&mut font_settings, &system_fonts) {
                data::save_font_settings(&font_settings);
            }
            theme::configure(&cc.egui_ctx);
            if let Some(theme_mode) = data::load_theme_mode() {
                theme::set_mode(&cc.egui_ctx, theme_mode);
            }
            let data = data::load_initial_gui_data(agent_launch.kind);
            apply_runtime_fonts(&cc.egui_ctx, &font_settings);
            let mut app =
                GsdvGuiApp::new_with_font_settings(data, agent_launch, font_settings, system_fonts);
            i18n::apply_component_locale(&cc.egui_ctx, app.app_language);
            app.attach_frontend_runtime(&cc.egui_ctx);
            app.start_chart_gpu(cc.wgpu_render_state.as_ref());
            Ok(Box::new(app))
        }),
    );
    if let Err(eframe::Error::Wgpu(error)) = &result {
        crate::gui::gpu::report_startup_failure(&error.to_string());
    }
    result
}

#[path = "tui.rs"]
mod tui_runtime;

pub use tui_runtime::run_tui;

#[cfg(target_os = "macos")]
fn configure_platform_about_metadata() {
    macos_about::configure();
}

#[cfg(not(target_os = "macos"))]
fn configure_platform_about_metadata() {}

fn app_icon_data() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../assets/gsdv-icon.png"))
        .expect("embedded gsdv app icon must be a valid PNG")
}

/// AppEvent 唯一队列的发送端。
type AppEventSender = uiloop::Sender<AppEvent>;

/// Builds the app-owned async runtime for non-render work.
fn build_background_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("gsdv-bg")
        .build()
        .expect("background runtime must start")
}

/// 启动 input runtime，独立消费 egui 原生输入快照。
fn spawn_input_runtime(
    runtime_handle: tokio::runtime::Handle,
    app_event_tx: AppEventSender,
) -> tokio::sync::mpsc::UnboundedSender<InputRuntimeRequest> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<InputRuntimeRequest>();
    runtime_handle.spawn(async move {
        while let Some(request) = rx.recv().await {
            let repaint_ctx = request.repaint_ctx.clone();
            let repaint_controller = request.repaint_controller.clone();
            let events = process_input_runtime_request(request);
            if events.is_empty() {
                continue;
            }
            for event in events {
                let _ = app_event_tx.send(event);
            }
            repaint_controller.request_repaint(&repaint_ctx);
        }
    });
    tx
}

#[cfg(target_os = "macos")]
mod macos_about {
    use std::ffi::{CString, c_char, c_void};
    use std::ptr;

    use super::{APP_COPYRIGHT, APP_NAME, APP_VERSION};

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFBundleGetMainBundle() -> *const c_void;
        fn CFBundleGetInfoDictionary(bundle: *const c_void) -> *mut c_void;
        fn CFDictionarySetValue(dict: *mut c_void, key: *const c_void, value: *const c_void);
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            c_str: *const c_char,
            encoding: u32,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    pub fn configure() {
        // AppKit's standard About panel reads these keys from the main bundle.
        // When running outside a .app bundle, winit still creates the macOS menu,
        // so we patch the process bundle dictionary early enough for that panel.
        unsafe {
            let bundle = CFBundleGetMainBundle();
            if bundle.is_null() {
                return;
            }
            let info = CFBundleGetInfoDictionary(bundle);
            if info.is_null() {
                return;
            }

            set_bundle_string(info, "CFBundleName", APP_NAME);
            set_bundle_string(info, "CFBundleDisplayName", APP_NAME);
            set_bundle_string(info, "CFBundleShortVersionString", APP_VERSION);
            set_bundle_string(info, "CFBundleVersion", APP_VERSION);
            set_bundle_string(info, "NSHumanReadableCopyright", APP_COPYRIGHT);
        }
    }

    unsafe fn set_bundle_string(info: *mut c_void, key: &str, value: &str) {
        let Ok(key) = CString::new(key) else {
            return;
        };
        let Ok(value) = CString::new(value) else {
            return;
        };
        let key = unsafe {
            CFStringCreateWithCString(ptr::null(), key.as_ptr(), K_CF_STRING_ENCODING_UTF8)
        };
        let value = unsafe {
            CFStringCreateWithCString(ptr::null(), value.as_ptr(), K_CF_STRING_ENCODING_UTF8)
        };
        if !key.is_null() && !value.is_null() {
            unsafe { CFDictionarySetValue(info, key, value) };
        }
        if !key.is_null() {
            unsafe { CFRelease(key) };
        }
        if !value.is_null() {
            unsafe { CFRelease(value) };
        }
    }
}

/// 返回无显式配置时使用的 agent 类型。
fn default_agent_kind_from_available_commands() -> AgentKind {
    if !command_exists(AgentKind::Codex.command()) && command_exists(AgentKind::Claude.command()) {
        AgentKind::Claude
    } else {
        AgentKind::Codex
    }
}

/// 判断命令名是否能在当前 PATH 中解析到普通文件。
fn command_exists(command: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| dir.join(command).is_file())
}

/// 单个 Workflow Agent sidecar 的合并写入状态。
///
/// 适用场景：创建后 hook 立即补 session 时只允许顺序写盘。例：revision 1 写完再写 revision 2。
#[derive(Clone)]
struct WorkflowAgentSidecarSaveState {
    /// 当前 workspace 根路径快照。
    workspace_path: PathBuf,
    /// 最新一次请求对应的 Agent 内存快照。
    agents: Vec<data::SubagentViewData>,
    /// 最新快照代次。
    revision: u64,
    /// 该 sidecar 是否已有后台 writer 正在运行。
    in_flight: bool,
}

struct GsdvGuiApp {
    /// 当前完整页面与前进、后退历史。
    router: uiloop::Router<AppRoute>,
    /// Workspace-local graph and live sessions, keyed independently of tab order.
    nmk_views: BTreeMap<PathBuf, app_nmk::WorkspaceNodes>,
    /// A manager may call the local CLI immediately after receiving the startup audit.
    nmk_socket_ready: bool,
    /// Active overlay instances in opening order.
    overlays: uiloop::OverlayStack<ScopedLayer>,
    workspaces: Vec<WorkspaceViewData>,
    reviewer_adapters: Vec<Option<ReviewerAdapter>>,
    /// Reviewer adapter 暂时离开 UI 线程时保留的最后可绘制快照。
    reviewer_snapshots: Vec<Option<crate::reviewer::app::GuiReviewerSnapshot>>,
    reviewer_diff_scroll_targets: Vec<Option<usize>>,
    /// Reviewer diff 行的本地视觉选中覆盖。
    reviewer_diff_selected_rows: Vec<Option<usize>>,
    terminal_hosts: Vec<WorkspaceTerminalHosts>,
    /// 每个 workspace 最近通过 Agent 文件行打开过的 Helix 目标。
    recent_agent_helix_targets: Vec<Vec<RecentHelixTarget>>,
    /// Active agent terminal slot for each workspace.
    active_agent_slots: Vec<AgentSlotId>,
    /// 每个 workspace 的 Agent Busy 无输出守护状态。
    agent_busy_watchdogs: Vec<BTreeMap<AgentSlotId, AgentBusyWatchdogState>>,
    pending_agent_theme_restarts: Vec<Option<Instant>>,
    documents: Vec<DocumentState>,
    /// GUI/TUI 共用的本地图片解码与纹理缓存。
    local_images: local_image::LocalImageStore,
    /// Live Panel：每个 workspace 的面板与生产者连接（运行时状态，不持久化）。
    panels: crate::gui::panel::host::PanelHost,
    /// Modal fallback for each requested split layout at the current window size.
    panel_modal_fit: app_panel::PanelModalFit,
    /// GUI 面板派生状态（图表、md 解析、log 排版缓存）。
    live_panel_view: crate::gui::live_panel::LivePanelView,
    /// md 文件监听任务的停止标记：(workspace, panel, file) -> stop。
    panel_file_watches: BTreeMap<(PathBuf, String, PathBuf), Arc<AtomicBool>>,
    /// 复用 AddSubagent 面板时暂存的 Workflow Agent 创建目标。
    pending_workflow_agent_binding: Option<(usize, WorkflowAgentBinding)>,
    /// 按 workspace 与 sidecar 合并的 Workflow Agent 后台写队列。
    workflow_agent_sidecar_saves: BTreeMap<(usize, PathBuf), WorkflowAgentSidecarSaveState>,
    /// 每个 workspace 最近一次绘制出的 outline tree 区域。
    outline_tree_rects: Vec<Option<Rect>>,
    /// 每个 workspace 的 outline 是否只显示收藏项。
    outline_favorites_only: Vec<bool>,
    /// 每个 workspace 的左侧面板当前 tab。
    outline_panel_tabs: Vec<OutlinePanelTab>,
    /// 每个 workspace 的 workflow tree 和片段编辑状态。
    workflow_states: Vec<WorkflowUiState>,
    /// 每个 workspace 最近一次 memo 保存错误，用于底栏提示。
    memo_save_errors: Vec<Option<String>>,
    /// 上次把 Markdown diff 上下文粘贴给 Agent 的 Unix 毫秒时间。
    markdown_diff_paste_since_ms: u128,
    /// Last successful translation eligible for Cmd/Alt+N replacement.
    last_agent_input_translation: Option<AgentInputTranslation>,
    /// Last painted active Agent terminal rectangle.
    active_agent_terminal_rect: Option<Rect>,
    /// Active auto-translation debounce state for the Agent input.
    agent_input_translation_watch: Option<AgentInputTranslationWatch>,
    /// Agent translation requests currently running in the background.
    agent_input_translation_in_flight: BTreeMap<(usize, AgentSlotId), uiloop::OverlayId>,
    /// Cached Codex client for quick Agent input translation.
    agent_input_translation_client: Option<AgentInputTranslationClientCache>,
    screenshot_sequence: u64,
    last_screenshot_path: Option<PathBuf>,
    theme_mode: theme::ThemeMode,
    rail_collapsed: bool,
    /// Whether the workspace rail only shows focused workspaces.
    focus_filter_enabled: bool,
    /// Stable Agent ids mapped to persisted spotlight priority levels 1 through 3.
    spotlight_agents: BTreeMap<String, u8>,
    /// Whether spotlight follows the first Agent whenever ordering changes.
    spotlight_rank_mode: bool,
    /// Runtime stop sequence used to keep earlier stopped Agents ahead of later ones.
    spotlight_stopped_order: BTreeMap<String, u64>,
    /// Next runtime stop sequence assigned to an Agent entering a stopped state.
    spotlight_next_stopped_order: u64,
    /// First sorted Agent observed by rank mode before the latest ordering change.
    spotlight_leader_agent_id: Option<String>,
    /// Whether spotlight keeps only its compact Agent selector strip visible.
    spotlight_sidebar_collapsed: bool,
    /// Theme restored when spotlight mode exits after forcing its dark surface.
    spotlight_return_theme: Option<theme::ThemeMode>,
    /// Whether F11 hides navigation chrome and keeps only center content plus bottom bar.
    app_fullscreen: bool,
    /// 用户设置的新 workspace 默认 agent。
    default_agent_kind: AgentKind,
    agent_launch: AgentLaunchConfig,
    /// Local Claude profile titles loaded before rendering. Example: `work.json` -> `work`.
    claude_provider_names: Vec<String>,
    fs_watcher: Arc<Mutex<FsWatcherService>>,
    fs_watch_dirty: FsWatchDirtyState,
    /// 上一次 UI pass 中 memo 文本变化的 workspace。
    pending_memo_saves: BTreeSet<usize>,
    /// 需要重建 Markdown 派生缓存的 workspace。
    pending_markdown_reparse: BTreeSet<usize>,
    /// 需要折叠 Markdown 本地 outline 的 workspace。
    pending_markdown_outline_collapse: BTreeSet<usize>,
    /// IME fallback 输入是否请求了下一次 UI pass。
    pending_input_repaint: bool,
    /// runtime settings 需要从事件阶段派发持久化。
    pending_runtime_settings_save: bool,
    /// 语言设置需要从事件阶段持久化。
    pending_language_settings_save: bool,
    /// font settings 需要从事件阶段应用并派发持久化。
    pending_font_settings_save: bool,
    /// network settings 需要从事件阶段派发持久化。
    pending_network_settings_save: bool,
    /// remote server 设置变化后需要从事件阶段重启 listener。
    pending_remote_server_restart: bool,
    /// 默认 agent 类型需要从事件阶段持久化。
    pending_default_agent_kind_save: bool,
    /// debug 截图请求文件轮询是否启用。
    screenshot_request_poll_enabled: bool,
    /// 帧时间诊断（`GSDV_FRAME_STATS`）。
    frame_stats: crate::gui::frame_stats::FrameStats,
    /// 本帧 uiloop 帧闸门的等待时间（帧时间诊断用）。
    last_paint_gate_wait: Duration,
    /// Current snapshots of recently closed paths, including changes not yet saved by the writer.
    pending_closed_nmk: BTreeMap<PathBuf, Arc<crate::gui::nmk_model::NmkState>>,
    /// workspace store 最近一次被业务标记为需要持久化的时间。
    workspace_store_dirty_at: Option<Instant>,
    /// 当前 workspace 写入任务；退出时按序等待它再保存最新 dirty 快照。
    workspace_store_writer: Option<tokio::task::JoinHandle<std::io::Result<()>>>,
    /// An asynchronous snapshot result has yet to reach the drain.
    workspace_store_save_pending: bool,
    /// Earliest retry after a failed snapshot, e.g. ENOSPC -> retry in two seconds.
    workspace_store_retry_at: Option<Instant>,
    /// Shared dispatch gate, e.g. a failed snapshot pauses all NMK peer delivery.
    workspace_store_paused: tokio::sync::watch::Sender<bool>,
    /// What the background NMK probe watches: workspaces for disk space.
    nmk_tick_watch: tokio::sync::watch::Sender<crate::gui::nmk_guard::TickWatch>,
    /// True while any NMK agent is busy; the guard holds `caffeinate` meanwhile.
    nmk_awake: tokio::sync::watch::Sender<bool>,
    /// 最近一次检查可选截图请求文件的时间。
    last_screenshot_request_poll: Instant,
    /// 可选截图请求文件是否正在后台读取。
    screenshot_request_read_in_flight: bool,
    /// 截图调试命令注入的 egui 输入（`pointer:` / `drag:` / `click:` / `zoom:`；每帧一批，
    /// 只在 `GSDV_SCREENSHOT_REQUEST_POLL` 开启时由 `capture.request` 产生）。
    debug_input: std::collections::VecDeque<Vec<egui::Event>>,
    /// 等预览图表画好再截的调试截图（`preview` / `preview-scroll:`）：截图来源与最晚截止时间。
    pending_debug_capture: Option<(&'static str, Instant)>,
    /// 最近一次完整 UI frame 完成绘制的时间。
    /// 当前 frame 之后是否还需要再绘制一个完整 frame。
    render_dirty: bool,
    /// app 当前是否正在构建完整 UI frame。
    rendering_frame: bool,
    /// 后台任务完成后用于唤醒 app 的最近 egui context。
    app_repaint_ctx: Option<egui::Context>,
    /// 图表 GPU 后端（pipeline 后台预编译完成后由 `AppEvent::ChartGpuReady` 设置；`None` = CPU 路径）。
    chart_gpu: Option<eguichart::gpu::ChartGpu>,
    /// app 主动 repaint 的无锁 FPS 控制器。
    repaint_controller: repaint_gate::RepaintController,
    /// 正在 UI 路径之外创建的 terminal host。
    pending_terminal_spawns: BTreeSet<TerminalSpawnKey>,
    /// 正在后台刷新 outline 的 workspace。
    outline_refreshes_in_flight: BTreeSet<usize>,
    /// 刷新期间再次收到 outline 请求的 workspace。
    pending_outline_refreshes: BTreeSet<usize>,
    /// 当前是否正在检查 `hx --version`。
    helix_binary_check_in_flight: bool,
    /// 等待 Helix binary 可用性结果的打开请求。
    pending_helix_open_request: Option<HelixOpenRequest>,
    /// render 或 input route 请求加载的 reviewer adapter。
    pending_reviewer_loads: BTreeSet<usize>,
    /// 当前正在后台构建的 reviewer adapter。
    reviewer_loads_in_flight: BTreeSet<usize>,
    /// 当前正在后台执行修改任务的 reviewer adapter。
    reviewer_adapter_tasks_in_flight: BTreeSet<usize>,
    /// 当前正在后台加载轻量 git 数据的 reviewer workspace。
    reviewer_git_data_in_flight: BTreeSet<usize>,
    /// git 数据加载中收到的后续请求，保存行数预算和是否追加历史。
    pending_reviewer_git_data_budget: BTreeMap<usize, (usize, bool)>,
    /// 等待当前修改任务完成的 reviewer adapter 后续任务。
    pending_reviewer_adapter_tasks:
        BTreeMap<usize, VecDeque<(ReviewerAdapterTask, ReviewerAdapterTaskEffect)>>,
    suppress_editor_input: bool,
    helix_binary_available: bool,
    reviewer_scripts: ReviewerScriptState,
    /// Agent 主界面的外置脚本工具状态。
    extra_tools: ExtraToolsState,
    notifications: NotificationCenter,
    /// 唯一渲染状态事件发送端，后台结果和外部信号都必须投递到这里。
    app_event_tx: AppEventSender,
    /// 执行不能跑在 egui update 中的后台工作。
    background_runtime: Arc<tokio::runtime::Runtime>,
    /// ```chart 块引用的外部文件（`file=`、fetch 数据）：改动后经 `ChartFilesChanged` 刷新。
    chart_file_watch: chart_watch::ChartFileWatch,
    /// 唯一 AppEvent 队列的消费端与定时器（uiloop）。
    ///
    /// 消费时临时取出，避免和 `&mut self` 的事件处理冲突；只在 UI 线程访问。
    event_loop: Option<uiloop::Runtime<AppEvent>>,
    /// egui 帧驱动：任何线程投递事件后经同一个闸门唤醒 egui（前端 Context 接入后生效）。
    ///
    /// TUI 接入的是无头 Context，唤醒是空操作，由 TUI 自己的循环阻塞等待事件。
    event_frames: uiloop::egui::EguiFrames,
    /// 原生 egui 输入快照发送端，交给 input runtime 独立解析。
    input_runtime_tx: tokio::sync::mpsc::UnboundedSender<InputRuntimeRequest>,
    notification_return_context: Option<NotificationReturnContext>,
    app_language: AppLanguage,
    global_outline_favorites: BTreeSet<PathBuf>,
    network_settings: NetworkSettings,
    runtime_settings: RuntimeSettings,
    network_settings_dialog_baseline: Option<NetworkSettings>,
    /// 当前 remote server listener 的配置代次。
    remote_server_generation: u64,
    /// 当前 remote server listener 后台任务。
    remote_server_task: Option<tokio::task::JoinHandle<()>>,
    /// settings 和 auth dialog 中显示的 Codex OAuth 状态。
    codex_auth: CodexAuthUiState,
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
    /// Global in-memory pomodoro state for the current app session.
    pomodoro: PomodoroState,
    /// Cached texture for the user-provided Hajimi pixel sprite.
    hajimi_texture: Option<egui::TextureHandle>,
    suppress_default_agent_input: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SystemFontEntry {
    /// 设置里展示的字体名称。
    name: String,
    /// 字体文件绝对路径。
    path: PathBuf,
    /// 字体文件大小，用来优先选择更轻量的自动 CJK 主字体。
    size_bytes: u64,
    /// 给筛选输入使用的小写搜索键。
    search_key: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct FontPickerFilter {
    /// User-entered filter text.
    text: String,
    /// Trimmed lowercase filter updated only when text changes.
    normalized: String,
}

#[derive(Debug, Clone)]
struct CodexAuthUiState {
    /// 已保存凭证里的展示信息。
    info: Option<crate::ai::CodexAuthInfo>,
    /// OAuth 后台流程是否还在等待回调或换 token。
    in_flight: bool,
    /// 当前授权 URL，供弹窗展示。
    auth_url: Option<String>,
    /// 最近一次授权错误。
    error: Option<String>,
    /// 最近一次后台流程开始时间。
    started_at: Option<Instant>,
}

impl CodexAuthUiState {
    /// 创建 settings 使用的 Codex OAuth 展示状态。
    fn new() -> Self {
        Self {
            info: crate::ai::load_cached_auth_info(),
            in_flight: false,
            auth_url: None,
            error: None,
            started_at: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// 当前窗口会话里的番茄钟生命周期。
enum PomodoroPhase {
    /// 工作计时正在进行。
    Working,
    /// 休息前仍有输入，等待用户连续安静。
    WaitingForRestQuiet,
    /// 休息计时正在进行，哈基米可以移动。
    Resting,
    /// 休息完成，哈基米等待任意输入后退场。
    ReadyToWork,
    /// 已看到用户输入，哈基米播放短退场动画。
    ReturningToWork,
}

#[derive(Debug, Clone)]
/// 休息时哈基米飘出的提示文本。
struct PomodoroMeow {
    /// 提示文本在 app 窗口里的生成位置。
    origin: egui::Pos2,
    /// 提示文本创建时间。
    created_at: Instant,
}

#[derive(Debug, Clone)]
/// 全局番茄钟的非持久计时和动画状态。
struct PomodoroState {
    /// 当前番茄钟阶段。
    phase: PomodoroPhase,
    /// 当前阶段开始时间。
    phase_started_at: Instant,
    /// 哈基米在窗口里的左上角位置。
    cat_pos: egui::Pos2,
    /// 哈基米弹跳移动时使用的速度。
    cat_velocity: Vec2,
    /// 上次动画时间，用于按真实帧间隔移动。
    last_animation_at: Instant,
    /// 冷静期问号动画的起始时间。
    rest_quiet_animation_started_at: Instant,
    /// 休息模式里飘出的提示文本。
    meows: Vec<PomodoroMeow>,
    /// 下一次飘出提示文本的时间。
    next_meow_at: Instant,
}

impl PomodoroState {
    /// 为新的 app 会话创建非持久番茄钟状态。
    fn new(now: Instant) -> Self {
        Self {
            phase: PomodoroPhase::Working,
            phase_started_at: now,
            cat_pos: egui::pos2(520.0, 240.0),
            cat_velocity: Vec2::new(118.0, 86.0),
            last_animation_at: now,
            rest_quiet_animation_started_at: now,
            meows: Vec::new(),
            next_meow_at: now + POMODORO_MEOW_INTERVAL,
        }
    }

    /// 休息结束或菜单手动触发后进入工作阶段。
    fn start_working(&mut self, now: Instant) {
        self.phase = PomodoroPhase::Working;
        self.phase_started_at = now;
        self.last_animation_at = now;
        self.rest_quiet_animation_started_at = now;
        self.meows.clear();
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
        self.meows.clear();
    }

    /// 连续安静后正式开始休息倒计时。
    fn start_resting(&mut self, now: Instant) {
        self.phase = PomodoroPhase::Resting;
        self.phase_started_at = now;
        self.last_animation_at = now;
        self.rest_quiet_animation_started_at = now;
        self.next_meow_at = now;
    }

    /// 标记休息已完成并等待用户输入。
    fn wait_for_work_input(&mut self, now: Instant) {
        self.phase = PomodoroPhase::ReadyToWork;
        self.phase_started_at = now;
        self.last_animation_at = now;
        self.rest_quiet_animation_started_at = now;
    }

    /// 开始回到工作前的短退场动画。
    fn start_returning_to_work(&mut self, now: Instant) {
        self.phase = PomodoroPhase::ReturningToWork;
        self.phase_started_at = now;
        self.last_animation_at = now;
        self.rest_quiet_animation_started_at = now;
        self.meows.clear();
    }
}

#[derive(Debug, Clone)]
/// egui 截图请求的用途。
enum ScreenshotPurpose {
    /// 普通截图：落盘并复制到剪贴板。
    UserCapture { path: PathBuf },
}

/// Agent Busy 期间的无输出自动继续状态。
///
/// 适用场景：workspace 状态已经 Busy，但嵌入终端长时间没有新输出。
#[derive(Debug, Clone, Default)]
struct AgentBusyWatchdogState {
    /// 当前 Busy 周期被 UI 观察到的起点。
    busy_started_at: Option<Instant>,
    /// 最近一次终端内容输出的时间。
    last_output_at: Option<Instant>,
    /// 当前 Busy 周期是否已经发送过自动 go。
    auto_go_sent: bool,
}

impl AgentBusyWatchdogState {
    /// 记录 Busy 周期开始，适用于 Idle/Unknown 切到 Busy 的首帧。
    fn start_busy(&mut self, now: Instant) {
        self.busy_started_at = Some(now);
        self.last_output_at = Some(now);
        self.auto_go_sent = false;
    }

    /// 记录终端输出，适用于 PTY Wakeup 事件被 UI 线程清理时。
    fn record_output(&mut self, now: Instant) {
        self.last_output_at = Some(now);
    }

    /// 重置当前周期，适用于 Agent 回到非 Busy 状态后重新计时。
    fn reset_idle(&mut self) {
        self.busy_started_at = None;
        self.last_output_at = None;
        self.auto_go_sent = false;
    }

    /// 判断当前 Busy 周期是否已经满足自动继续条件。
    fn auto_go_due(&self, now: Instant, delay: Duration) -> bool {
        let Some(busy_started_at) = self.busy_started_at else {
            return false;
        };
        let quiet_started_at = self.last_output_at.unwrap_or(busy_started_at);
        now.duration_since(busy_started_at) >= delay
            && now.duration_since(quiet_started_at) >= delay
    }

    /// 返回下一次需要唤醒 watchdog 的延迟。
    fn next_due_delay(&self, now: Instant, delay: Duration) -> Option<Duration> {
        if self.auto_go_sent {
            return None;
        }
        let busy_started_at = self.busy_started_at?;
        let quiet_started_at = self.last_output_at.unwrap_or(busy_started_at);
        let due_at = busy_started_at
            .checked_add(delay)
            .unwrap_or(busy_started_at)
            .max(
                quiet_started_at
                    .checked_add(delay)
                    .unwrap_or(quiet_started_at),
            );
        Some(due_at.saturating_duration_since(now))
    }
}

impl FontPickerFilter {
    /// Clears both raw and normalized font filter text.
    fn clear(&mut self) {
        self.text.clear();
        self.normalized.clear();
    }

    /// Updates the prepared search key after input changes.
    fn sync_normalized(&mut self) {
        self.normalized = self.text.trim().to_lowercase();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NotificationReturnContext {
    workspace_index: usize,
    route: Route,
    center_mode: CenterMode,
    previous_center_mode: CenterMode,
    workspace_terminal_open: bool,
    reviewer_helix_open: bool,
}

impl From<InitialGuiData> for GsdvGuiApp {
    fn from(value: InitialGuiData) -> Self {
        Self::new(value, AgentLaunchConfig::default())
    }
}

impl GsdvGuiApp {
    /// 把 GUI 或 TUI 前端接入同一套后台服务生命周期。
    ///
    /// 适用场景：前端 Context 创建后。示例：TUI 启动 -> Web listener 可用。
    fn attach_frontend_runtime(&mut self, ctx: &egui::Context) {
        self.app_repaint_ctx = Some(ctx.clone());
        self.event_frames.attach(ctx);
        self.chart_file_watch
            .set_wake(ctx.clone(), self.repaint_controller.clone());
        self.set_fs_watch_repaint_context(ctx.clone());
        self.spawn_external_hook_server(ctx.clone());
        for index in 0..self.workspaces.len() {
            if self.workspaces[index].nmk.enabled {
                self.request_workflow_tree_refresh(ctx, index);
            }
        }
        self.restart_remote_server(ctx, false);
    }

    fn new(value: InitialGuiData, agent_launch: AgentLaunchConfig) -> Self {
        Self::new_with_font_settings(
            value,
            agent_launch,
            data::load_font_settings(),
            scan_system_fonts(),
        )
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
        let reviewer_adapters = (0..value.workspaces.len()).map(|_| None).collect();
        let reviewer_snapshots = (0..value.workspaces.len()).map(|_| None).collect();
        let reviewer_diff_scroll_targets = (0..value.workspaces.len()).map(|_| None).collect();
        let reviewer_diff_selected_rows = (0..value.workspaces.len()).map(|_| None).collect();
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
        let outline_tree_rects = (0..value.workspaces.len()).map(|_| None).collect();
        let outline_favorites_only = (0..value.workspaces.len()).map(|_| false).collect();
        let outline_panel_tabs = (0..value.workspaces.len())
            .map(|_| OutlinePanelTab::Outline)
            .collect();
        let workflow_states = (0..value.workspaces.len())
            .map(|_| WorkflowUiState::default())
            .collect();
        let memo_save_errors = (0..value.workspaces.len()).map(|_| None).collect();
        let background_runtime = Arc::new(build_background_runtime());
        if !cfg!(test) {
            // Log and NMK journal lines queued since startup are written from here on.
            crate::gui::file_sink::start(background_runtime.handle());
        }
        let (event_loop, event_frames) =
            uiloop::egui::runtime::<AppEvent>(uiloop::Config::default());
        let repaint_controller =
            repaint_gate::RepaintController::from_gate(event_frames.gate().clone());
        let app_event_tx = event_loop.sender();
        let input_runtime_tx =
            spawn_input_runtime(background_runtime.handle().clone(), app_event_tx.clone());
        let mut app = Self {
            nmk_views: BTreeMap::new(),
            nmk_socket_ready: false,
            overlays: uiloop::OverlayStack::new(),
            router: uiloop::Router::new(AppRoute::remembered(
                value.active_workspace,
                &value.workspaces,
            )),
            workspaces: value.workspaces,
            reviewer_adapters,
            reviewer_snapshots,
            reviewer_diff_scroll_targets,
            reviewer_diff_selected_rows,
            terminal_hosts,
            recent_agent_helix_targets,
            active_agent_slots,
            agent_busy_watchdogs,
            pending_agent_theme_restarts,
            documents,
            local_images: local_image::LocalImageStore::default(),
            panels: crate::gui::panel::host::PanelHost::default(),
            panel_modal_fit: Default::default(),
            live_panel_view: crate::gui::live_panel::LivePanelView::default(),
            panel_file_watches: BTreeMap::new(),
            pending_workflow_agent_binding: None,
            workflow_agent_sidecar_saves: BTreeMap::new(),
            outline_tree_rects,
            outline_favorites_only,
            outline_panel_tabs,
            workflow_states,
            memo_save_errors,
            markdown_diff_paste_since_ms: u128::from(current_unix_millis()),
            last_agent_input_translation: None,
            active_agent_terminal_rect: None,
            agent_input_translation_watch: None,
            agent_input_translation_in_flight: BTreeMap::new(),
            agent_input_translation_client: None,
            screenshot_sequence: 0,
            last_screenshot_path: None,
            theme_mode: theme::current_mode(),
            rail_collapsed: value.rail_collapsed,
            focus_filter_enabled: value.focus_filter_enabled,
            spotlight_agents: value.spotlight_agents,
            spotlight_rank_mode: value.spotlight_rank_mode,
            spotlight_stopped_order: BTreeMap::new(),
            spotlight_next_stopped_order: 0,
            spotlight_leader_agent_id: None,
            spotlight_sidebar_collapsed: false,
            spotlight_return_theme: None,
            app_fullscreen: false,
            default_agent_kind: agent_launch.kind,
            agent_launch,
            claude_provider_names: super::claude_provider::names(),
            fs_watcher: Arc::new(Mutex::new(FsWatcherService::new(
                app_event_tx.clone(),
                repaint_controller.clone(),
            ))),
            fs_watch_dirty: FsWatchDirtyState::new(),
            pending_memo_saves: BTreeSet::new(),
            pending_markdown_reparse: BTreeSet::new(),
            pending_markdown_outline_collapse: BTreeSet::new(),
            pending_input_repaint: false,
            pending_runtime_settings_save: false,
            pending_language_settings_save: false,
            pending_font_settings_save: false,
            pending_network_settings_save: false,
            pending_remote_server_restart: false,
            pending_default_agent_kind_save: false,
            screenshot_request_poll_enabled: screenshot_request_poll_enabled(),
            frame_stats: crate::gui::frame_stats::FrameStats::from_env(),
            last_paint_gate_wait: Duration::ZERO,
            pending_closed_nmk: BTreeMap::new(),
            workspace_store_dirty_at: None,
            workspace_store_writer: None,
            workspace_store_save_pending: false,
            workspace_store_retry_at: None,
            workspace_store_paused: tokio::sync::watch::channel(false).0,
            nmk_tick_watch: tokio::sync::watch::channel(Default::default()).0,
            nmk_awake: tokio::sync::watch::channel(false).0,
            last_screenshot_request_poll: Instant::now(),
            screenshot_request_read_in_flight: false,
            debug_input: std::collections::VecDeque::new(),
            pending_debug_capture: None,
            render_dirty: true,
            rendering_frame: false,
            app_repaint_ctx: None,
            chart_gpu: None,
            repaint_controller,
            pending_terminal_spawns: BTreeSet::new(),
            outline_refreshes_in_flight: BTreeSet::new(),
            pending_outline_refreshes: BTreeSet::new(),
            helix_binary_check_in_flight: false,
            pending_helix_open_request: None,
            pending_reviewer_loads: BTreeSet::new(),
            reviewer_loads_in_flight: BTreeSet::new(),
            reviewer_adapter_tasks_in_flight: BTreeSet::new(),
            reviewer_git_data_in_flight: BTreeSet::new(),
            pending_reviewer_git_data_budget: BTreeMap::new(),
            pending_reviewer_adapter_tasks: BTreeMap::new(),
            suppress_editor_input: false,
            helix_binary_available: false,
            reviewer_scripts: ReviewerScriptState::default(),
            extra_tools: ExtraToolsState::new(Instant::now()),
            notifications: NotificationCenter::default(),
            chart_file_watch: chart_watch::ChartFileWatch::new(
                background_runtime.clone(),
                app_event_tx.clone(),
            ),
            app_event_tx,
            background_runtime,
            event_loop: Some(event_loop),
            event_frames,
            input_runtime_tx,
            notification_return_context: None,
            app_language: data::load_app_language(),
            global_outline_favorites: data::load_global_outline_favorites(),
            network_settings: data::load_network_settings(),
            runtime_settings: data::load_runtime_settings(),
            network_settings_dialog_baseline: None,
            remote_server_generation: 0,
            remote_server_task: None,
            codex_auth: CodexAuthUiState::new(),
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
            pomodoro: PomodoroState::new(Instant::now()),
            hajimi_texture: None,
            suppress_default_agent_input: false,
        };
        app.sync_fs_watches();
        app.initialize_spotlight_stopped_order();
        app
    }
}

/// 全局浮层栈持有的一条短提示，例如保存成功后显示四秒。
struct Toast {
    /// 展示给用户的提示文字。
    message: String,
    /// 状态圆点与边框使用的语义色。
    color: Color32,
    /// 消费显示事件的时刻，用于计算这个实例的到期时间。
    created_at: Instant,
}

/// Last successful Agent input translation that can be applied back to a composer.
#[derive(Clone)]
struct AgentInputTranslation {
    /// Workspace that owned the translated draft.
    workspace_index: usize,
    /// Agent slot that owned the translated draft.
    agent_slot: AgentSlotId,
    /// Original draft text that produced this translation.
    source_text: String,
    /// Whether the original draft contained Codex image attachments.
    source_has_images: bool,
    /// Natural English translation returned by the AI backend.
    text: String,
}

/// Lightweight watch state for auto-triggering Agent input translation.
struct AgentInputTranslationWatch {
    /// Workspace that owns the observed draft.
    workspace_index: usize,
    /// Agent slot that owns the observed draft.
    agent_slot: AgentSlotId,
    /// Last visible draft text observed from the terminal.
    text: String,
    /// Time when the draft last changed.
    changed_at: Instant,
    /// Last draft text already submitted for translation.
    last_requested_text: Option<String>,
}

/// Cached Codex translation client keyed by runtime-relevant settings.
struct AgentInputTranslationClientCache {
    /// Network settings used to build the reqwest client.
    network_settings: NetworkSettings,
    /// Whether Codex HTTP fallback is allowed after repeated WS failures.
    allow_http_fallback: bool,
    /// Reusable Codex client with pooled HTTP and WebSocket transport state.
    client: crate::ai::CodexClient,
}

/// Terminal hosts owned by one workspace.
#[derive(Default)]
struct WorkspaceTerminalHosts {
    /// Main agent and subagent terminal hosts keyed by slot.
    agents: BTreeMap<AgentSlotId, AgentHostSlot>,
    /// Workspace shell drawer host.
    workspace: Option<GuiTerminalHost>,
    /// Reviewer Helix drawer host.
    helix: Option<GuiTerminalHost>,
    /// Last workspace shell spawn error.
    workspace_error: Option<String>,
    /// Last Reviewer Helix spawn error.
    helix_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RecentHelixTarget {
    /// Helix 启动时使用的绝对工作目录。
    workdir: PathBuf,
    /// 可选文件目标，允许只记录工作目录。
    file: Option<PathBuf>,
    /// 可选一基索引行号。
    line: Option<usize>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct AgentStatusHookData {
    /// Agent 运行实例 id。
    agent_id: String,
    /// Agent 所属 workspace 绝对路径。
    workspace: String,
    /// Agent 当前状态字符串。
    status: String,
    /// 可选 session id。
    session_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HelixReusePolicy {
    /// 文件/行号明确的打开场景，必须完整目标一致才复用。
    ExactTarget,
    /// 普通 workspace 打开场景，只要求工作目录一致。
    SameWorkdir,
}

/// Terminal host/error pair for one agent slot.
#[derive(Default)]
struct AgentHostSlot {
    /// Live embedded terminal process.
    host: Option<GuiTerminalHost>,
    /// Last spawn error for this slot.
    error: Option<String>,
    /// Whether the user stopped this Agent for the current app run.
    manually_stopped: bool,
}

/// `DocumentState::is_dirty` 缓存的键：当前文本与已保存文本的（地址，长度）。
type DirtyKey = (usize, usize, usize, usize);

#[derive(Default)]
struct DocumentState {
    path: Option<PathBuf>,
    /// 当前 Markdown 的绝对路径，用于解析本地图片相对地址。
    absolute_path: Option<PathBuf>,
    /// 正在后台加载的目标 Markdown，用于避免点击时出现半切换状态。
    loading_path: Option<PathBuf>,
    text: String,
    /// 当前文档的选区、撤销历史和输入法组合，随 workspace 保留。
    editor: egui_kit::components::markdown_editor::MarkdownEditorState,
    saved_text: String,
    /// `is_dirty` 的缓存（键：两段文本的地址与长度）。底栏每帧都问一次，大文档（几十 MB）逐字节比较要
    /// 好几毫秒；文本可能原地改动的地方（编辑器、放弃修改、加载）调用 `invalidate_dirty`。
    dirty_cache: std::cell::Cell<Option<(DirtyKey, bool)>>,
    load_error: Option<String>,
    save_error: Option<String>,
    markdown_scroll_y: f32,
    markdown_outline_collapsed: bool,
    /// Current heading outline rebuilt when Markdown text changes.
    markdown_outline_entries: Vec<MarkdownOutlineEntry>,
    /// Parsed Markdown blocks rebuilt when Markdown text changes.
    markdown_preview_blocks: Vec<markdown_preview::MarkdownBlock>,
    /// Cached preview block positions for virtualized scroll rendering.
    markdown_preview_metrics: Option<markdown_preview::MarkdownRenderMetrics>,
    /// Width used to compute the cached preview block positions.
    markdown_preview_metrics_width: f32,
    /// ```chart 块的后台构建结果、源码视图与交互状态（按块标识缓存）。
    markdown_charts: markdown_chart::MarkdownCharts,
    markdown_preview_heading_offsets: Vec<f32>,
    markdown_preview_max_scroll_y: f32,
    markdown_editor_max_scroll_y: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
/// 左侧工作区面板的 tab。
enum OutlinePanelTab {
    /// 文件 outline。
    #[default]
    Outline,
    /// gsdv-spec workflow。
    Workflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// workflow target 打开后允许影响的 UI 范围。
enum WorkflowTargetOpenMode {
    /// 普通 workflow 工作台，可切换 center mode 和打开文档。
    Workspace,
    /// 全屏 quick modal，仅更新 modal 内部 workflow 状态。
    QuickModal,
}

/// Workflow 右键菜单产生的 Agent 动作。
#[derive(Debug, Clone)]
enum WorkflowAgentUiAction {
    /// 显示已有 Agent 或打开创建面板。
    Open(WorkflowSelectionTarget),
    /// 销毁目标 Agent 关联。
    Destroy(WorkflowSelectionTarget),
}

#[derive(Debug, Clone, Default)]
/// 单个 workspace 的 workflow UI 状态。
struct WorkflowUiState {
    /// 最近加载出的 workflow tree。
    tree: Option<WorkflowTree>,
    /// workflow 中被折叠的 project key。
    collapsed_project_keys: BTreeSet<String>,
    /// 当前是否正在后台加载 workflow tree。
    loading: bool,
    /// 最近一次 workflow tree 加载错误。
    load_error: Option<String>,
    /// 是否已完成本次运行内的首次子 repo workflow 扫描。
    sub_workflows_scanned: bool,
    /// 最近一次扫描发现的子 repo 相对 workspace 路径。
    sub_workflow_repo_paths: Vec<PathBuf>,
    /// 当前选中的 workflow 目标。
    selected: Option<WorkflowSelectionTarget>,
    /// 右侧工作台当前显示的 Workflow Agent；None 显示 Markdown。
    active_agent_target: Option<data::WorkflowAgentTarget>,
    /// 最近一次选中的 task 工作台目标，用于切回 workflow 时恢复上下文。
    last_task_surface_target: Option<WorkflowSelectionTarget>,
    /// workflow tree 加载完成后是否需要恢复 task 上下文。
    pending_task_restore_after_load: Option<WorkflowTargetOpenMode>,
    /// 当前 task 说明编辑器。
    task_editor: Option<WorkflowTaskEditor>,
    /// 当前叶子 step 片段编辑器。
    editor: Option<WorkflowStepEditor>,
    /// 片段保存成功后要继续打开的目标。
    pending_target_after_save: Option<WorkflowSelectionTarget>,
    /// 片段保存后打开目标时使用的 UI 影响范围。
    pending_target_after_save_mode: Option<WorkflowTargetOpenMode>,
    /// task 工作台内两个片段 pane 是否显示 Markdown preview。
    preview_fragments: bool,
    /// 当前 task 工作台中多选的 step 路径。
    selected_step_paths: BTreeSet<Vec<usize>>,
    /// Shift 范围选择的锚点 step 路径。
    step_selection_anchor: Option<Vec<usize>>,
    /// 多选状态所属的 task 文档路径。
    step_selection_task_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MarkdownOutlineEntry {
    /// Heading depth from one to six, used for visual indentation.
    level: usize,
    /// Zero-based source line used as a stable scroll target.
    line: usize,
    /// Heading text shown in the Markdown-local outline.
    title: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct MarkdownOutlinePanelResult {
    /// Requested scroll target from a heading click.
    scroll_target: Option<f32>,
    /// Whether the collapse button was clicked.
    collapse_outline: bool,
}

#[derive(Default)]
struct ReviewerScriptState {
    scripts: Vec<ReviewerScript>,
    last_refresh: Option<Instant>,
    last_error: Option<String>,
}

struct FsWatchDirtyState {
    /// Workspaces whose outline should be rebuilt after debounce.
    outline_workspaces: BTreeSet<usize>,
    /// Workspaces whose workflow tree should be rebuilt after debounce.
    workflow_workspaces: BTreeSet<usize>,
    /// First workspace event timestamp used for debounce.
    outline_dirty_at: Option<Instant>,
    /// Workspaces whose loaded reviewer may need uncommitted diff refresh.
    reviewer_workspaces: BTreeSet<usize>,
    /// First reviewer workspace event timestamp used for debounce.
    reviewer_dirty_at: Option<Instant>,
    /// Whether reviewer scripts should be reloaded after debounce.
    reviewer_scripts: bool,
    /// First reviewer script event timestamp used for debounce.
    reviewer_scripts_dirty_at: Option<Instant>,
}

impl FsWatchDirtyState {
    /// Creates dirty state with an initial reviewer script load request.
    fn new() -> Self {
        Self {
            outline_workspaces: BTreeSet::new(),
            workflow_workspaces: BTreeSet::new(),
            outline_dirty_at: None,
            reviewer_workspaces: BTreeSet::new(),
            reviewer_dirty_at: None,
            reviewer_scripts: true,
            reviewer_scripts_dirty_at: Some(Instant::now() - FS_WATCH_DEBOUNCE),
        }
    }

    /// Marks one workspace outline dirty from a filesystem event.
    fn mark_outline_dirty(&mut self, index: usize) {
        self.outline_workspaces.insert(index);
        self.outline_dirty_at = Some(Instant::now());
    }

    /// Marks one workspace workflow tree dirty from a spec file event.
    fn mark_workflow_dirty(&mut self, index: usize) {
        self.workflow_workspaces.insert(index);
        self.outline_dirty_at = Some(Instant::now());
    }

    /// Marks one workspace reviewer dirty from a filesystem event.
    fn mark_reviewer_dirty(&mut self, index: usize) {
        self.reviewer_workspaces.insert(index);
        self.reviewer_dirty_at = Some(Instant::now());
    }

    /// Marks reviewer scripts dirty from a filesystem event.
    fn mark_reviewer_scripts_dirty(&mut self) {
        self.reviewer_scripts = true;
        self.reviewer_scripts_dirty_at
            .get_or_insert_with(Instant::now);
    }

    /// Keeps workspace dirty indexes valid after workspace list changes.
    fn clamp_workspace_indexes(&mut self, len: usize) {
        self.outline_workspaces.retain(|index| *index < len);
        self.workflow_workspaces.retain(|index| *index < len);
        if self.outline_workspaces.is_empty() && self.workflow_workspaces.is_empty() {
            self.outline_dirty_at = None;
        }
        self.reviewer_workspaces.retain(|index| *index < len);
        if self.reviewer_workspaces.is_empty() {
            self.reviewer_dirty_at = None;
        }
    }
}

struct FsWatcherService {
    /// 所有被观察 app 路径共享的 notify watcher。
    watcher: Option<notify::RecommendedWatcher>,
    /// notify callback 使用的唯一 AppEvent 队列。
    event_tx: AppEventSender,
    /// watcher callback 用来唤醒 UI 的可选 egui context。
    repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    /// watcher callback 唤醒 UI 时使用的 FPS 控制器。
    repaint_controller: repaint_gate::RepaintController,
    /// Workspace roots used only for event routing.
    workspace_roots: Vec<PathBuf>,
    /// Actual workspace directories registered with notify.
    watched_workspace_dirs: BTreeSet<PathBuf>,
    /// Per-workspace opened directories used to route external outline roots.
    workspace_watch_specs: Vec<WorkspaceWatchSpec>,
    /// 变化后需要触发重载的 reviewer script 目录。
    reviewer_script_dir: Option<PathBuf>,
    /// reviewer script 实际被 watch 的路径。
    reviewer_script_watch_path: Option<PathBuf>,
    /// 最近一次 watcher 配置错误。
    last_error: Option<String>,
}

/// Filesystem watch scope for one workspace.
///
/// Example: root `/repo` plus opened `src` -> both are watched non-recursively.
#[derive(Debug, Clone, PartialEq, Eq)]
struct WorkspaceWatchSpec {
    /// Workspace root used to route repository-local events.
    root: PathBuf,
    /// Directories that are currently opened by visible UI state.
    opened_dirs: BTreeSet<PathBuf>,
}

impl FsWatcherService {
    /// 创建 app 级全局文件系统 watcher。
    fn new(event_tx: AppEventSender, repaint_controller: repaint_gate::RepaintController) -> Self {
        let repaint_ctx = Arc::new(Mutex::new(None));
        let mut service = Self {
            watcher: None,
            event_tx,
            repaint_ctx,
            repaint_controller,
            workspace_roots: Vec::new(),
            watched_workspace_dirs: BTreeSet::new(),
            workspace_watch_specs: Vec::new(),
            reviewer_script_dir: None,
            reviewer_script_watch_path: None,
            last_error: None,
        };
        service.ensure_watcher();
        service
    }

    /// Stores the egui context used by watcher callbacks to wake the app.
    fn set_repaint_context(&mut self, ctx: egui::Context) {
        if let Ok(mut repaint_ctx) = self.repaint_ctx.lock() {
            *repaint_ctx = Some(ctx);
        }
    }

    /// Creates the notify watcher once and keeps future registrations on it.
    fn ensure_watcher(&mut self) {
        if self.watcher.is_some() {
            return;
        }
        let event_tx = self.event_tx.clone();
        let repaint_ctx = self.repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        match notify::recommended_watcher(move |event| {
            let _ = event_tx.send(AppEvent::FsWatch(event));
            if let Ok(repaint_ctx) = repaint_ctx.lock()
                && let Some(ctx) = repaint_ctx.as_ref()
            {
                repaint_controller.request_repaint(ctx);
            }
        }) {
            Ok(watcher) => {
                self.watcher = Some(watcher);
                self.last_error = None;
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
            }
        }
    }

    /// Registers currently opened workspace directories on the shared watcher.
    ///
    /// Example: collapsed `target` dir -> no watch is registered for it.
    fn sync_workspace_watches(&mut self, specs: &[WorkspaceWatchSpec]) {
        let next_specs = specs
            .iter()
            .map(normalize_workspace_watch_spec)
            .collect::<Vec<_>>();
        let next_roots = next_specs
            .iter()
            .map(|spec| spec.root.clone())
            .collect::<Vec<_>>();
        let next_dirs = next_specs
            .iter()
            .flat_map(|spec| spec.opened_dirs.iter().cloned())
            .collect::<BTreeSet<_>>();
        if self.workspace_roots == next_roots && self.watched_workspace_dirs == next_dirs {
            return;
        }

        let reviewer_watch_path = self.reviewer_script_watch_path.clone();
        for path in self.watched_workspace_dirs.clone() {
            if !next_dirs.contains(&path) && reviewer_watch_path.as_ref() != Some(&path) {
                self.unwatch_path(&path);
            }
        }
        for path in &next_dirs {
            if !self.watched_workspace_dirs.contains(path)
                && reviewer_watch_path.as_ref() != Some(path)
            {
                // A requirement may be added to a collapsed project or a new
                // project directory. Watch the spec tree without walking the rest
                // of the repository or its build outputs.
                let mode = if path.ends_with(crate::gui::workflow::GSDV_SPEC_DIR) {
                    RecursiveMode::Recursive
                } else {
                    RecursiveMode::NonRecursive
                };
                self.watch_path(path, mode);
            }
        }

        self.workspace_roots = next_roots;
        self.watched_workspace_dirs = next_dirs;
        self.workspace_watch_specs = next_specs;
    }

    /// 注册 reviewer script 路径。
    fn sync_global_paths(&mut self) {
        self.sync_reviewer_script_path(reviewer_script_dir());
    }

    /// 将单个 notify 事件映射到受影响的 app 资源。
    fn map_notify_event(&self, event: notify::Event, events: &mut Vec<FsWatchAppEvent>) {
        let mut scripts_changed = false;
        let mut workspace_indexes = BTreeMap::new();
        let mut workflow_indexes = BTreeSet::new();
        for path in event.paths {
            let path = comparable_watch_path(&path);
            if self
                .reviewer_script_dir
                .as_ref()
                .is_some_and(|script_dir| path == *script_dir || path.starts_with(script_dir))
            {
                scripts_changed = true;
            }
            for (index, spec) in self.workspace_watch_specs.iter().enumerate() {
                if workspace_watch_spec_matches(spec, &path) {
                    if path != spec.root && should_skip_workspace_watch_path(&spec.root, &path) {
                        continue;
                    }
                    let outline = path_is_outline_refresh_path(&spec.root, &path, event.kind);
                    workspace_indexes
                        .entry(index)
                        .and_modify(|existing| *existing |= outline)
                        .or_insert(outline);
                    if path_is_workflow_spec_path(&spec.root, &path) {
                        workflow_indexes.insert(index);
                    }
                }
            }
        }
        if scripts_changed {
            events.push(FsWatchAppEvent::ReviewerScriptsChanged);
        }
        for (index, outline) in workspace_indexes {
            events.push(FsWatchAppEvent::WorkspaceChanged {
                index,
                outline,
                workflow: workflow_indexes.contains(&index),
            });
        }
    }

    /// Updates the watched reviewer script anchor path.
    fn sync_reviewer_script_path(&mut self, next_dir: Option<PathBuf>) {
        let next_dir = next_dir.map(|path| comparable_watch_path(&path));
        if self.reviewer_script_dir == next_dir {
            return;
        }
        if let Some(path) = self.reviewer_script_watch_path.take() {
            self.unwatch_path(&path);
        }
        self.reviewer_script_dir = next_dir;
        if let Some(dir) = self.reviewer_script_dir.as_ref() {
            let watch_path = nearest_existing_watch_path(dir);
            if self.watch_path(&watch_path, RecursiveMode::NonRecursive) {
                self.reviewer_script_watch_path = Some(watch_path);
            }
        }
    }

    /// Registers one path and records setup errors without panicking.
    fn watch_path(&mut self, path: &Path, recursive_mode: RecursiveMode) -> bool {
        self.ensure_watcher();
        let Some(watcher) = self.watcher.as_mut() else {
            return false;
        };
        match watcher.watch(path, recursive_mode) {
            Ok(()) => {
                self.last_error = None;
                true
            }
            Err(error) => {
                self.last_error = Some(format!("{}: {error}", path.display()));
                false
            }
        }
    }

    /// Removes one path from the shared watcher.
    fn unwatch_path(&mut self, path: &Path) {
        if let Some(watcher) = self.watcher.as_mut() {
            let _ = watcher.unwatch(path);
        }
    }
}

/// Normalizes one workspace watch spec and drops ignored or missing directories.
///
/// Example: `target` under a workspace -> excluded before notify sees it.
fn normalize_workspace_watch_spec(spec: &WorkspaceWatchSpec) -> WorkspaceWatchSpec {
    let root = canonical_watch_path(&spec.root);
    let opened_dirs = spec
        .opened_dirs
        .iter()
        .map(|path| canonical_watch_path(path))
        .filter(|path| path.is_dir())
        .filter(|path| {
            // 触发条件：workspace root 很大且含 target/node_modules。
            // 不能交给 notify recursive: 它没有业务 ignore 规则。
            // 防止回归：隐藏目录重新占用大量 inotify watch 内存。
            path == &root || !should_skip_workspace_watch_path(&root, path)
        })
        .collect::<BTreeSet<_>>();
    WorkspaceWatchSpec { root, opened_dirs }
}

/// 注册与匹配用的真实路径：macOS FSEvents 总是上报解析过符号链接的路径（`/tmp` ->
/// `/private/tmp`、`/var` -> `/private/var`、软链接进来的项目目录），workspace 路径不解析就
/// 永远匹配不上，外部改动不会刷新 outline / 预览。解析失败（目录已不存在）时退回原路径。
fn canonical_watch_path(path: &Path) -> PathBuf {
    let path = comparable_watch_path(path);
    std::fs::canonicalize(&path).unwrap_or(path)
}

/// Returns whether a filesystem event belongs to one workspace watch scope.
///
/// Example: attached opened dir event -> routes to the owning workspace.
fn workspace_watch_spec_matches(spec: &WorkspaceWatchSpec, path: &Path) -> bool {
    path == spec.root
        || path.starts_with(&spec.root)
        || spec
            .opened_dirs
            .iter()
            .any(|dir| path == dir || path.starts_with(dir))
}

/// Returns whether a notify path can affect the visible Markdown outline.
///
/// Example: `README.md` content change -> `true`; `target/app.o` change -> `false`.
fn path_is_outline_refresh_path(root: &Path, path: &Path, kind: EventKind) -> bool {
    if path == root {
        return true;
    }
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
    {
        return true;
    }
    // 触发条件：notify 上报目录级结构变化，路径可能没有扩展名。
    // 不能只看 .md：目录新增/删除/重命名会改变可展开节点。
    // 防止回归：新建目录后 outline 不显示，或删除目录后残留。
    matches!(
        kind,
        EventKind::Create(CreateKind::Folder | CreateKind::Any | CreateKind::Other)
            | EventKind::Remove(RemoveKind::Folder | RemoveKind::Any | RemoveKind::Other)
            | EventKind::Modify(ModifyKind::Name(_))
            | EventKind::Any
            | EventKind::Other
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FsWatchAppEvent {
    /// A workspace file tree changed.
    WorkspaceChanged {
        /// Workspace index affected by the event.
        index: usize,
        /// Whether the changed path can affect the Markdown outline tree.
        outline: bool,
        /// Whether the changed path is under the workflow spec directory.
        workflow: bool,
    },
    /// Reviewer script directory changed.
    ReviewerScriptsChanged,
    /// Watcher setup or runtime error.
    WatcherError(String),
}

/// 通知内容与滚动状态。例如收到脚本输出后将日志滚到末尾。
#[derive(Default)]
struct NotificationCenter {
    /// 只保存最近的通知行。
    lines: VecDeque<String>,
    /// 下次绘制时将最新通知滚入视野。
    scroll_to_bottom: bool,
}

impl NotificationCenter {
    fn clear(&mut self) {
        self.lines.clear();
        self.scroll_to_bottom = true;
    }

    fn push_line(&mut self, line: impl Into<String>) {
        self.lines.push_back(line.into());
        while self.lines.len() > NOTIFICATION_MAX_LINES {
            self.lines.pop_front();
        }
        self.scroll_to_bottom = true;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReviewerScript {
    label: String,
    path: PathBuf,
    tip: Option<String>,
}

/// 影响当前界面状态或触发界面状态更新任务的唯一 app 事件类型。
///
/// 只能表示“UI 状态如何变化”或“需要派发哪类后台工作”。
/// 非渲染业务副作用不要塞进这里；例如 store 持久化只标 dirty，
/// 由独立 writer 合并处理。
enum AppEvent {
    /// Change mode for the workspace that produced the rail click.
    NmkMode(PathBuf, bool),
    /// Apply the agent context menu to its originating workspace and node, e.g. restart k1.
    NmkAgentAction(PathBuf, String, crate::gui::nmk_model::NmkAgentAction),
    /// Save the workspace's NMK defaults and restart its live sessions if needed.
    NmkWorkspaceModels(PathBuf, crate::gui::nmk_model::NmkWorkspaceModels),
    /// Directory lookup result tagged with the field and its edit generation.
    NmkAgentDirectoryValidated(PathBuf, String, bool, u64, Result<PathBuf, String>),
    /// Local listener is accepting agent requests, e.g. a restored workspace can start its managers.
    NmkSocketReady,
    /// Apply a relationship graph click to its workspace.
    NmkCanvas(PathBuf, crate::gui::nmk_canvas::NmkCanvasAction),
    /// Detach the visible terminal without stopping its provider, e.g. F7 on k1.
    NmkClose(PathBuf, String, AgentKind),
    /// A real interactive PTY finished opening for this generation.
    NmkTerminalSpawned(PathBuf, String, u128, Result<GuiTerminalHost, String>),
    /// A legacy Codex session's provider read from its rollout before launch:
    /// (workspace, node, generation, session provider, configured provider).
    NmkSessionProvider(PathBuf, String, u128, String, String),
    /// Coalesced output or exit signal from the node's alacritty runtime.
    NmkTerminalEvent(PathBuf, String, u128, TerminalRuntimeEvent),
    /// One routed peer message failed for this live provider.
    NmkTerminalError(PathBuf, String, u128, String),
    /// A coalescing delay ended: hand this agent's mailbox over if it is idle.
    NmkFlush(PathBuf, String),
    /// Provider confirmed or refused a digest for this agent generation.
    NmkDelivered(
        PathBuf,
        String,
        u128,
        Vec<crate::gui::nmk_mailbox::MailEntry>,
        Result<(), String>,
    ),
    /// Background probe: free disk per workspace.
    NmkTick(crate::gui::nmk_guard::TickReport),
    /// A worker's private worktree is ready (or the workspace is not a git repo).
    NmkWorktreeReady(PathBuf, String, app_nmk_worktree::WorktreeReady),
    /// One lane job (landing or trial rebuild) finished.
    NmkMerged(PathBuf, app_nmk_lane::LaneJob, app_nmk_lane::LaneDone),
    /// The git check of a workspace (and its one-time migration) finished.
    NmkGitChecked(PathBuf, Box<app_nmk_migrate::GitChecked>),
    /// Background cleanup of legacy Git data after persisting the migrated ledger.
    NmkMigrationCleaned(PathBuf, Result<(), String>),
    /// The periodic look at the shared checkout's branch, head and uncommitted paths.
    NmkTrunkProbed(PathBuf, app_nmk_migrate::TrunkProbe),
    /// The git check of a K's branch for `result` finished; the caller is answered now.
    NmkResultChecked(Box<app_nmk_result::ResultCheck>),
    /// Finished reading the step requirements for a development submission.
    NmkSubmitChecked(Box<app_nmk_spec::SubmitChecked>),
    /// A K self-check finished off the UI thread.
    NmkSuiteProbe(PathBuf, String, String, u64, String),
    /// First provider user message after a local N submission.
    NmkDraftPrompt(PathBuf, String, Option<chrono::DateTime<chrono::Utc>>, String),
    /// The user clicked the discard control for a pending draft.
    NmkDiscardDraft(PathBuf, String, u64),
    /// Shared checkout audit of one N turn completed.
    NmkAudited(PathBuf, String, crate::gui::nmk_audit::Findings),
    /// A K portrait finished in the background (change, who asked, time taken, result).
    NmkProfiled(
        PathBuf,
        String,
        app_nmk_profile::ProfileFor,
        Duration,
        app_nmk_profile::ProfileDone,
    ),
    /// Startup work of a workspace progressed (None: it is over).
    NmkStartup(PathBuf, Option<crate::gui::nmk_startup::StartupTask>),
    /// Apply a workspace agent command in the drain and return the result to its Unix caller.
    NmkRequest(
        crate::gui::nmk_socket::Request,
        tokio::sync::oneshot::Sender<crate::gui::nmk_socket::Reply>,
    ),
    /// Report asynchronous snapshot completion, e.g. ENOSPC -> pause workflow dispatch.
    WorkspaceStoreSaved(Result<(), String>),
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
    /// Show or release the held-Alt actions in fullscreen or Spotlight.
    SetWorkspaceActionsVisible(bool),
    /// Close the instance identified at the time of input.
    CloseOverlay(uiloop::OverlayId),
    /// Move within the image viewer that received the original keyboard or pointer action.
    MoveImageGallery(uiloop::OverlayId, isize),
    /// Resize the originating image gallery from its bottom corner.
    ResizeImageGallery(uiloop::OverlayId, Vec2),
    /// Apply an edit or action to its originating dialog.
    DialogAction(uiloop::OverlayId, app_dialogs::DialogAction),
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
    /// chart 块引用的外部文件（`file=` spec、fetch 数据）变了（[`chart_watch`] 轮询）：重建这些块。
    /// `Tui` 归属由 TUI 循环消费。
    ChartFilesChanged {
        owner: chart_watch::ChartWatchOwner,
        ids: Vec<u64>,
    },
    /// 单个 workspace 文档的 Markdown 解析完成。
    MarkdownParsed {
        index: usize,
        source_hash: u64,
        outline_entries: Vec<MarkdownOutlineEntry>,
        preview_blocks: Vec<markdown_preview::MarkdownBlock>,
    },
    /// 预览里的 ```chart 块后台 prepare 完成。按 workspace 路径路由：关闭 workspace 会让序号移位，
    /// 后台结果回来时序号可能已指向别的文档。
    MarkdownChartPrepared {
        workspace: PathBuf,
        /// 块标识。
        id: u64,
        /// 构建时注入的主题背景；主题又变了时结果过期。
        background: std::sync::Arc<str>,
        /// 已 prepare 的图表或可读错误。
        result: Result<markdown_chart::PreparedChart, String>,
        /// 读过的外部文件（`file=`、fetch 数据）：登记到 [`chart_watch`]，改动后刷新。
        deps: Vec<termchart::source::Dep>,
    },
    /// 预览 chart 块引用的图片后台加载完成（按 workspace 路径路由，按地址合并进文档的图片缓存）。
    MarkdownChartImageLoaded {
        workspace: PathBuf,
        /// 图表里的原始地址。
        src: String,
        result: Result<termchart::image::LoadedImage, String>,
    },
    /// 预览绘制收集的 chart 块命令（构建、源码视图、交互动作）。
    MarkdownChartCommand {
        index: usize,
        /// 块标识。
        id: u64,
        command: markdown_chart::MarkdownChartCommand,
    },
    /// eguichart 场景（布局 + 细分）在后台构建完成：处理函数只换入 `Arc`。
    /// `scene` 为 `None` 表示构建任务失败（图表下一帧重新请求）。
    /// 图表 GPU 后端就绪（device 与 egui 共用，pipeline 已在后台编译）。之后新构建的场景走 GPU。
    ChartGpuReady(Box<eguichart::gpu::ChartGpu>),
    /// 图表 GPU 后端的 device 丢失（驱动重置等；wgpu 回调投递）：丢掉后端，图表按 CPU 路径重建。
    ChartGpuLost(String),
    ChartSceneReady {
        owner: markdown_chart::ChartSceneOwner,
        generation: u64,
        scene: Option<Box<eguichart::ChartScene>>,
    },
    /// g6 块交互后的后台重排完成（拖动结束、折叠 / 展开）：处理函数只换入布局（只收最新代数）。
    DiagramRelaid {
        owner: markdown_chart::ChartSceneOwner,
        id: u64,
        job: Box<crate::gui::diagram::RelayoutJob>,
        result: crate::gui::diagram::DiagramResult,
    },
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
    MemoSaved { index: usize, error: Option<String> },
    /// 单个 workspace 的 outline 刷新完成。
    WorkspaceOutlineRefreshed {
        /// Workspace index captured when the refresh was scheduled.
        index: usize,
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
        requirements: Vec<crate::gui::nmk_model::NmkRequirement>,
        index: usize,
        workspace_path: PathBuf,
        /// 本次加载是否执行了子 repo 发现扫描。
        scanned_sub_workflows: bool,
        result: Result<WorkflowTree, String>,
    },
    /// 添加 workspace 的后台准备完成。
    WorkspaceAddPrepared {
        result: Result<WorkspaceAddTaskResult, String>,
    },
    /// 切换本地 workspace 目录的后台准备完成。
    WorkspaceDirectoryChangePrepared {
        result: Result<WorkspaceDirectoryChangeTaskResult, String>,
    },
    /// Reviewer script 目录扫描完成。
    ReviewerScriptsLoaded {
        result: Result<Vec<ReviewerScript>, String>,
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
    /// 单个 workspace 的 Markdown 文件加载和解析完成。
    DocumentLoaded {
        index: usize,
        path: PathBuf,
        absolute: PathBuf,
        markdown_outline_collapsed: bool,
        result: Result<LoadedDocument, String>,
    },
    /// 单个 workspace 的 Markdown 文件保存完成。
    DocumentSaved {
        index: usize,
        path: PathBuf,
        text: String,
        result: Result<(), String>,
        diff_history_error: Option<String>,
    },
    /// workflow step 左右片段保存完成。
    WorkflowStepSaved {
        index: usize,
        /// 保存请求发出时的 workspace 路径，用于丢弃过期结果。
        workspace_path: PathBuf,
        target: WorkflowSelectionTarget,
        result: Result<WorkflowSaveSuccess, String>,
    },
    /// workflow tree 右键菜单文件修改完成。
    WorkflowMutationFinished {
        index: usize,
        /// mutation 发出时的 workspace 路径，用于隔离过期异步结果。
        workspace_path: PathBuf,
        request: WorkflowMutationRequest,
        result: Result<(), String>,
    },
    /// Workflow Agent 分层 sidecar 后台保存完成。
    WorkflowAgentSidecarSaved {
        /// 所属 workspace。
        index: usize,
        /// 保存或删除的 workspace 相对 sidecar 路径。
        sidecar_path: PathBuf,
        /// 本次后台写入使用的快照代次。
        revision: u64,
        /// 本地 writer 的结果。
        result: Result<(), String>,
    },
    /// Recent Markdown diff context prepared for the active Agent input.
    MarkdownDiffPromptBuilt { result: Result<String, String> },
    /// Translate the captured draft after idle detection, e.g. an unchanged Agent draft.
    TranslateIdleAgentDraft {
        workspace_index: usize,
        agent_slot: AgentSlotId,
        text: String,
    },
    /// Clear the presentation which belonged to an edited or submitted Agent draft.
    DismissAgentTranslation(uiloop::OverlayId),
    /// Current Agent input translated by the configured AI backend.
    AgentInputTranslationFinished {
        /// Identifies the original preview across workspace and draft switches.
        popup_id: uiloop::OverlayId,
        workspace_index: usize,
        agent_slot: AgentSlotId,
        source_text: String,
        source_has_images: bool,
        result: Result<String, String>,
    },
    /// 后台构建好的运行时字体定义。
    RuntimeFontsPrepared {
        settings: FontSettings,
        fonts: egui::FontDefinitions,
    },
    /// UI 显式命令触发的文件系统修改完成。
    FileMutationFinished(FileMutationResult),
    /// workspace close 前的 sidecar 删除完成。
    WorkspaceCloseSidecarsDeleted {
        index: usize,
        workspace_path: PathBuf,
        result: Result<(), String>,
    },
    /// 截图图片落盘完成。
    ScreenshotSaved {
        path: PathBuf,
        result: Result<(), String>,
    },
    /// egui 截图回调投递的截图完成事件。
    ScreenshotCaptured {
        purpose: Option<ScreenshotPurpose>,
        image: Arc<egui::ColorImage>,
    },
    /// 可选截图请求文件读取完成。
    ScreenshotRequestLoaded {
        result: Result<Option<String>, String>,
    },
    /// Terminal host 创建完成。
    TerminalHostSpawned {
        key: TerminalSpawnKey,
        result: Result<GuiTerminalHost, String>,
    },
    /// 用户请求立即停止一个 Agent 进程，但保留 tab 和会话配置。
    AgentStopRequested {
        /// Agent 所属 workspace 的当前索引。
        workspace_index: usize,
        /// 需要停止的 main 或 subagent 槽位。
        agent_slot: AgentSlotId,
    },
    /// 用户请求重新启动一个手动停止的 Agent 进程。
    AgentStartRequested {
        /// Agent 所属 workspace 的当前索引。
        workspace_index: usize,
        /// 需要启动的 main 或 subagent 槽位。
        agent_slot: AgentSlotId,
    },
    /// terminal runtime 投递的粗粒度 UI 状态通知。
    TerminalRuntime(TerminalRuntimeEvent),
    /// 终端文件点击的 Helix 启动参数构建完成。
    TerminalFileHelixSpecBuilt {
        workspace_index: usize,
        spec: HelixLaunchSpec,
    },
    /// 终端路径点击的文件系统分类完成。
    TerminalOutputPathClassified {
        /// 目标 workspace。
        workspace_index: usize,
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
    /// 单个 repo 的 reviewer 分支列表加载完成。
    ReviewerBranchChoicesLoaded {
        repo: ReviewerBranchTarget,
        result: Result<(String, Vec<BranchInfo>), String>,
    },
    /// Reviewer 分支切换和重载完成。
    ReviewerBranchSwitchFinished {
        repo: ReviewerBranchTarget,
        target: String,
        result: Result<ReviewerAdapter, String>,
    },
    /// Reviewer adapter 加载完成。
    ReviewerAdapterLoaded {
        index: usize,
        result: Result<ReviewerAdapter, String>,
    },
    /// Reviewer adapter 修改任务完成。
    ReviewerAdapterTaskFinished {
        index: usize,
        result: Result<ReviewerAdapter, String>,
        effect: ReviewerAdapterTaskEffect,
    },
    /// Reviewer git data loaded without taking the UI adapter.
    ReviewerGitDataLoaded {
        index: usize,
        result: Result<ReviewerGitDataResult, String>,
    },
    /// Codex OAuth 浏览器授权完成。
    CodexAuthFinished {
        result: Result<crate::ai::CodexAuthInfo, String>,
    },
    /// remote server listener 成功绑定到目标地址。
    RemoteServerStarted { generation: u64, address: String },
    /// remote server listener 启动或接收连接失败。
    RemoteServerFailed { generation: u64, error: String },
    /// remote HTTP API 通过唯一队列请求 GUI 状态或 agent 侧效果。
    RemoteApiRequest(app_remote_server::RemoteApiEnvelope),
    /// remote Agent 输出 WebSocket 关闭后清理占用状态。
    RemoteAgentOutputClosed {
        target: app_remote_server::RemoteAgentTarget,
        session_id: u64,
    },
    /// 文件系统 watcher 发出一个原始 notify 事件。
    FsWatch(notify::Result<notify::Event>),
    /// Reviewer script 产生一行通知。
    Notification(String),
    /// input runtime 解析出的 UI 命令。
    InputUiCommand(UiCommand),
    /// 鼠标侧键请求全局历史导航，例如前侧键前进一页。
    NavigateHistory {
        /// true 前进，false 后退。
        forward: bool,
    },
    /// 点击工作区控件产生的动作；路径标识绘制该控件时的工作区。
    WorkspaceAction(PathBuf, WorkspaceAction),
    /// 切换全局工作区过滤器，必要时导航到首个可见工作区。
    ToggleWorkspaceFocusFilter,
    /// input runtime 解析出的 reviewer diff 动作。
    InputReviewerDiffAction(crate::gui::diff_viewer::DiffViewerAction),
    /// input runtime 解析出的 terminal 输入字节。
    InputTerminalBytes {
        workspace_index: usize,
        target: TerminalSurfaceKind,
        agent_slot: AgentSlotId,
        bytes: Vec<u8>,
    },
    /// TUI 输入解析后的业务动作。
    TuiAction(tui_runtime::TuiAppAction),
    /// input runtime 检测到番茄钟相关输入。
    PomodoroInputDetected,
    /// 派发 settings 保存副作用。
    ProcessPendingSettingsSideEffects,
    /// 派发 reviewer adapter 加载任务。
    ProcessPendingReviewerLoads,
    /// 派发 Markdown 重解析任务。
    ProcessPendingMarkdownReparse,
    /// 应用 Markdown outline 折叠请求。
    ProcessPendingMarkdownOutlineCollapse,
    /// 派发 memo 保存任务。
    ProcessPendingMemoSaves,
    /// 处理 IME fallback 需要的下一帧 repaint。
    ProcessPendingInputRepaint,
    /// 启用时轮询截图请求文件。
    HandleScreenshotRequestFile,
    /// 派发已防抖的文件系统工作。
    ProcessFsWatchDirty,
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
    /// 更新 GUI 猫的位置和提示文字，例如 33ms 到期 -> 生成下一帧。
    AdvancePomodoroAnimation,
    /// 推进番茄钟状态。
    ProcessPomodoroState,
    /// 派发外置工具扫描、刷新和 action 后续工作。
    ProcessExtraTools,
    /// 提示在 drain 时创建，例如保存操作完成后显示消息。
    ShowToast(String, Color32),
    /// 到期后按实例移除提示，例如先打开的保存提示先消失。
    ExpireToast(uiloop::OverlayId),
    /// 外部 hook 通过 socket/pipe 投递的数据。
    ExternalHook(hook::ExternalHookEvent),
    /// Live Panel：连接、事件批、断开、后台结果与用户操作。
    Panel(crate::gui::panel::host::PanelAppEvent),
    /// Geometry thresholds changed after laying out the GUI workspace.
    LivePanelFit(app_panel::PanelModalFit),
    /// A command addressed to a particular open panel modal.
    LivePanelCommand(uiloop::OverlayId, crate::gui::panel::host::PanelUiCommand),
    /// GUI Live Panel 派生状态：后台结果与绘制收集的交互。
    LivePanelView(crate::gui::live_panel::LivePanelViewEvent),
}

/// input runtime 消费的 egui 原生输入快照。
struct InputRuntimeRequest {
    /// Route keyboard input to the workspace relationship graph. Example: Ctrl+Right stays in its chat.
    nmk_mode: bool,
    /// egui 本帧输入状态快照。
    input: egui::InputState,
    /// 当前是否有 egui 文本控件需要键盘输入。
    wants_keyboard_input: bool,
    /// 输入快照对应的 active workspace。
    active_workspace: usize,
    /// 输入快照对应的 active agent slot。
    active_agent_slot: AgentSlotId,
    /// 当前 active Agent 是否处于 Busy 状态。
    active_agent_busy: bool,
    /// 当前 workspace route。
    route: Route,
    /// 当前 workspace center mode。
    center_mode: CenterMode,
    /// app 是否处于 F11 全屏模式。
    app_fullscreen: bool,
    /// 输入发生时接收键盘的浮层实例。例如确认框上方有 Toast 时仍指向确认框。
    input_layer: Option<(uiloop::OverlayId, LayerKind)>,
    /// workflow quick modal 是否打开。
    workflow_quick_dialog_open: bool,
    /// 当前 app modal 是否为 Agent 输入翻译弹窗。
    agent_translation_dialog_open: bool,
    /// 基础 outline 面板是否在当前 route 可见。
    outline_visible: bool,
    /// 最近访问 Markdown modal 当前是否打开。
    recent_markdown_dialog_open: bool,
    /// 最近 Agent Helix 目标 modal 当前是否打开。
    recent_agent_helix_targets_dialog_open: bool,
    /// Escape 是否允许关闭当前键盘层。
    keyboard_layer_can_close_with_escape: bool,
    /// active outline tree 最近绘制区域。
    outline_tree_rect: Option<Rect>,
    /// 当前上下文是否允许 helix 快捷键。
    helix_shortcut_allowed: bool,
    /// reviewer diff 当前键盘选中行。
    selected_reviewer_diff_row: Option<usize>,
    /// active workspace 的前台 Live Panel（workspace route 才有）。
    live_panel: Option<crate::gui::live_panel::LivePanelKeyContext>,
    /// 默认 terminal 输入目标。
    terminal_input_target: Option<TerminalSurfaceKind>,
    /// 可见 terminal surface 是否已经接管本帧键盘输入。
    terminal_surface_owns_input: bool,
    /// 默认 terminal 输入目标是否已启用 kitty keyboard protocol。
    terminal_kitty_keyboard_protocol: bool,
    /// input runtime 投回 AppEvent 后用于唤醒 UI。
    repaint_ctx: egui::Context,
    /// input runtime 投回 AppEvent 后使用的 FPS 控制器。
    repaint_controller: repaint_gate::RepaintController,
    /// 番茄钟是否启用。
    pomodoro_enabled: bool,
    /// 当前番茄钟阶段。
    pomodoro_phase: PomodoroPhase,
}

#[derive(Debug)]
struct LoadedDocument {
    /// File text read from disk.
    text: String,
    /// Heading outline parsed off the UI thread.
    outline_entries: Vec<MarkdownOutlineEntry>,
    /// Markdown preview blocks parsed off the UI thread.
    preview_blocks: Vec<markdown_preview::MarkdownBlock>,
}

/// Unique key for a pending terminal spawn request.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct TerminalSpawnKey {
    /// Workspace slot that will receive the host.
    index: usize,
    /// Workspace path captured at spawn time，用于切换目录后正确归位。
    workspace_path: PathBuf,
    /// Terminal surface to create for that workspace.
    kind: TerminalSurfaceKind,
    /// Agent slot when `kind` is Agent.
    agent_slot: AgentSlotId,
}

/// Returns a fast content hash for stale Markdown parse detection.
///
/// Example: `"abc"` and `"abcd"` -> different hash values.
fn markdown_text_hash(text: &str) -> u64 {
    xxhash_rust::xxh3::xxh3_64(text.as_bytes())
}

/// Agent grid location used by the terminal context menu.
#[derive(Clone, Copy)]
struct AgentGridMenuContext<'a> {
    /// Row containing the right-clicked Agent terminal.
    row_index: usize,
    /// Column containing the right-clicked Agent terminal.
    column_index: usize,
    /// Stable column id used by tab move actions.
    column_id: &'a str,
    /// Current Agent grid snapshot used by menu state.
    workspace: &'a AgentSurfaceSnapshot,
    /// Other workspaces available as subagent move targets.
    workspace_targets: &'a [(usize, String)],
}

/// Lightweight Agent surface state copied for one UI frame.
#[derive(Debug, Clone)]
struct AgentSurfaceSnapshot {
    /// Workspace Agent rows rendered in the center surface.
    agent_rows: Vec<data::AgentRowViewData>,
    /// Focused Agent grid cell used for keyboard routing.
    agent_focus: Option<data::AgentFocusViewData>,
    /// Subagents available as tabs in the Agent grid.
    subagents: Vec<data::SubagentViewData>,
    /// Main Agent implementation shown by the main tab.
    agent_kind: AgentKind,
    /// Stable main Agent id used by hooks and spotlight membership.
    agent_id: String,
    /// Optional main Agent model override.
    agent_model: Option<String>,
    /// Optional main Agent model provider override.
    agent_model_provider: Option<String>,
    /// Optional main Agent effort override.
    agent_effort: Option<String>,
    /// Optional main Agent fast-mode override.
    agent_fast_mode: Option<bool>,
    /// Optional main Agent working directory override.
    agent_work_dir: Option<PathBuf>,
    /// Optional main Agent Helix lookup directory.
    helix_work_dir: Option<PathBuf>,
    /// Main Agent session id shown in the tab menu.
    session_id: Option<String>,
    /// Main Agent activity shown by tab chrome.
    activity: WorkspaceActivity,
}

impl AgentSurfaceSnapshot {
    /// Copies only Agent surface fields out of a workspace.
    ///
    /// Example: workspace with large outline -> snapshot does not copy outline.
    fn from_workspace(workspace: &WorkspaceViewData) -> Self {
        Self {
            agent_rows: workspace.agent_rows.clone(),
            agent_focus: workspace.agent_focus,
            subagents: workspace.subagents.clone(),
            agent_kind: workspace.agent_kind,
            agent_id: workspace.agent_id.clone(),
            agent_model: workspace.agent_model.clone(),
            agent_model_provider: workspace.agent_model_provider.clone(),
            agent_effort: workspace.agent_effort.clone(),
            agent_fast_mode: workspace.agent_fast_mode,
            agent_work_dir: workspace.agent_work_dir.clone(),
            helix_work_dir: workspace.helix_work_dir.clone(),
            session_id: workspace.session_id.clone(),
            activity: workspace.activity,
        }
    }
}

/// Identifies the main agent or one named subagent.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum AgentSlotId {
    /// The workspace's original single agent.
    Main,
    /// A named secondary agent stored in the workspace sidecar.
    Subagent(String),
}

impl AgentSlotId {
    /// Returns whether this slot is the workspace main agent.
    fn is_main(&self) -> bool {
        matches!(self, Self::Main)
    }

    /// Converts a persisted column tab slot into the runtime slot id.
    fn from_column_slot(slot: &data::AgentColumnSlot) -> Self {
        match slot {
            data::AgentColumnSlot::Main => Self::Main,
            data::AgentColumnSlot::Subagent(id) => Self::Subagent(id.clone()),
        }
    }

    /// Converts this runtime slot id into the persisted column tab slot.
    fn to_column_slot(&self) -> data::AgentColumnSlot {
        match self {
            Self::Main => data::AgentColumnSlot::Main,
            Self::Subagent(id) => data::AgentColumnSlot::Subagent(id.clone()),
        }
    }
}

/// One Agent shown in the cross-workspace spotlight sidebar.
#[derive(Debug, Clone)]
struct SpotlightAgentEntry {
    /// Current workspace vector index used by terminal host routing.
    workspace_index: usize,
    /// Main or subagent slot rendered on the right.
    slot: AgentSlotId,
    /// Stable hook id persisted as spotlight membership.
    agent_id: String,
    /// Persisted priority where 1 sorts before 2 and 3.
    spotlight_level: u8,
    /// Human-readable Agent tab title.
    title: String,
    /// Workspace label shown below the Agent title.
    workspace_name: String,
    /// Last activity received from Agent hooks.
    activity: WorkspaceActivity,
    /// Whether the user explicitly stopped the underlying process.
    manually_stopped: bool,
    /// Runtime sequence assigned when this Agent most recently stopped.
    stopped_order: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum HelixOpenRequest {
    /// Open Helix at the current reviewer selection.
    ReviewerSelection,
    /// Open Helix for the active workspace root.
    WorkspaceRoot,
    /// Open Helix for a terminal-detected file target.
    TerminalFile(HelixLaunchSpec),
}

/// 终端输出点击来自哪个前端，用于选择完成后的导航方式。
///
/// 适用场景：同一后台路径分类服务 GUI 与 TUI。示例：TUI 文件 -> Helix 主视图。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TerminalOutputClickOrigin {
    /// egui terminal surface。
    Gui,
    /// 原生字符 TUI。
    Tui,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReviewerAdapterTask {
    /// Reload reviewer data.
    Reload,
    /// Refresh uncommitted rows and selected working-tree diff.
    RefreshUncommitted,
    /// Toggle full diff mode.
    ToggleFullDiff,
    /// Refresh dirty state for a repo row.
    RefreshRepoDirty(usize),
    /// Load files and diff for the current lightweight selection.
    EnsureSelectedGitData { row_budget: usize },
    /// Load another page of commits for the selected repo.
    LoadMoreSelectedRepoCommits { row_budget: usize },
    /// Select a diff viewer row.
    SelectDiffRow(usize),
    /// Select a row from a reviewer column.
    ClickRow {
        column: usize,
        row: usize,
        commit_row_budget: usize,
    },
    /// Jump between full diff change blocks.
    JumpFullBlock { reverse: bool },
    /// Move to previous reviewer item.
    PreviousItem,
    /// Move to next reviewer item.
    NextItem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReviewerAdapterTaskEffect {
    /// No extra UI work after replacing the adapter.
    None,
    /// Show reviewer reload success.
    Reloaded,
    /// Queue diff scroll sync after replacing the adapter.
    SyncDiffScroll,
}

#[derive(Debug)]
enum WorkspaceAddTaskResult {
    /// 已存在的 workspace，只需要切换过去。
    Existing {
        /// 任务启动时匹配到的 workspace 下标。
        index: usize,
        /// 任务启动时匹配到的 workspace 路径。
        path: PathBuf,
    },
    /// 新 workspace 已完成磁盘侧数据加载。
    New {
        /// 需要插入 UI 状态树的 workspace。
        workspace: Box<WorkspaceViewData>,
    },
}

#[derive(Debug)]
enum WorkspaceDirectoryChangeTaskResult {
    /// 选择的目录就是当前 workspace 目录。
    Unchanged {
        /// 任务启动时捕获的 workspace 下标。
        index: usize,
        /// 任务启动时捕获的 workspace 路径。
        old_path: PathBuf,
    },
    /// 目标目录已经在另一个 workspace 中。
    Existing {
        /// 已存在 workspace 在任务启动时的下标。
        index: usize,
        /// 已存在 workspace 在任务启动时的路径。
        path: PathBuf,
    },
    /// 目标目录已加载完成，可以刷新当前 workspace 的目录字段。
    Changed {
        /// 任务启动时捕获的 workspace 下标。
        index: usize,
        /// 任务启动时捕获的旧 workspace 路径。
        old_path: PathBuf,
        /// 新目录对应的目录派生渲染状态。
        directory: Box<WorkspaceViewData>,
    },
}

#[derive(Debug)]
enum FileMutationResult {
    /// Markdown file creation result.
    CreateMarkdown {
        index: usize,
        target: PathBuf,
        result: Result<(), String>,
    },
    /// Folder creation result.
    CreateFolder {
        index: usize,
        result: Result<(), String>,
    },
    /// File or folder rename result.
    Rename {
        index: usize,
        old_relative: PathBuf,
        new_relative: PathBuf,
        result: Result<(), String>,
    },
    /// File or directory deletion result.
    DeletePath {
        index: usize,
        path: PathBuf,
        is_dir: bool,
        result: Result<(), String>,
    },
}

#[derive(Debug)]
enum FileMutationTask {
    /// Create one Markdown file with prepared body text.
    CreateMarkdown {
        index: usize,
        absolute_dir: PathBuf,
        absolute_file: PathBuf,
        target: PathBuf,
        content: String,
    },
    /// Create one folder.
    CreateFolder { index: usize, absolute_dir: PathBuf },
    /// Rename one filesystem entry.
    Rename {
        index: usize,
        absolute: PathBuf,
        target: PathBuf,
        old_relative: PathBuf,
        new_relative: PathBuf,
    },
    /// Delete one file or directory.
    DeletePath {
        index: usize,
        path: PathBuf,
        absolute: PathBuf,
        is_dir: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReviewerScriptRunRequest {
    script: ReviewerScript,
    target: ReviewerBranchTarget,
}

impl DocumentState {
    fn is_dirty(&self) -> bool {
        if self.path.is_none() {
            return false;
        }
        let key = (
            self.text.as_ptr() as usize,
            self.text.len(),
            self.saved_text.as_ptr() as usize,
            self.saved_text.len(),
        );
        if let Some((k, dirty)) = self.dirty_cache.get()
            && k == key
        {
            return dirty;
        }
        let dirty = self.text != self.saved_text;
        self.dirty_cache.set(Some((key, dirty)));
        dirty
    }

    /// 文本可能原地改动之后调用（同地址同长度的改动不会让缓存键变化）。
    fn invalidate_dirty(&self) {
        self.dirty_cache.set(None);
    }
}

#[derive(Clone, PartialEq)]
enum AppDialog {
    /// Edit the model and provider defaults for one NMK workspace.
    NmkWorkspaceModels {
        /// Workspace that owns the settings.
        path: PathBuf,
        /// Editable settings. Save passes the draft through the app event queue.
        models: crate::gui::nmk_model::NmkWorkspaceModels,
    },
    /// Edit a field for the addressed node. Example: k2 -> change its model.
    NmkAgentSetting {
        /// Workspace that owns the terminal.
        path: PathBuf,
        /// Stable requirement, manager or worker ID.
        id: String,
        /// Setting selected in the terminal menu.
        field: app_nmk_terminal::NmkField,
        /// Current editable text until the user confirms.
        value: String,
    },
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
        next_mode: theme::ThemeMode,
    },
    AgentExitedAbnormally {
        exit: AgentProcessExit,
    },
    Help,
    Settings,
    About,
    CodexAuth,
    Message {
        title: String,
        message: String,
    },
}

/// workflow 删除确认弹窗中的删除目标。
#[derive(Clone, PartialEq)]
enum WorkflowDeleteTarget {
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
enum OutlineFavoriteScope {
    Global,
    Workspace,
}

/// 工作区控件提交给 drain 的操作，例如点击 Md 页签进入编辑器。
enum WorkspaceAction {
    Switch,
    ToggleFocus,
    Close,
    ChangeDirectory,
    SetMode(CenterMode),
    ExitReviewer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AgentTabAction {
    AddSubagentToColumn {
        column_id: String,
    },
    AddRow {
        row_index: usize,
    },
    AddColumn {
        row_index: usize,
    },
    CloseRow {
        row_index: usize,
    },
    CloseColumn {
        row_index: usize,
        column_index: usize,
    },
    CloseSubagent {
        id: String,
    },
    CollapseRow {
        row_index: usize,
    },
    CollapseOtherRows {
        row_index: usize,
    },
    CollapseColumn {
        row_index: usize,
        column_index: usize,
    },
    CollapseOtherColumns {
        row_index: usize,
        column_index: usize,
    },
    EqualizeColumns {
        row_index: usize,
    },
    EqualizeRows,
    /// 启动保留在界面中的停止态 Agent。
    Start(AgentSlotId),
    /// 立即停止 Agent 进程但保留 tab 和会话配置。
    Stop(AgentSlotId),
    /// Adds an Agent to spotlight or changes its priority level.
    SetSpotlightLevel(AgentSlotId, u8),
    /// Removes one Agent from the cross-workspace spotlight browser.
    RemoveSpotlight(AgentSlotId),
    Restart(AgentSlotId),
    Switch {
        slot: AgentSlotId,
        next_kind: AgentKind,
    },
    SetModel {
        slot: AgentSlotId,
        model: String,
    },
    SetModelProvider {
        slot: AgentSlotId,
        model_provider: String,
    },
    SetEffort {
        slot: AgentSlotId,
        effort: Option<String>,
    },
    SetFastMode {
        slot: AgentSlotId,
        fast_mode: Option<bool>,
    },
    SetWorkDir {
        slot: AgentSlotId,
        work_dir: String,
    },
    SetHelixWorkDir {
        slot: AgentSlotId,
        work_dir: String,
    },
    RenameSubagent {
        id: String,
        name: String,
    },
    CopySessionId(String),
    SetMarkdownOutlineCollapsed(bool),
    MoveSubagentLeft {
        row_index: usize,
        column_id: String,
        id: String,
    },
    MoveSubagentRight {
        row_index: usize,
        column_id: String,
        id: String,
    },
    MoveSubagentToHead {
        row_index: usize,
        column_id: String,
        id: String,
    },
    MoveSubagentToTail {
        row_index: usize,
        column_id: String,
        id: String,
    },
    MoveSubagentToLeftColumn {
        row_index: usize,
        column_index: usize,
        id: String,
    },
    MoveSubagentToRightColumn {
        row_index: usize,
        column_index: usize,
        id: String,
    },
    MoveSubagentToUpperRow {
        row_index: usize,
        column_index: usize,
        id: String,
    },
    MoveSubagentToLowerRow {
        row_index: usize,
        column_index: usize,
        id: String,
    },
    MoveSubagentToWorkspace {
        id: String,
        target_index: usize,
    },
}

#[derive(Clone, PartialEq)]
enum ReviewerDialog {
    Message {
        title: String,
        message: String,
    },
    Dirty {
        repo: ReviewerBranchTarget,
        message: String,
    },
    BranchList {
        repo: ReviewerBranchTarget,
        current: String,
        branches: Vec<BranchInfo>,
        selected: usize,
        filter: String,
        visible: Vec<usize>,
    },
    BranchConfirm {
        repo: ReviewerBranchTarget,
        current: String,
        branch: BranchInfo,
    },
    ScriptConfirm {
        request: ReviewerScriptRunRequest,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UiCommand {
    CloseTopLayer,
    ToggleAppFullscreen,
    MoveAgentFocus(AgentFocusMove),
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
    TranslateAgentInput,
    ApplyAgentInputTranslation,
    ToggleExtraTools,
    ToggleRecentAgentHelixTargets,
    AgentMarkdownShortcut,
    ToggleMarkdownEditorPreview,
    SetCenterMode(CenterMode),
    ToggleReviewerHelix,
    OpenReviewerRoute,
    ExitReviewerRoute,
    AddWorkspace,
    OpenSettings,
    SwitchActiveWorkspace,
    SwitchInactiveWorkspace,
    SelectAgentSlot(usize),
    Reviewer(ReviewerCommand),
}

/// Direction for keyboard-driven Agent grid focus movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AgentFocusMove {
    /// Move to the previous visible column in the focused row.
    Left,
    /// Move to the next visible column in the focused row.
    Right,
    /// Move to the previous visible row, keeping the column when possible.
    Up,
    /// Move to the next visible row, keeping the column when possible.
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReviewerCommand {
    PreviousColumn,
    NextColumn,
    PreviousItem,
    NextItem,
    JumpPreviousBlock,
    JumpNextBlock,
    CopySelectionToAgent,
    CopyDiffToAgent,
    Reload,
    ToggleFullDiff,
    OpenBranchDialog,
}

impl eframe::App for GsdvGuiApp {
    /// Flush accepted work before the runtime closes, e.g. a provider switch immediately before quit.
    fn on_exit(&mut self) {
        self.flush_workspace_store_on_exit();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::bg().to_normalized_gamma_f32()
    }

    /// 截图调试命令注入的输入：每帧并入一批（与真实指针事件走同一条 egui 输入路径）。
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(batch) = self.debug_input.pop_front() {
            raw_input.events.extend(batch);
            ctx.request_repaint();
        }
    }

    /// eframe 0.37：每遍 `ui` 之前调用；窗口隐藏时只调这个（不绘制）。
    ///
    /// 只消费已排队事件、不等待；隐藏时状态照样推进。
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::gui::perf_log::count("app.logic");
        let logic_started_at = Instant::now();
        self.app_repaint_ctx = Some(ctx.clone());
        self.process_logic_events(ctx);
        self.frame_stats.add_logic(logic_started_at.elapsed());
    }

    /// eframe 0.37：绘制。第一遍等到帧时间片（期间继续消费事件），multipass 后续遍不等待。
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ui_started_at = Instant::now();
        let ctx = ui.ctx().clone();
        if ctx.current_pass_index() == 0 {
            self.frame_stats.begin_frame(frame.info().cpu_usage);
        }
        self.last_paint_gate_wait = Duration::ZERO;
        crate::gui::perf_log::count("app.update");
        crate::gui::perf_log::count(runtime_max_fps_label(self.runtime_settings.max_frame_rate));
        log_egui_repaint_causes(&ctx);
        self.enqueue_consumed_frame_shortcuts(&ctx);
        self.process_update_events(&ctx);
        self.process_workspace_store_writer(&ctx);
        self.sync_live_panel_view();
        self.paint_update_frame(ui);
        self.process_agent_input_translation_auto_trigger();
        self.finish_update_frame(&ctx);
        self.frame_stats
            .end_frame(&ctx, ui_started_at.elapsed(), self.last_paint_gate_wait);
    }
}

impl GsdvGuiApp {
    /// Converts frame-level shortcuts into AppEvents after consuming raw egui input.
    fn enqueue_consumed_frame_shortcuts(&self, ctx: &egui::Context) {
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F11)) {
            self.queue_app_event(AppEvent::InputUiCommand(UiCommand::ToggleAppFullscreen));
        }
    }

    /// Runs egui layout and paint for the current immutable app state.
    fn paint_update_frame(&mut self, root: &mut egui::Ui) {
        crate::gui::perf_log::count("app.paint_frame");
        let ctx = &root.ctx().clone();
        let paint_started_at = Instant::now();
        self.render_dirty = false;
        self.rendering_frame = true;
        // Only a composer painted during this pass can anchor its translation.
        self.active_agent_terminal_rect = None;

        if self.router.current().spotlight {
            let mut exit_requested = false;
            Panel::bottom("window_bottombar")
                .exact_size(BOTTOM_BAR_HEIGHT)
                .frame(bottom_bar_frame())
                .show(root, |ui| self.bottom_bar(ui));
            let spotlight_sidebar_width = if self.spotlight_sidebar_collapsed {
                app_spotlight::SPOTLIGHT_COLLAPSED_SIDEBAR_WIDTH
            } else {
                app_spotlight::SPOTLIGHT_SIDEBAR_WIDTH
            };
            Panel::left("spotlight_agent_sidebar")
                .exact_size(spotlight_sidebar_width)
                .frame(
                    Frame::new()
                        .fill(Color32::from_rgb(0x11, 0x18, 0x21))
                        .stroke(Stroke::new(1.0, Color32::from_rgb(0x29, 0x36, 0x46))),
                )
                .show(root, |ui| {
                    exit_requested = self.spotlight_sidebar(ui);
                });
            CentralPanel::default()
                .frame(Frame::new().fill(Color32::from_rgb(0x0B, 0x10, 0x16)))
                .show(root, |ui| self.spotlight_agent_surface(ui));
            if exit_requested {
                self.queue_app_event(AppEvent::SetSpotlight(false));
            }
        } else {
            Panel::bottom("window_bottombar")
                .exact_size(BOTTOM_BAR_HEIGHT)
                .frame(bottom_bar_frame())
                .show(root, |ui| self.bottom_bar(ui));

            if !self.app_fullscreen {
                let workspace_rail_width = if self.rail_collapsed {
                    COMPACT_WORKSPACE_RAIL_WIDTH
                } else {
                    WORKSPACE_RAIL_WIDTH
                };
                Panel::left("workspace_rail")
                    .exact_size(workspace_rail_width)
                    .frame(panel_frame())
                    .show(root, |ui| self.workspace_rail(ui));

                if self
                    .current_workspace()
                    .is_some_and(|workspace| !workspace.nmk.enabled)
                    && self.router.current().route == Route::Workspace
                {
                    let outline_collapsed = self
                        .current_workspace()
                        .is_some_and(|workspace| workspace.outline_panel_collapsed);
                    let outline_width = if outline_collapsed {
                        COLLAPSED_OUTLINE_WIDTH
                    } else {
                        184.0
                    };
                    let frame = if outline_collapsed {
                        collapsed_outline_panel_frame()
                    } else {
                        panel_frame()
                    };
                    Panel::left("outline_panel")
                        .exact_size(outline_width)
                        .frame(frame)
                        .show(root, |ui| self.outline_panel(ui));
                }
            }

            CentralPanel::default()
                .frame(panel_frame())
                .show(root, |ui| self.center_panel(ui));
        }

        self.paint_layers(ctx);
        self.toast_overlay(ctx);
        self.bottom_bar_overlay(ctx);
        self.rendering_frame = false;
        crate::gui::perf_log::duration_us("app.paint_frame_us", paint_started_at.elapsed());
    }

    /// 一帧画完：记录帧时间，按事件循环给出的最近截止时间安排下一次 update。
    ///
    /// 绘制中又标脏（`render_dirty`）、预算用完仍有积压、定时器、业务截止时间
    /// 都汇总成一个唤醒，经 FPS 闸门交给 egui。
    fn finish_update_frame(&mut self, ctx: &egui::Context) {
        let Some(mut event_loop) = self.event_loop.take() else {
            self.schedule_next_update(ctx);
            return;
        };
        // 绘制可能改变截止时间（例如新 toast）：画完再登记一次。
        if let Some(delay) = self.next_update_delay() {
            event_loop.wake_at(Instant::now() + delay);
        }
        self.event_frames.end_ui(&mut event_loop, self.render_dirty);
        self.event_loop = Some(event_loop);
    }

    fn current_workspace(&self) -> Option<&WorkspaceViewData> {
        self.workspaces.get(self.active_workspace())
    }

    fn current_workspace_mut(&mut self) -> Option<&mut WorkspaceViewData> {
        self.workspaces
            .get_mut(self.router.current().workspace_index)
    }

    /// Returns the configured lower bound between application-driven frames.
    fn max_repaint_interval(&self) -> Duration {
        max_frame_rate_interval(self.runtime_settings.max_frame_rate)
    }

    /// 请求一次完整 UI repaint，适用于可见状态已经变脏的场景。
    fn request_app_repaint(&mut self) {
        crate::gui::perf_log::count("app.request_repaint");
        self.mark_render_dirty();
    }

    /// 通过无参 FPS 闸门请求一次 egui 唤醒。
    fn request_repaint(&self) {
        crate::gui::perf_log::count("app.request_repaint_gate");
        let Some(ctx) = self.app_repaint_ctx.as_ref() else {
            crate::gui::perf_log::count("app.request_repaint_no_ctx");
            return;
        };
        self.repaint_controller.request_repaint(ctx);
    }

    /// 标记完整 UI frame 已变脏，并调度下一次允许的 repaint。
    fn mark_render_dirty(&mut self) {
        crate::gui::perf_log::count("app.mark_render_dirty");
        self.render_dirty = true;
        if !self.rendering_frame {
            self.schedule_dirty_render();
        }
    }

    /// 唤醒 UI，让 FPS 闸门决定具体 repaint 时间。
    fn schedule_dirty_render(&self) {
        crate::gui::perf_log::count("app.schedule_dirty_render");
        self.request_repaint();
    }

    /// 调度没有原生事件唤醒的 route 和后台工作。
    fn schedule_next_update(&self, ctx: &egui::Context) {
        crate::gui::perf_log::count("app.schedule_next_update");
        if let Some(duration) = self.next_update_delay() {
            crate::gui::perf_log::count("app.schedule_timed_update.next");
            self.schedule_timed_update(ctx, duration);
        }
    }

    /// 最近一个业务截止时间（store debounce、fs watch、watchdog、toast、番茄钟等）。
    ///
    /// GUI 与 TUI 共用：到点后由 `enqueue_update_events` 把到期项转成 AppEvent。
    fn next_update_delay(&self) -> Option<Duration> {
        let mut next = self.screenshot_request_poll_enabled.then(|| {
            crate::gui::perf_log::count("app.next_update.screenshot_poll");
            duration_until_due(
                self.last_screenshot_request_poll,
                SCREENSHOT_REQUEST_POLL_INTERVAL,
            )
        });
        let fs_watch = self.next_fs_watch_dirty_delay();
        count_next_update_candidate("app.next_update.fs_watch", fs_watch);
        next = min_optional_duration(next, fs_watch);
        let workspace_store = self.next_workspace_store_save_delay();
        count_next_update_candidate("app.next_update.workspace_store", workspace_store);
        next = min_optional_duration(next, workspace_store);
        let busy_watchdog = self.next_agent_busy_watchdog_delay();
        count_next_update_candidate("app.next_update.busy_watchdog", busy_watchdog);
        next = min_optional_duration(next, busy_watchdog);
        let theme_restart = self.next_pending_agent_theme_restart_delay();
        count_next_update_candidate("app.next_update.theme_restart", theme_restart);
        next = min_optional_duration(next, theme_restart);
        let translation = self.next_agent_input_translation_delay();
        count_next_update_candidate("app.next_update.translation", translation);
        next = min_optional_duration(next, translation);
        let live_panel = self.next_live_panel_tick_delay();
        count_next_update_candidate("app.next_update.live_panel", live_panel);
        next = min_optional_duration(next, live_panel);
        let toast = self.next_toast_expiration_delay();
        count_next_update_candidate("app.next_update.toast", toast);
        next = min_optional_duration(next, toast);
        let pomodoro_state = self.next_pomodoro_state_delay();
        count_next_update_candidate("app.next_update.pomodoro_state", pomodoro_state);
        next = min_optional_duration(next, pomodoro_state);
        let pomodoro = self.next_pomodoro_delay();
        count_next_update_candidate("app.next_update.pomodoro", pomodoro);
        next = min_optional_duration(next, pomodoro);
        let extra_tools = self.next_extra_tools_delay();
        count_next_update_candidate("app.next_update.extra_tools", extra_tools);
        min_optional_duration(next, extra_tools)
    }

    /// 调度业务 deadline 唤醒，最终 repaint 仍由无参 FPS 闸门消费。
    fn schedule_timed_update(&self, ctx: &egui::Context, duration: Duration) {
        crate::gui::perf_log::count("app.schedule_timed_update");
        // 触发条件：store debounce、poll、动画等业务 deadline 尚未到期。
        // 不能直接走 request_repaint：否则会按 FPS 空转等待长 deadline。
        // 防止回归：后台空闲时仍以 30fps 唤醒导致风扇升高。
        self.repaint_controller
            .request_timed_update(ctx, duration.max(self.max_repaint_interval()));
    }

    /// 判断番茄钟状态机是否需要进入事件队列。
    fn pomodoro_state_event_due(&self) -> bool {
        self.desired_pomodoro_overlay() != self.current_pomodoro_overlay()
            || self
                .next_pomodoro_state_delay()
                .is_some_and(|delay| delay.is_zero())
    }

    /// 返回番茄钟状态机的最近截止时间，不包含纯动画帧。
    fn next_pomodoro_state_delay(&self) -> Option<Duration> {
        if !self.runtime_settings.pomodoro_enabled {
            return None;
        }
        let now = Instant::now();
        let elapsed = now.duration_since(self.pomodoro.phase_started_at);
        match self.pomodoro.phase {
            PomodoroPhase::Working => {
                Some(pomodoro_work_duration(&self.runtime_settings).saturating_sub(elapsed))
            }
            PomodoroPhase::WaitingForRestQuiet => {
                Some(POMODORO_REST_QUIET_DURATION.saturating_sub(elapsed))
            }
            PomodoroPhase::Resting => {
                Some(pomodoro_rest_duration(&self.runtime_settings).saturating_sub(elapsed))
            }
            PomodoroPhase::ReadyToWork => None,
            PomodoroPhase::ReturningToWork => {
                Some(POMODORO_RETURN_TO_WORK_DURATION.saturating_sub(elapsed))
            }
        }
    }

    /// 返回番茄钟计时器或动画需要的最近唤醒时间。
    fn next_pomodoro_delay(&self) -> Option<Duration> {
        if !self.runtime_settings.pomodoro_enabled {
            return None;
        }
        let now = Instant::now();
        match self.pomodoro.phase {
            PomodoroPhase::Working => {
                let total = pomodoro_work_duration(&self.runtime_settings);
                let elapsed = now.duration_since(self.pomodoro.phase_started_at);
                let peek_at = total.mul_f32(pomodoro_warning_progress(&self.runtime_settings));
                if elapsed >= peek_at {
                    Some(POMODORO_ANIMATION_FRAME)
                } else {
                    Some(peek_at.saturating_sub(elapsed))
                }
            }
            PomodoroPhase::WaitingForRestQuiet
            | PomodoroPhase::Resting
            | PomodoroPhase::ReadyToWork
            | PomodoroPhase::ReturningToWork => Some(POMODORO_ANIMATION_FRAME),
        }
    }

    /// 返回 Busy Agent 无输出自动继续的最近唤醒时间。
    fn next_agent_busy_watchdog_delay(&self) -> Option<Duration> {
        let now = Instant::now();
        let delay = agent_busy_auto_go_delay(&self.runtime_settings);
        self.workspaces
            .iter()
            .enumerate()
            .flat_map(|(index, workspace)| {
                agent_slots_for_workspace(workspace)
                    .into_iter()
                    .filter_map(move |slot| {
                        if self.agent_slot_activity(index, &slot) != WorkspaceActivity::Busy {
                            return None;
                        }
                        self.agent_busy_watchdogs
                            .get(index)
                            .and_then(|states| states.get(&slot))
                            .and_then(|state| state.next_due_delay(now, delay))
                    })
            })
            .min()
    }

    /// 返回 workspace store writer 的最近合并保存时间。
    fn next_workspace_store_save_delay(&self) -> Option<Duration> {
        self.workspace_store_dirty_at.map(|dirty_at| {
            let save_at = dirty_at + WORKSPACE_STORE_SAVE_DEBOUNCE;
            save_at
                .max(self.workspace_store_retry_at.unwrap_or(save_at))
                .saturating_duration_since(Instant::now())
        })
    }

    /// 返回主题变化触发的 Agent 延迟重启最近时间。
    fn next_pending_agent_theme_restart_delay(&self) -> Option<Duration> {
        let now = Instant::now();
        self.pending_agent_theme_restarts
            .iter()
            .filter_map(|pending| pending.map(|deadline| deadline.saturating_duration_since(now)))
            .min()
    }

    /// 返回 Agent 输入自动翻译 idle 检查的最近唤醒时间。
    fn next_agent_input_translation_delay(&self) -> Option<Duration> {
        if !self.runtime_settings.agent_input_translation_auto_trigger {
            return None;
        }
        let watch = self.agent_input_translation_watch.as_ref()?;
        let now = Instant::now();
        let idle = now.saturating_duration_since(watch.changed_at);
        if idle < AGENT_INPUT_TRANSLATION_IDLE_DEBOUNCE {
            return Some(AGENT_INPUT_TRANSLATION_IDLE_DEBOUNCE - idle);
        }
        let key = (watch.workspace_index, watch.agent_slot.clone());
        self.agent_input_translation_in_flight
            .contains_key(&key)
            .then_some(AGENT_INPUT_TRANSLATION_IDLE_DEBOUNCE)
    }

    /// 安排最早提示的过期唤醒，例如两条提示剩余 1 秒、3 秒时返回 1 秒。
    fn next_toast_expiration_delay(&self) -> Option<Duration> {
        // 每个 Toast 的寿命相同，按打开顺序遍历时首项即最早到期。
        let (_, first) = self.toasts().next()?;
        Some(app_notifications::TOAST_LIFETIME.saturating_sub(first.created_at.elapsed()))
    }

    /// 查找活动工作区的终端抽屉，例如切换到无抽屉的工作区 -> false。
    fn workspace_terminal_drawer_is_open(&self) -> bool {
        self.layer(LayerKind::Terminal).is_some()
    }

    /// 查找活动工作区的 Helix 抽屉，例如打开 diff 的文件 -> true。
    fn reviewer_helix_drawer_is_open(&self) -> bool {
        self.layer(LayerKind::Helix).is_some()
    }
}

/// 返回运行时 FPS 配置日志桶，适用于确认内存设置是否等于 store。
fn runtime_max_fps_label(max_frame_rate: u16) -> &'static str {
    match max_frame_rate {
        0..=15 => "app.max_fps_le_15",
        16..=30 => "app.max_fps_16_30",
        31..=60 => "app.max_fps_31_60",
        61..=120 => "app.max_fps_61_120",
        _ => "app.max_fps_gt_120",
    }
}

/// 记录存在的定时唤醒候选，适用于定位 UI 空转来源。
fn count_next_update_candidate(label: &'static str, duration: Option<Duration>) {
    if duration.is_some() {
        crate::gui::perf_log::count(label);
    }
}

/// 记录 egui 自己声明的 repaint 原因，适用于定位绕过 app gate 的 repaint。
fn log_egui_repaint_causes(ctx: &egui::Context) {
    if !crate::gui::perf_log::enabled() {
        return;
    }
    let causes = ctx.repaint_causes();
    if causes.is_empty() {
        return;
    }
    crate::gui::perf_log::count("egui.repaint_causes");
    for cause in &causes {
        crate::gui::perf_log::count(egui_repaint_cause_label(cause));
    }
    let message = causes
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" | ");
    crate::gui::perf_log::note_throttled("egui.repaint_causes", Duration::from_secs(1), &message);
}

/// 把 egui repaint cause 粗分桶，适用于保持主 perf 日志可聚合。
fn egui_repaint_cause_label(cause: &egui::RepaintCause) -> &'static str {
    if cause.file.contains("/src/gui/") || cause.file.starts_with("src/gui/") {
        return "egui.repaint_cause.gsdv_gui";
    }
    if cause.file.contains("/egui-") {
        return "egui.repaint_cause.egui";
    }
    if cause.file.contains("/eframe-") {
        return "egui.repaint_cause.eframe";
    }
    "egui.repaint_cause.other"
}

#[cfg(test)]
#[path = "app_test.rs"]
mod app_test;
#[cfg(test)]
#[path = "event_loop_test.rs"]
mod event_loop_test;
