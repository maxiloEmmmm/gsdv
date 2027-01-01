use gsdv_core::workspace::controller as shared;
use gsdv_core::workspace::remote::RemoteClipboard;
use shared::AppEvent as WorkspaceEvent;
use shared::lifecycle::*;
use shared::{AppLayer, ScopedLayer};
use shared::{
    FileCheckMode, MarkdownOutlinePanelResult, PomodoroPhase, PomodoroState, Toast, WorkspaceId,
};
type AppEventSender = uiloop::Sender<AppEvent>;
/// Layers that take desktop input: passive Pomodoro, toasts and the Alt toolbar never do.
const INPUT_LAYERS: shared::LayerMask = shared::LayerMask::all_except(&[
    LayerKind::Pomodoro,
    LayerKind::Toast,
    LayerKind::WorkspaceActions,
]);
use shared::LayerKind;
/// GUI render state of one workspace's open Markdown, stored in `GsdvGuiApp::docs` by `WorkspaceId`.
///
/// Core `DocumentState` owns the text; this owns everything derived from it for egui.
/// Example: preview of `docs/a.md` -> `markdown_preview_blocks` + cached heading offsets.
#[derive(Default)]
struct DesktopDocument {
    /// Selection, undo baseline and scroll of the Markdown editor.
    editor: egui_kit::components::markdown_editor::MarkdownEditorState,
    /// Parsed preview blocks of the current text.
    markdown_preview_blocks: Vec<markdown_preview::MarkdownBlock>,
    /// Laid-out block positions for the current width; `None` until the next preview pass.
    markdown_preview_metrics: Option<markdown_preview::MarkdownRenderMetrics>,
    /// Live chart and diagram blocks of the preview.
    markdown_charts: markdown_chart::MarkdownCharts,
    /// Typeset formulas of the preview (by formula ordinal).
    markdown_math: markdown_math::MarkdownMath,
    /// Typeset ```tikz pictures of the preview (by picture ordinal; a TeX document of its own).
    markdown_tikz: markdown_math::MarkdownMath<tikz_picture::Picture>,
    /// Compiled ```typst blocks of the preview (by block ordinal; each block is a Typst document of its own).
    markdown_typst: markdown_math::MarkdownMath<typst_doc::TypstDoc>,
    /// Shared scroll offset of the editor and preview.
    markdown_scroll_y: f32,
    /// Where the documents shown before were left, by file, e.g. docs/a.md -> 480.
    markdown_scroll_of: BTreeMap<PathBuf, f32>,
    /// The visible page (width, height) the cached preview block positions were measured for: text
    /// follows its width, a figure's window its height.
    markdown_preview_metrics_page: egui::Vec2,
    /// Preview y offset of each outline heading, for outline jumps.
    markdown_preview_heading_offsets: Vec<f32>,
    /// Largest preview scroll offset at the current layout.
    markdown_preview_max_scroll_y: f32,
    /// Largest editor scroll offset at the current layout.
    markdown_editor_max_scroll_y: f32,
}
type DocumentState = shared::DocumentState;
use crate::workspace::agent::{AgentKind, AgentLaunchConfig};
use crate::workspace::data::{
    self, AppLanguage, CenterMode, FontSettings, InitialGuiData, NetworkSettings, OutlineNode,
    RuntimeSettings, WorkspaceActivity, WorkspaceViewData,
};
use crate::workspace::figure_click;
use crate::workspace::fonts::SystemFontEntry;
use crate::workspace::i18n;
use crate::workspace::local_image;
use crate::workspace::markdown_chart;
use crate::workspace::markdown_diagram::{self, FigureSpace};
use crate::workspace::markdown_math;
use crate::workspace::markdown_preview;
use crate::workspace::math_raster;
use crate::workspace::math_service;
#[cfg(test)]
use crate::workspace::outline::tree_row_content_width_from_label_width;
use crate::workspace::outline::{
    OutlineAction, collapse_outline_to_first_level, outline_path_is_global,
    recent_markdown_outline_dialog_content, recent_markdown_outline_nodes,
    render_favorite_outline_node, render_outline_node, toggle_path_in_set,
};
use crate::workspace::reference_link;
use crate::workspace::repaint_gate;
use crate::workspace::terminal_host::{
    DesktopTerminal, GuiTerminalHost, HelixLaunchSpec, InputRoute, TerminalInputShortcutScope,
    TerminalOutputClick, TerminalSurfaceKind, agent_input_bytes_from_events_with_kitty_protocol,
};
use crate::workspace::theme;
use crate::workspace::tikz_picture;
use crate::workspace::typst_component;
use crate::workspace::typst_doc;
use crate::workspace::typst_process;
use crate::workspace::typst_sidecar;
use crate::workspace::workflow::{
    WorkflowMutationRequest, WorkflowProjectNode, WorkflowSelectionTarget, WorkflowStepNode,
    WorkflowTaskNode, WorkflowTree, workflow_project_state_key, workflow_projects,
    workflow_projects_for_display, workflow_root_missing, workflow_steps_for_display,
    workflow_tasks_for_display, workflow_trees_for_display,
};
use gsdv_core::workspace::agent_slots::AgentSlotId;
use gsdv_core::workspace::markdown_outline::MarkdownOutlineEntry;
use gsdv_core::workspace::model::*;
use gsdv_core::workspace::nmk::RuntimeEvent;

use eframe::egui::text_edit::{TextEditOutput, TextEditState};
use eframe::egui::{
    self, Align, Align2, CentralPanel, Color32, CornerRadius, Frame, Layout, Margin, Panel, Rect,
    RichText, ScrollArea, Sense, Stroke, Ui, Vec2,
};
use egui_extras::{Size, StripBuilder};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[path = "app_overlay.rs"]
mod app_overlay;

#[path = "app_agent_menu.rs"]
mod app_agent_menu;
use app_agent_menu::menu_rows;
#[path = "app_quick.rs"]
mod app_quick;
#[path = "app_quick_tiles.rs"]
mod app_quick_tiles;
#[path = "app_unsaved.rs"]
mod app_unsaved;

#[path = "app_dialog_forms.rs"]
mod app_dialog_forms;
#[path = "app_dialogs.rs"]
mod app_dialogs;
#[path = "app_settings.rs"]
mod app_settings;

#[path = "app_nmk.rs"]
mod app_nmk;
#[path = "app_nmk_doc.rs"]
mod app_nmk_doc;
#[path = "app_nmk_edit.rs"]
mod app_nmk_edit;
#[path = "app_nmk_keys.rs"]
mod app_nmk_keys;
#[path = "app_nmk_menu.rs"]
mod app_nmk_menu;
#[path = "app_nmk_ns_tabs.rs"]
mod app_nmk_ns_tabs;
#[path = "app_nmk_overview.rs"]
mod app_nmk_overview;
#[path = "app_nmk_pause.rs"]
mod app_nmk_pause;
#[path = "app_nmk_rows.rs"]
mod app_nmk_rows;
#[path = "app_nmk_settings.rs"]
mod app_nmk_settings;
#[path = "app_nmk_side.rs"]
mod app_nmk_side;
#[path = "app_nmk_terminal_ui.rs"]
mod app_nmk_terminal;
#[cfg(target_os = "macos")]
#[path = "macos_quit.rs"]
mod macos_quit;

#[path = "app_live_panel.rs"]
mod app_live_panel;

#[path = "app_document.rs"]
mod app_document;

#[path = "app_events.rs"]
mod app_events;

#[path = "app_effects.rs"]
mod app_effects;

#[path = "app_commands.rs"]
mod app_commands;

#[path = "app_extra_tools.rs"]
mod app_extra_tools;

#[path = "app_agent.rs"]
mod app_agent;

#[path = "app_chrome.rs"]
mod app_chrome;
use app_chrome::*;

#[path = "app_fonts.rs"]
mod app_fonts;
use app_fonts::*;

#[path = "app_helpers.rs"]
mod app_helpers;
use app_helpers::*;

#[path = "app_input.rs"]
mod app_input;
use app_input::process_input_runtime_request;
#[path = "app_markdown.rs"]
mod app_markdown;

#[path = "app_local_image.rs"]
mod app_local_image;

#[path = "app_markdown_chart.rs"]
mod app_markdown_chart;

#[path = "app_markdown_math.rs"]
mod app_markdown_math;

#[path = "app_markdown_tikz.rs"]
mod app_markdown_tikz;

#[path = "app_markdown_typst.rs"]
mod app_markdown_typst;

use app_markdown::*;
use gsdv_core::workspace::chart_deps;

#[path = "app_notifications.rs"]
mod app_notifications;

#[path = "app_pomodoro.rs"]
mod app_pomodoro;

#[path = "app_shell_ui.rs"]
mod app_shell_ui;

#[path = "app_spotlight.rs"]
mod app_spotlight;

#[path = "app_screenshot.rs"]
mod app_screenshot;

#[path = "app_terminal_ui.rs"]
mod app_terminal_ui;

#[path = "app_workspace.rs"]
mod app_workspace;

#[path = "app_store.rs"]
mod app_store;

#[path = "app_store_banner.rs"]
mod app_store_banner;

#[path = "app_tasks.rs"]
mod app_tasks;

#[path = "app_workflow.rs"]
mod app_workflow;

#[path = "app_workflow_columns.rs"]
mod app_workflow_columns;

#[cfg(test)]
use app_input::{agent_tab_own_shortcut_pressed, read_ui_command};

const POMODORO_CAT_SIZE: Vec2 = Vec2::new(220.0, 220.0);

pub fn run() -> eframe::Result<()> {
    crate::workspace::frame_stats::mark_process_start();
    configure_platform_about_metadata();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: crate::workspace::gpu::wgpu_options(),
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1560.0, 980.0])
            .with_min_inner_size([1280.0, 800.0])
            .with_title("gsdv")
            .with_icon(app_icon_data()),
        ..Default::default()
    };

    let samples = u32::from(options.multisampling);
    let result = eframe::run_native(
        "gsdv",
        options,
        Box::new(move |cc| {
            #[cfg(target_os = "macos")]
            macos_quit::install();
            Ok(new_app(cc, samples))
        }),
    );
    if let Err(eframe::Error::Wgpu(error)) = &result {
        crate::workspace::gpu::report_startup_failure(&error.to_string());
    }
    result
}

/// 按 store（`GSDV_STORE_PATH`）、命令行参数与系统字体建好完整的桌面 app；`run` 与 GUI E2E（egui_kittest
/// `build_eframe`）共用这一个入口。`samples` 是渲染目标的 MSAA 采样数。
///
/// 示例：`new_app(cc, 0)` -> 带 store 里全部工作区、已接上后台服务的 `GsdvGuiApp`。
pub fn new_app(cc: &eframe::CreationContext<'_>, samples: u32) -> Box<dyn eframe::App> {
    let agent_launch = AgentLaunchConfig::resolve();
    let system_fonts = scan_system_fonts();
    let mut font_settings = if data::has_saved_font_settings() {
        data::load_font_settings()
    } else {
        let font_settings = initial_font_settings(&system_fonts);
        // An unreadable store refuses the write; the banner already says nothing is saved.
        let _ = data::save_font_settings(&font_settings);
        font_settings
    };
    if normalize_font_settings(&mut font_settings, &system_fonts) {
        let _ = data::save_font_settings(&font_settings);
    }
    theme::configure(&cc.egui_ctx);
    // 行内公式的占位字符（strut）由它出字形；Lowest 优先级，只认自己的字体族。
    cc.egui_ctx
        .add_glyph_rasterizer(crate::workspace::math_inline::strut_rasterizer());
    if let Some(theme_mode) = data::load_theme_mode() {
        theme::set_mode(&cc.egui_ctx, theme_mode);
    }
    let data = data::load_initial_gui_data(agent_launch.kind);
    apply_runtime_fonts(&cc.egui_ctx, &font_settings);
    let mut app =
        GsdvGuiApp::new_with_font_settings(data, agent_launch, font_settings, system_fonts);
    i18n::apply_component_locale(&cc.egui_ctx, app.ctl.app_language);
    app.attach_frontend_runtime(&cc.egui_ctx);
    app.start_chart_gpu(cc.wgpu_render_state.as_ref(), samples);
    app.lens_renderer = cc
        .wgpu_render_state
        .clone()
        .map(|state| super::gravity_lens::LensRenderer::new(state, samples));
    Box::new(app)
}

#[cfg(target_os = "macos")]
fn configure_platform_about_metadata() {
    macos_about::configure();
}

#[cfg(not(target_os = "macos"))]
fn configure_platform_about_metadata() {}

fn app_icon_data() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../../assets/gsdv-icon.png"))
        .expect("embedded gsdv app icon must be a valid PNG")
}

/// 启动 input runtime，独立消费 egui 原生输入快照。
fn spawn_input_runtime(
    runtime_handle: tokio::runtime::Handle,
    app_event_tx: AppEventSender,
) -> tokio::sync::mpsc::UnboundedSender<InputRuntimeRequest> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<InputRuntimeRequest>();
    gsdv_core::task::spawn_on(&runtime_handle, async move {
        while let Some(request) = rx.recv().await {
            let events = process_input_runtime_request(request);
            if events.is_empty() {
                continue;
            }
            for event in events {
                let _ = app_event_tx.send(event);
            }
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

struct GsdvGuiApp {
    /// Shared workspace controller: routes, overlays, image pixels, pomodoro clock.
    ctl: shared::WorkspaceController,

    /// attach（或首个 logic pass）时记住的 egui Context：GUI 自己的后台任务用它唤醒、加载字体。
    egui_ctx: Option<egui::Context>,
    /// 本地图片的 egui 纹理；像素与 LRU 在 `ctl.local_images`。
    local_image_textures: local_image::LocalImageTextures,
    /// 哈基米动画状态（位置、速度、浮字）；计时在 `ctl.pomodoro`。
    pomodoro_anim: PomodoroAnim,

    /// 每个 workspace 打开文档的 GUI 渲染状态（编辑器、预览、度量）；关闭或换目录时移除。
    docs: BTreeMap<WorkspaceId, DesktopDocument>,

    /// GUI 面板派生状态（图表、md 解析、log 排版缓存）。
    live_panel_view: crate::workspace::live_panel::LivePanelView,

    /// 每个 workspace 最近一次绘制出的 outline tree 区域。
    outline_tree_rects: BTreeMap<WorkspaceId, Rect>,
    /// outline 只显示收藏项的 workspace。
    outline_favorites_only: BTreeSet<WorkspaceId>,

    /// 上次把 Markdown diff 上下文粘贴给 Agent 的 Unix 毫秒时间。
    markdown_diff_paste_since_ms: u128,

    /// Whether spotlight keeps only its compact Agent selector strip visible.
    spotlight_sidebar_collapsed: bool,

    /// Whether F11 hides navigation chrome and keeps only center content plus bottom bar.
    app_fullscreen: bool,

    /// 需要重建 Markdown 派生缓存的 workspace。
    pending_markdown_reparse: BTreeSet<WorkspaceId>,
    /// 需要折叠 Markdown 本地 outline 的 workspace。
    pending_markdown_outline_collapse: BTreeSet<WorkspaceId>,
    /// IME fallback 输入是否请求了下一次 UI pass。
    pending_input_repaint: bool,

    /// 帧时间诊断（`GSDV_FRAME_STATS`）。
    frame_stats: crate::workspace::frame_stats::FrameStats,
    /// 本帧 uiloop 帧闸门的等待时间（帧时间诊断用）。
    last_paint_gate_wait: Duration,

    /// 截图文件名里的递增序号。
    screenshot_sequence: u64,
    /// 最近一次成功保存的截图路径。
    last_screenshot_path: Option<PathBuf>,

    /// 图表 GPU 后端（pipeline 后台预编译完成后由 `AppEvent::ChartGpuReady` 设置；`None` = CPU 路径）。
    chart_gpu: Option<eguichart::gpu::ChartGpu>,
    /// 公式排版服务（`texmath` 线程）；结果经 `AppEvent::MathTypeset` / `MathUnavailable` 回来。
    math: math_service::MathService<crate::workspace::math_paint::Formula>,
    /// TikZ 图排版服务（`texmath-tikz` 线程，TikZ 快照）；结果经 `AppEvent::Tikz` 回来。
    tikz: math_service::MathService<tikz_picture::Picture>,
    /// Typst 块编译服务（Typst 进程的唯一 owner，`typst_process`）；编译结果经 `AppEvent::Typst` 回来，
    /// 纹理像素经 `TypstProcess::render` 按需请求。
    typst: typst_process::TypstProcess,
    /// Typst 组件（`gsdv-typst`）还没就绪时 Typst 块上方的提示（下载进度、不可用原因）；就绪时 `None`。
    /// 只由 `AppEvent::TypstComponent` 更新（来源：`typst_component` 的启动检查 / 下载任务）。
    typst_notice: Option<String>,
    /// 公式纹理缓存（预览与 Live Panel 共用的 64 MB LRU）；光栅请求经 `AppEvent::MathRaster`，
    /// 结果经 `AppEvent::MathRastered` 回来。
    math_rasters: math_raster::MathRasters,
    /// app 主动 repaint 的无锁 FPS 控制器。
    repaint_controller: repaint_gate::RepaintController,

    suppress_editor_input: bool,

    /// 唯一渲染状态事件发送端，后台结果和外部信号都必须投递到这里。
    app_event_tx: AppEventSender,
    /// ```chart 块引用的外部文件（`file=`、fetch 数据）：改动后经 `ChartFilesChanged` 刷新。
    chart_deps: chart_deps::ChartDeps,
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

    global_outline_favorites: BTreeSet<PathBuf>,

    font_settings: FontSettings,
    /// font settings 需要从事件阶段应用并派发持久化。
    pending_font_settings_save: bool,
    system_fonts: Vec<SystemFontEntry>,
    /// Prepared filter for the default primary font picker.
    default_font_filter: FontPickerFilter,
    /// Prepared filter for the default fallback font picker.
    default_fallback_font_filter: FontPickerFilter,
    /// The page of the settings dialog shown last.
    settings_page: app_settings::SettingsPage,
    /// Text typed in the Settings "new quick reply" input, e.g. "go" before Add is clicked.
    quick_reply_draft: String,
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

    /// Cached texture for the user-provided Hajimi pixel sprite.
    hajimi_texture: Option<egui::TextureHandle>,
    /// 同帧透镜的 GPU 资源，仅在休息动画期间持有背景纹理。
    lens_renderer: Option<super::gravity_lens::LensRenderer>,
    suppress_default_agent_input: bool,
    /// The NMK view's own state (shown NS, tab, folds), e.g. NS "main" on tab M.
    nmk: app_nmk::NmkGui,
    /// Documents of the NMK view being edited, by workspace and node; kept while another
    /// workspace shows, e.g. {(ws7, "shop#p1"): draft}.
    nmk_drafts: app_nmk_edit::DocDrafts,
    /// What this frame's right click was on, for the quick actions panel; taken after painting.
    quick_under: app_quick::Under,
    /// A quit or workspace close that waits for its saves.
    closing: Option<app_unsaved::Closing>,
    /// 本帧键盘输入的归属层：输入快照那一刻的顶层浮层，None 表示归中心 surface。
    /// input runtime 与绘制路径的终端按同一个归属判定，一次按键只有一个消费者。
    /// 例如 Esc 关掉 Help 后，同帧绘制的 Agent 终端不会再读到这个 Esc。
    frame_input_layer: Option<(uiloop::OverlayId, LayerKind)>,
}

#[derive(Debug, Clone)]
/// 休息时哈基米飘出的提示文本。
struct PomodoroMeow {
    /// 提示文本在 app 窗口里的生成位置。
    origin: egui::Pos2,
    /// 提示文本创建时间。
    created_at: Instant,
}

/// 休息时两次飘出提示文本的间隔。
const POMODORO_MEOW_INTERVAL: Duration = Duration::from_millis(1450);

/// 哈基米动画状态；番茄钟计时由 core `PomodoroState` 持有，这里只跟随它的阶段切换。
struct PomodoroAnim {
    /// 最近看到的 (阶段, 阶段开始时间)；与 core 不同说明阶段切换过。
    seen: (PomodoroPhase, Instant),
    /// 上次推进动画的时间，用于按真实帧间隔移动。
    last_animation_at: Instant,
    /// 冷静期问号动画的起始时间。
    rest_quiet_animation_started_at: Instant,
    /// 下一次飘出提示文本的时间。
    next_meow_at: Instant,
    /// 哈基米在窗口里的左上角位置。
    cat_pos: egui::Pos2,
    /// 哈基米弹跳移动时使用的速度。
    cat_velocity: Vec2,
    /// 休息模式里飘出的提示文本。
    meows: Vec<PomodoroMeow>,
}
impl PomodoroAnim {
    /// 为新的 app 会话创建动画状态，从 core 当前阶段开始跟随。
    ///
    /// 示例：Working 阶段启动 -> 猫在 (520, 240)，没有浮字。
    fn new(clock: &PomodoroState) -> Self {
        let at = clock.phase_started_at;
        Self {
            seen: (clock.phase, at),
            last_animation_at: at,
            rest_quiet_animation_started_at: at,
            next_meow_at: at + POMODORO_MEOW_INTERVAL,
            cat_pos: egui::pos2(520.0, 240.0),
            cat_velocity: Vec2::new(118.0, 86.0),
            meows: Vec::new(),
        }
    }

    /// 跟上 core 的阶段切换：按新阶段重置动画时钟，进入工作、等待安静或退场动画时清空浮字。
    ///
    /// 适用场景：每个事件之后与推进、绘制动画之前。
    /// 示例：Resting -> WaitingForRestQuiet -> 问号动画从切换时刻重新开始，meows 清空。
    fn sync(&mut self, clock: &PomodoroState) {
        let current = (clock.phase, clock.phase_started_at);
        if self.seen == current {
            return;
        }
        let (previous, _) = std::mem::replace(&mut self.seen, current);
        let at = clock.phase_started_at;
        match (previous, clock.phase) {
            // Another input while waiting keeps the question-mark animation running.
            (PomodoroPhase::WaitingForRestQuiet, PomodoroPhase::WaitingForRestQuiet) => {}
            // Input during rest restarts only the question-mark animation; the cat keeps moving.
            (PomodoroPhase::Resting, PomodoroPhase::WaitingForRestQuiet) => {
                self.rest_quiet_animation_started_at = at;
            }
            (_, PomodoroPhase::Resting) => {
                self.last_animation_at = at;
                self.rest_quiet_animation_started_at = at;
                // The first meow appears as soon as the rest starts.
                self.next_meow_at = at;
            }
            _ => {
                self.last_animation_at = at;
                self.rest_quiet_animation_started_at = at;
            }
        }
        if matches!(
            clock.phase,
            PomodoroPhase::Working
                | PomodoroPhase::WaitingForRestQuiet
                | PomodoroPhase::ReturningToWork
        ) {
            self.meows.clear();
        }
    }
}

impl GsdvGuiApp {
    /// 记住 egui Context 并把唤醒、剪贴板操作交给 core。
    ///
    /// 适用场景：attach 或首个 logic pass。示例：后台解码完成 -> `port.request_repaint()` 唤醒 egui。
    fn bind_egui_context(&mut self, ctx: &egui::Context) {
        self.egui_ctx = Some(ctx.clone());
        let window = ctx.clone();
        let clipboard = ctx.clone();
        let images = ctx.clone();
        let repaint = self.repaint_controller.clone();
        self.ctl.port = shared::FrontendPort {
            repaint: Arc::new(move || repaint.request_repaint(&window)),
            copy: Arc::new(move |text| clipboard.copy_text(text)),
            copy_image: Some(Arc::new(move |image: &image::RgbaImage| {
                images.copy_image(egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                ));
            })),
            // GUI attachments always go through the window clipboard.
            clipboard: RemoteClipboard::Window,
        };
    }

    /// 把 GUI 或 TUI 前端接入同一套后台服务生命周期。
    ///
    /// 适用场景：前端 Context 创建后。示例：TUI 启动 -> Web listener 可用。
    fn attach_frontend_runtime(&mut self, ctx: &egui::Context) {
        self.bind_egui_context(ctx);
        let terminal_ctx = ctx.clone();
        let repaint = self.repaint_controller.clone();
        self.ctl.workspace.terminal_wake =
            Some(Arc::new(move || repaint.request_repaint(&terminal_ctx)));
        self.event_frames.attach(ctx);
        let chart_ctx = ctx.clone();
        let repaint = self.repaint_controller.clone();
        self.chart_deps
            .set_wake(move || repaint.request_repaint(&chart_ctx));
        self.ctl.spawn_external_hook_server();
        for index in 0..self.ctl.workspace.slots.len() {
            self.ctl.workspace.restore_nmk_mode(index);
        }
        self.ctl.restart_remote_server(false);
    }

    fn new_with_font_settings(
        value: InitialGuiData,
        agent_launch: AgentLaunchConfig,
        mut font_settings: FontSettings,
        system_fonts: Vec<SystemFontEntry>,
    ) -> Self {
        normalize_font_settings(&mut font_settings, &system_fonts);
        let background_runtime = Arc::new(build_background_runtime());
        if !cfg!(test) {
            // Log and NMK journal lines queued since startup are written from here on.
            crate::workspace::file_sink::start(background_runtime.handle());
        }
        let (event_loop, event_frames) =
            uiloop::egui::runtime::<AppEvent>(uiloop::Config::default());
        let repaint_controller =
            repaint_gate::RepaintController::from_gate(event_frames.gate().clone());
        if !cfg!(test) {
            gsdv_core::stall::watch(vec![event_loop.pulse()]);
        }
        let app_event_tx = event_loop.sender();
        let workspace_events = shared::AppEventSender(Arc::new({
            let tx = app_event_tx.clone();
            move |event| tx.send(AppEvent::Workspace(event))
        }));
        let input_runtime_tx =
            spawn_input_runtime(background_runtime.handle().clone(), app_event_tx.clone());
        // Typst 组件：后台检查本地安装，缺了就下载（不阻塞启动，状态经 AppEvent 回来）。
        typst_component::start(&background_runtime, {
            let events = app_event_tx.clone();
            Box::new(move |status| {
                let _ = events.send(AppEvent::TypstComponent(status));
            })
        });
        let ctl = shared::WorkspaceController::new(
            value,
            agent_launch,
            theme::current_mode(),
            background_runtime.clone(),
            workspace_events,
            INPUT_LAYERS,
        );
        let mut app = Self {
            egui_ctx: None,
            local_image_textures: local_image::LocalImageTextures::default(),
            pomodoro_anim: PomodoroAnim::new(&ctl.pomodoro),
            docs: BTreeMap::new(),
            live_panel_view: crate::workspace::live_panel::LivePanelView::default(),

            outline_tree_rects: BTreeMap::new(),
            outline_favorites_only: BTreeSet::new(),

            markdown_diff_paste_since_ms: u128::from(gsdv_core::file_sink::now_ms()),

            spotlight_sidebar_collapsed: false,

            app_fullscreen: false,

            pending_markdown_reparse: BTreeSet::new(),
            pending_markdown_outline_collapse: BTreeSet::new(),
            pending_input_repaint: false,

            frame_stats: crate::workspace::frame_stats::FrameStats::from_env(),
            last_paint_gate_wait: Duration::ZERO,

            screenshot_sequence: 0,
            last_screenshot_path: None,

            chart_gpu: None,
            math: math_service::MathService::new({
                let events = app_event_tx.clone();
                Box::new(move |output| {
                    let _ = events.send(match output {
                        math_service::MathOutput::Typeset {
                            target,
                            generation,
                            results,
                        } => AppEvent::MathTypeset {
                            target,
                            generation,
                            results,
                        },
                        math_service::MathOutput::Unavailable {
                            target,
                            generation,
                            reason,
                        } => AppEvent::MathUnavailable {
                            target,
                            generation,
                            reason,
                        },
                    });
                })
            }),
            tikz: math_service::MathService::new({
                let events = app_event_tx.clone();
                Box::new(move |output| {
                    let _ = events.send(AppEvent::Tikz(output));
                })
            }),
            typst: typst_process::TypstProcess::start(
                &background_runtime,
                typst_sidecar::Sidecar::default(),
                {
                    let events = app_event_tx.clone();
                    Box::new(move |output| {
                        let _ = events.send(AppEvent::Typst(output));
                    })
                },
            ),
            typst_notice: typst_component::ComponentStatus::Checking.notice(),
            math_rasters: math_raster::MathRasters::default(),
            repaint_controller,

            suppress_editor_input: false,

            chart_deps: chart_deps::ChartDeps::new(background_runtime.clone(), {
                let events = app_event_tx.clone();
                move |owner, ids| {
                    let _ = events.send(AppEvent::ChartFilesChanged { owner, ids });
                }
            }),
            app_event_tx: app_event_tx.clone(),
            event_loop: Some(event_loop),
            event_frames,
            input_runtime_tx,

            global_outline_favorites: data::load_global_outline_favorites(),

            font_settings,
            pending_font_settings_save: false,
            system_fonts,
            default_font_filter: FontPickerFilter::default(),
            default_fallback_font_filter: FontPickerFilter::default(),
            settings_page: Default::default(),
            quick_reply_draft: String::new(),
            agent_font_filter: FontPickerFilter::default(),
            agent_fallback_font_filter: FontPickerFilter::default(),
            terminal_font_filter: FontPickerFilter::default(),
            terminal_fallback_font_filter: FontPickerFilter::default(),
            editor_font_filter: FontPickerFilter::default(),
            editor_fallback_font_filter: FontPickerFilter::default(),

            hajimi_texture: None,
            lens_renderer: None,
            suppress_default_agent_input: false,
            nmk: Default::default(),
            nmk_drafts: Default::default(),
            closing: None,
            quick_under: Default::default(),
            frame_input_layer: None,
            ctl,
        };
        app.ctl.initialize_spotlight_stopped_order();
        app
    }
}

/// 影响当前界面状态或触发界面状态更新任务的唯一 app 事件类型。
///
/// 只能表示“UI 状态如何变化”或“需要派发哪类后台工作”。
/// 非渲染业务副作用不要塞进这里；例如 store 持久化只标 dirty，
/// 由独立 writer 合并处理。
#[derive(strum::EnumDiscriminants)]
#[strum_discriminants(
    name(AppEventKind),
    derive(strum::VariantNames),
    doc = "事件的种类，给卡顿记录当名字。"
)]
enum AppEvent {
    /// Event for the shared workspace controller.
    Workspace(WorkspaceEvent),

    /// Show or release the held-Alt actions in fullscreen or Spotlight.
    SetWorkspaceActionsVisible(bool),

    /// Resize the originating image gallery from its bottom corner.
    ResizeImageGallery(uiloop::OverlayId, Vec2),
    /// Apply an edit or action to its originating dialog.
    DialogAction(uiloop::OverlayId, app_dialogs::DialogAction),
    /// chart 块引用的外部文件（`file=` spec、fetch 数据）变了（明确时机检查）：重建这些块。
    /// `Tui` 归属由 TUI 循环消费。
    ChartFilesChanged {
        owner: chart_deps::ChartDepOwner,
        ids: Vec<u64>,
    },
    /// A right click opens the quick actions panel with these tiles in front, e.g. [Restart, Stop].
    QuickOpen(Vec<app_quick_tiles::Tile>),
    /// Tile number `usize` of this quick actions panel was taken.
    QuickPick(uiloop::OverlayId, usize),
    /// A click beside this quick actions panel closes it.
    QuickClose(uiloop::OverlayId),
    /// The window was asked to close with unsaved documents: ask before quitting.
    QuitAsked,
    /// The document or revision shown in the NMK center was parsed in the background, e.g.
    /// {key: 0x3f2a…, blocks: [Paragraph "Alpha 的说明。"], lead: 0}.
    NmkDocParsed(app_nmk_doc::ParsedDoc),
    /// 单个 workspace 文档的 Markdown 解析完成。
    MarkdownParsed {
        ws: WorkspaceId,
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
        /// 读过的外部文件（`file=`、fetch 数据）：登记到 [`chart_deps`]，改动后刷新。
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
        ws: WorkspaceId,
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
    /// 一份公式排版任务完成（`texmath` 线程）：按归属合并进文档的公式状态。
    MathTypeset {
        target: math_service::MathTarget,
        /// 任务提交时的代数。
        generation: u64,
        /// `(公式键, 结果)`，文档顺序。
        results: Vec<(math_service::FormulaKey, math_service::FormulaResult)>,
    },
    /// 公式排版资源不可用（快照建不出来）：公式显示源码，悬停说明原因。
    MathUnavailable {
        target: math_service::MathTarget,
        /// 任务提交时的代数。
        generation: u64,
        reason: Arc<str>,
    },
    /// 一份 TikZ 图排版任务完成或资源不可用（`texmath-tikz` 线程）：按归属合并进文档的图状态。
    Tikz(math_service::MathOutput<tikz_picture::Picture>),
    /// Typst 组件的检查 / 下载状态变了（`typst_component` 任务）：更新块上方的提示，就绪时重新提交 Typst 块。
    TypstComponent(typst_component::ComponentStatus),
    /// 一份 Typst 块编译任务完成或组件不可用（Typst 进程的 owner）：按归属合并进文档的 Typst 块状态。
    Typst(math_service::MathOutput<typst_doc::TypstDoc>),
    /// 一次绘制里可见、还没有纹理的公式：去重后派到 blocking 池光栅。
    MathRaster(Vec<math_raster::RasterRequest>),
    /// 一条公式的纹理光栅完成（blocking 池，纹理已上传）：handler 只存入缓存。
    MathRastered {
        key: math_raster::RasterKey,
        raster: math_raster::Raster,
    },
    /// g6 块交互后的后台重排完成（拖动结束、折叠 / 展开）：处理函数只换入布局（只收最新代数）。
    DiagramRelaid {
        owner: markdown_chart::ChartSceneOwner,
        id: u64,
        job: Box<crate::workspace::diagram::RelayoutJob>,
        result: crate::workspace::diagram::DiagramResult,
    },

    /// 单个 workspace 的 Markdown 文件加载和解析完成。
    DocumentLoaded {
        ws: WorkspaceId,
        path: PathBuf,
        absolute: PathBuf,
        markdown_outline_collapsed: bool,
        result: Result<LoadedDocument, String>,
    },

    /// 后台构建好的运行时字体定义。
    RuntimeFontsPrepared {
        settings: FontSettings,
        fonts: egui::FontDefinitions,
    },

    /// 截图图片落盘完成。
    ScreenshotSaved {
        path: PathBuf,
        result: Result<(), String>,
    },
    /// egui 截图回调投递的截图完成事件。
    ScreenshotCaptured {
        /// 截图落盘路径（请求时已分配）；未启用 store 时为 `None`，只复制到剪贴板。
        path: Option<PathBuf>,
        /// 截到的窗口图像。
        image: Arc<egui::ColorImage>,
    },

    /// input runtime 解析出的 UI 命令。
    InputUiCommand(UiCommand),

    /// 点击工作区控件产生的动作；路径标识绘制该控件时的工作区。
    WorkspaceAction(PathBuf, WorkspaceAction),

    /// 派发 Markdown 重解析任务。
    ProcessPendingMarkdownReparse,
    /// 应用 Markdown outline 折叠请求。
    ProcessPendingMarkdownOutlineCollapse,

    /// 处理 IME fallback 需要的下一帧 repaint。
    ProcessPendingInputRepaint,

    /// 更新 GUI 猫的位置和提示文字，例如 33ms 到期 -> 生成下一帧。
    AdvancePomodoroAnimation,

    /// GUI Live Panel 派生状态：后台结果与绘制收集的交互。
    LivePanelView(crate::workspace::live_panel::LivePanelViewEvent),
}

/// input runtime 消费的 egui 原生输入快照。
struct InputRuntimeRequest {
    /// Route keyboard input to the workspace relationship graph. Example: Ctrl+Right stays in its chat.
    nmk_mode: bool,
    /// The NMK view shows a document being edited: Cmd+S saves it.
    nmk_doc_editing: bool,
    /// egui 本帧输入状态快照。
    input: egui::InputState,
    /// 当前是否有 egui 文本控件需要键盘输入。
    wants_keyboard_input: bool,
    /// 输入快照对应的 active workspace。
    active_workspace: WorkspaceId,
    /// 输入快照对应的 active agent slot。
    active_agent_slot: AgentSlotId,
    /// 当前 workspace center mode。
    center_mode: CenterMode,
    /// app 是否处于 F11 全屏模式。
    app_fullscreen: bool,
    /// 输入发生时接收键盘的浮层实例。例如确认框上方有 Toast 时仍指向确认框。
    input_layer: Option<(uiloop::OverlayId, LayerKind)>,
    /// workflow quick modal 是否打开。
    workflow_quick_dialog_open: bool,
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
    /// active workspace 的前台 Live Panel（workspace route 才有）。
    live_panel: Option<crate::workspace::live_panel::LivePanelKeyContext>,
    /// 默认 terminal 输入目标。
    terminal_input_target: Option<TerminalSurfaceKind>,
    /// 可见 terminal surface 是否已经接管本帧键盘输入。
    terminal_surface_owns_input: bool,
    /// 默认 terminal 输入目标是否已启用 kitty keyboard protocol。
    terminal_kitty_keyboard_protocol: bool,
    /// 番茄钟是否启用。
    pomodoro_enabled: bool,
    /// 当前番茄钟阶段。
    pomodoro_phase: PomodoroPhase,
}

/// GUI document load result: core's text and outline plus the preview parsed in the same task.
///
/// Example: reading `# A` -> `{ text: { "# A", [A] }, preview_blocks: [Heading A] }`.
#[derive(Debug)]
struct LoadedDocument {
    /// Text and outline handed to `DocumentState::finish_load`.
    text: shared::LoadedText,
    /// Markdown preview blocks parsed off the UI thread.
    preview_blocks: Vec<markdown_preview::MarkdownBlock>,
}

/// Returns a fast content hash for stale Markdown parse detection.
///
/// Example: `"abc"` and `"abcd"` -> different hash values.
fn markdown_text_hash(text: &str) -> u64 {
    xxhash_rust::xxh3::xxh3_64(text.as_bytes())
}

impl eframe::App for GsdvGuiApp {
    /// Flush accepted work before the runtime closes, e.g. a provider switch immediately before quit.
    fn on_exit(&mut self) {
        self.ctl.flush_workspace_store_on_exit();
    }

    /// 在根窗口绘制前合成休息动画。例如休息帧 → 背景、透镜、前景。
    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        let active = matches!(
            self.ctl.pomodoro.phase,
            PomodoroPhase::WaitingForRestQuiet | PomodoroPhase::Resting
        ) && self.ctl.runtime_settings.pomodoro_enabled;
        if let Some(renderer) = &mut self.lens_renderer {
            renderer.compose(ctx, output, active, theme::bg().to_normalized_gamma_f32());
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::bg().to_normalized_gamma_f32()
    }

    /// eframe：每遍 `ui` 之前调用；窗口隐藏时只调这个（不绘制）。
    ///
    /// 只消费已排队事件、不等待；隐藏时状态照样推进。
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::workspace::perf_log::count("app.logic");
        let logic_started_at = Instant::now();
        if self.egui_ctx.is_none() {
            self.bind_egui_context(ctx);
        }
        theme::follow_screen(ctx);
        // The renderer's texture limit arrives with frame input; at creation it is egui's 2048 default.
        self.ctl.local_images.max_side = Some(ctx.input(|i| i.max_texture_side));
        // Quitting (the window's close button, Cmd+Q, the Dock) with an unsaved document asks.
        if ctx.input(|input| input.viewport().close_requested()) && !self.unsaved(None).is_empty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.queue_frontend_event(AppEvent::QuitAsked);
        }
        self.process_logic_events(ctx);
        #[cfg(target_os = "macos")]
        macos_quit::hold(!self.unsaved(None).is_empty());
        self.frame_stats.add_logic(logic_started_at.elapsed());
    }

    /// eframe：绘制。第一遍等到帧时间片（期间继续消费事件），multipass 后续遍不等待。
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ui_started_at = Instant::now();
        let ctx = ui.ctx().clone();
        if ctx.current_pass_index() == 0 {
            self.frame_stats.begin_frame(frame.info().cpu_usage);
        }
        self.last_paint_gate_wait = Duration::ZERO;
        crate::workspace::perf_log::count("app.update");
        crate::workspace::perf_log::count(runtime_max_fps_label(
            self.ctl.runtime_settings.max_frame_rate,
        ));
        log_egui_repaint_causes(&ctx);
        self.enqueue_consumed_frame_shortcuts(&ctx);
        self.process_update_events(&ctx);
        self.ctl.process_workspace_store_writer();
        self.ctl.process_panel_store();
        self.sync_live_panel_view();
        self.paint_update_frame(ui);
        self.open_clicked_figure(&ctx);
        // Rendering may call ctl methods directly; their effects run before the frame closes.
        self.apply_effects(&ctx);
        self.finish_update_frame();
        debug_assert!(
            !self.ctl.has_effects(),
            "core effects must not outlive the frame"
        );
        self.frame_stats
            .end_frame(&ctx, ui_started_at.elapsed(), self.last_paint_gate_wait);
    }
}

impl GsdvGuiApp {
    /// Converts frame-level shortcuts into AppEvents after consuming raw egui input.
    fn enqueue_consumed_frame_shortcuts(&self, ctx: &egui::Context) {
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F11)) {
            self.queue_frontend_event(AppEvent::InputUiCommand(UiCommand::ToggleAppFullscreen));
        }
    }

    /// Runs egui layout and paint for the current immutable app state.
    fn paint_update_frame(&mut self, root: &mut egui::Ui) {
        crate::workspace::perf_log::count("app.paint_frame");
        let ctx = &root.ctx().clone();
        let paint_started_at = Instant::now();
        self.ctl.render_dirty = false;
        self.ctl.rendering_frame = true;
        // Above every layout, for the whole session (spotlight included).
        self.store_unreadable_banner(root);

        if self.ctl.router.current().spotlight {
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
                self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::SetSpotlight(false)));
            }
        } else {
            Panel::bottom("window_bottombar")
                .exact_size(BOTTOM_BAR_HEIGHT)
                .frame(bottom_bar_frame())
                .show(root, |ui| self.bottom_bar(ui));

            if !self.app_fullscreen {
                let workspace_rail_width = if self.ctl.rail_collapsed {
                    COMPACT_WORKSPACE_RAIL_WIDTH
                } else {
                    WORKSPACE_RAIL_WIDTH
                };
                Panel::left("workspace_rail")
                    .exact_size(workspace_rail_width)
                    .frame(panel_frame())
                    .show(root, |ui| self.workspace_rail(ui));

                if self
                    .ctl
                    .current_workspace()
                    .is_some_and(|workspace| !workspace.nmk_settings.mode.is_nmk())
                {
                    let outline_collapsed = self
                        .ctl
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
        self.quick_open_on_click(ctx);
        self.toast_overlay(ctx);
        self.bottom_bar_overlay(ctx);
        self.ctl.rendering_frame = false;
        crate::workspace::perf_log::duration_us("app.paint_frame_us", paint_started_at.elapsed());
    }

    /// 一帧画完：记录帧时间，按事件循环给出的最近截止时间安排下一次 update。
    ///
    /// 绘制中又标脏（`render_dirty`）、预算用完仍有积压、定时器、业务截止时间
    /// 都汇总成一个唤醒，经 FPS 闸门交给 egui。
    fn finish_update_frame(&mut self) {
        let Some(mut event_loop) = self.event_loop.take() else {
            return;
        };
        // 绘制可能改变截止时间（例如新 toast）：画完再登记一次。
        if let Some(delay) = self.ctl.next_update_delay() {
            event_loop.wake_at(Instant::now() + delay);
        }
        self.event_frames
            .end_ui(&mut event_loop, self.ctl.render_dirty);
        self.event_loop = Some(event_loop);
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

/// 记录 egui 自己声明的 repaint 原因，适用于定位绕过 app gate 的 repaint。
fn log_egui_repaint_causes(ctx: &egui::Context) {
    if !crate::workspace::perf_log::enabled() {
        return;
    }
    let causes = ctx.repaint_causes();
    if causes.is_empty() {
        return;
    }
    crate::workspace::perf_log::count("egui.repaint_causes");
    for cause in &causes {
        crate::workspace::perf_log::count(egui_repaint_cause_label(cause));
    }
    let message = causes
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" | ");
    crate::workspace::perf_log::note_throttled(
        "egui.repaint_causes",
        Duration::from_secs(1),
        &message,
    );
}

/// 把 egui repaint cause 粗分桶，适用于保持主 perf 日志可聚合。
fn egui_repaint_cause_label(cause: &egui::RepaintCause) -> &'static str {
    if cause.file.contains("gsdv-gui/src/") {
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

impl From<InitialGuiData> for GsdvGuiApp {
    fn from(value: InitialGuiData) -> Self {
        Self::new(value, AgentLaunchConfig::default())
    }
}
impl GsdvGuiApp {
    fn new(value: InitialGuiData, agent_launch: AgentLaunchConfig) -> Self {
        Self::new_with_font_settings(
            value,
            agent_launch,
            data::load_font_settings(),
            scan_system_fonts(),
        )
    }
    /// Send a frontend event (native, or a wrapped workspace event) to the single drain.
    ///
    /// Core-side posting is `ctl.queue_app_event`; this one also carries frontend-only events.
    /// Example: `AppEvent::Workspace(e)` -> drained by `handle_app_event`.
    fn queue_frontend_event(&self, event: AppEvent) {
        gsdv_core::perf_log::count("app.queue_event");
        let _ = self.app_event_tx.send(event);
    }
}
