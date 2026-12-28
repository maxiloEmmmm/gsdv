//! egui 侧 Live Panel：摆放计算、键盘路由、渲染缓存与块渲染器。
//!
//! 模型（`panel::model`）由 app 的 `AppEvent::Workspace(WorkspaceEvent::Panel)` 合并；这里只保存 GUI 派生状态：
//! - [`LivePanelView::sync`] 在 GUI `ui` 的事件阶段（绘制前）运行，面板版本变化时才做事：
//!   流式图表的追加、整体替换与新 md 文本都派发后台工作（追加：UI 线程只复制图表核心的轻量副本，
//!   后台 `push_rows` + prepare，结果回来后 O(1) 换入，不在 UI 线程 prepare）；
//! - 后台结果以 [`LivePanelViewEvent`] 回到唯一 `AppEvent` 队列，处理函数只合并状态；
//! - 绘制只读已准备好的状态，交互（图表悬停、md 图表命令、面板按钮）收集成命令 / 事件，
//!   在 pass 不会被丢弃时投递。

use crate::workspace::chart_image::{self, ChartImages};
use crate::workspace::data::AppLanguage;
use crate::workspace::live_panel_math::{PanelMath, PanelMathWork, panel_doc};
use crate::workspace::local_image::LocalImages;
use crate::workspace::markdown_chart::{
    ChartRenderContext, MarkdownChartCommand, MarkdownCharts, PreparedChart,
};
use crate::workspace::markdown_diagram::FigureSpace;
use crate::workspace::markdown_preview::{self, MarkdownBlock};
use crate::workspace::math_paint::MathPaint;
use crate::workspace::math_raster::{MathRasters, RasterRequest};
use crate::workspace::math_service::{FormulaKey, FormulaResult, TypesetResult};
use crate::workspace::panel::canvas::{CanvasMetrics, PanelViewport};
use crate::workspace::panel::host::PanelUiCommand;
use crate::workspace::panel::model::{
    BlockBuffer, ChartRows, Panel, PanelBlock, StateTone, WorkspacePanels, state_tone, status_label,
};
use crate::workspace::panel::protocol::{BlockKind, ChartBlock, PanelLayout, StepState, Tone};
pub(crate) use crate::workspace::panel::sync::block_key;
use crate::workspace::panel::sync::{
    PanelChartInput, chart_row, hash_text, hash_value, markdown_text, walk_blocks,
};
use crate::workspace::reference_link;
use crate::workspace::theme;
use crate::workspace::tikz_picture::Picture;
use crate::workspace::typst_doc::TypstDoc;
use crate::workspace::{edge_fade, figure_click, i18n};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    text::{LayoutJob, TextFormat},
};
use egui_antd as ant;
use std::collections::HashMap;
use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;
use std::time::Instant;

/// 分屏默认面板占比。
pub(crate) const DEFAULT_SPLIT: f32 = 0.42;
/// auto 落到 right 需要的最小宽度（points）。
pub(crate) const AUTO_RIGHT_MIN_WIDTH: f32 = 960.0;
/// 分隔条粗细。
pub(crate) const SPLITTER: f32 = 6.0;
/// 面板最小宽 / 高。
const MIN_PANEL_WIDTH: f32 = 280.0;
const MIN_PANEL_HEIGHT: f32 = 160.0;
/// Width the smallest docked panel takes with its splitter.
pub(crate) const PANEL_SPACE: f32 = MIN_PANEL_WIDTH + SPLITTER;
/// 分屏后留给工作区的最小宽、高；N:M:K 视图要更多（`app_nmk::view_min`）。
pub(crate) const REST_MIN: Vec2 = Vec2::new(274.0, 120.0);
/// 用户拖动比例范围（与 model 一致）。
const SPLIT_RANGE: (f32, f32) = (0.15, 0.85);
/// chart 块默认高度（points）：TUI 面板默认 12 行，一行 24pt（与 Markdown 预览同一比例）。
const DEFAULT_CHART_HEIGHT: f32 = 12.0 * 24.0;
/// 块间距（8px 节奏）。
const BLOCK_GAP: f32 = 8.0;
/// Width below which text no longer wraps but the panel scrolls sideways: the narrowest panel still
/// shows whole lines.
const TEXT_WIDTH: u32 = 240;
/// 画布度量：宽 1 spec px = 1pt（与 Markdown 图表的 `width` 相同），row 子块间距 8pt，块最少 40pt。
pub(crate) const CANVAS: CanvasMetrics = CanvasMetrics {
    units_per_px: 1.0,
    gap: BLOCK_GAP,
    min_flex: 40.0,
    text_max_px: TEXT_WIDTH,
};
/// 停靠面板内容区的内边距（左右、上下）。
const DOCKED_INSET: Vec2 = Vec2::new(10.0, 6.0);
/// 标签栏与正文之间的间距。
const HEADER_GAP: f32 = 4.0;
/// modal 外框（标题栏与内边距）占用的尺寸估计：只用于还没画过的 modal 面板的视口。
const MODAL_CHROME: Vec2 = Vec2::new(48.0, 64.0);
/// 头部高度。
const TAB_ROW_HEIGHT: f32 = 28.0;
/// 默认图表窗口（与 TUI 一致）。
const DEFAULT_CHART_WINDOW: usize = 600;

// ---------------------------------------------------------------------------
// 摆放
// ---------------------------------------------------------------------------

/// 实际摆放方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlacementKind {
    Right,
    Bottom,
    Modal,
}

/// 面板摆放：面板矩形、分隔条、留给工作区的剩余区域。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PanelPlacement {
    pub kind: PlacementKind,
    pub rect: Rect,
    pub splitter: Option<Rect>,
    /// 分屏后工作区可用区域（modal 时等于 `area`）。
    pub rest: Rect,
    /// 分屏前的区域（拖动换算比例用）。
    pub area: Rect,
}

/// auto 按宽度落到 right / bottom。
pub(crate) fn resolve_kind(layout: PanelLayout, area: Rect) -> PlacementKind {
    match layout {
        PanelLayout::Right => PlacementKind::Right,
        PanelLayout::Bottom => PlacementKind::Bottom,
        PanelLayout::Modal => PlacementKind::Modal,
        PanelLayout::Auto if area.width() >= AUTO_RIGHT_MIN_WIDTH => PlacementKind::Right,
        PanelLayout::Auto => PlacementKind::Bottom,
    }
}

/// Resolve responsive placement; `rest` is what the view beside the panel keeps. Example: too
/// narrow for both side by side -> below; too short for that too -> a modal.
pub(crate) fn placement_kind(layout: PanelLayout, area: Rect, rest: Vec2) -> PlacementKind {
    let mut kind = resolve_kind(layout, area);
    if kind == PlacementKind::Right && area.width() < rest.x + SPLITTER + MIN_PANEL_WIDTH {
        kind = PlacementKind::Bottom;
    }
    if kind == PlacementKind::Bottom && area.height() < rest.y + SPLITTER + MIN_PANEL_HEIGHT {
        kind = PlacementKind::Modal;
    }
    kind
}

/// 计算摆放。`area` 是工作区中心视图，`screen` 是整个窗口（modal 居中用），`rest` 是旁边的视图至少留下的
/// 大小，不论用户拖到什么比例。
pub(crate) fn placement(
    layout: PanelLayout,
    user_split: Option<f32>,
    area: Rect,
    screen: Rect,
    rest: Vec2,
) -> PanelPlacement {
    let kind = placement_kind(layout, area, rest);
    let fraction = user_split
        .unwrap_or(DEFAULT_SPLIT)
        .clamp(SPLIT_RANGE.0, SPLIT_RANGE.1);
    match kind {
        PlacementKind::Right => {
            let max = area.width() - rest.x - SPLITTER;
            let width = (area.width() * fraction)
                .round()
                .clamp(MIN_PANEL_WIDTH, max);
            let rest_right = area.right() - width - SPLITTER;
            PanelPlacement {
                kind,
                rect: Rect::from_min_max(Pos2::new(rest_right + SPLITTER, area.top()), area.max),
                splitter: Some(Rect::from_min_max(
                    Pos2::new(rest_right, area.top()),
                    Pos2::new(rest_right + SPLITTER, area.bottom()),
                )),
                rest: Rect::from_min_max(area.min, Pos2::new(rest_right, area.bottom())),
                area,
            }
        }
        PlacementKind::Bottom => {
            let max = area.height() - rest.y - SPLITTER;
            let height = (area.height() * fraction)
                .round()
                .clamp(MIN_PANEL_HEIGHT, max);
            let rest_bottom = area.bottom() - height - SPLITTER;
            PanelPlacement {
                kind,
                rect: Rect::from_min_max(Pos2::new(area.left(), rest_bottom + SPLITTER), area.max),
                splitter: Some(Rect::from_min_max(
                    Pos2::new(area.left(), rest_bottom),
                    Pos2::new(area.right(), rest_bottom + SPLITTER),
                )),
                rest: Rect::from_min_max(area.min, Pos2::new(area.right(), rest_bottom)),
                area,
            }
        }
        PlacementKind::Modal => {
            let width = (screen.width() * 0.8).clamp(screen.width().min(320.0), 1100.0);
            let height = (screen.height() * 0.8).max(screen.height().min(200.0));
            PanelPlacement {
                kind,
                rect: Rect::from_center_size(screen.center(), Vec2::new(width, height)),
                splitter: None,
                rest: area,
                area,
            }
        }
    }
}

/// 拖动分隔条时指针位置对应的面板占比（夹在 0.15..=0.85）。
pub(crate) fn split_fraction(kind: PlacementKind, area: Rect, pointer: Pos2) -> Option<f32> {
    let fraction = match kind {
        PlacementKind::Right => (area.right() - pointer.x - SPLITTER * 0.5) / area.width(),
        PlacementKind::Bottom => (area.bottom() - pointer.y - SPLITTER * 0.5) / area.height(),
        PlacementKind::Modal => return None,
    };
    fraction
        .is_finite()
        .then(|| fraction.clamp(SPLIT_RANGE.0, SPLIT_RANGE.1))
}

/// 下一个布局：right -> bottom -> modal -> right。
pub(crate) fn next_layout(kind: PlacementKind) -> PanelLayout {
    match kind {
        PlacementKind::Right => PanelLayout::Bottom,
        PlacementKind::Bottom => PanelLayout::Modal,
        PlacementKind::Modal => PanelLayout::Right,
    }
}

// ---------------------------------------------------------------------------
// 键盘
// ---------------------------------------------------------------------------

/// 键盘路由需要的面板快照（input runtime 只读）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LivePanelKeyContext {
    /// 前台面板 id。
    pub id: String,
    /// 前台面板被收起。
    pub hidden: bool,
    /// 上一帧的实际摆放（还没画过时按 right）。
    pub kind: PlacementKind,
    /// 面板里的图（chart / mermaid / g6）持有键盘焦点（app 记下了，且 egui 里确有控件持有焦点）：按键归图，
    /// modal 不再用 Esc / 方向键关闭或滚动。
    pub diagram_focused: bool,
}

impl LivePanelKeyContext {
    /// modal 正在显示（接管键盘）。
    pub(crate) fn modal_visible(&self) -> bool {
        !self.hidden && self.kind == PlacementKind::Modal
    }
}

/// 面板键盘结果。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LivePanelKey {
    Command(PanelUiCommand),
    /// 键盘滚动面板内容（视图层的动作，不经过面板模型）。
    Scroll {
        panel: String,
        scroll: PanelScroll,
    },
    /// modal 吞掉但不产生动作（阻止终端输入）。
    Consumed,
}

/// 面板快捷键（与 TUI 一致）：F3 收起 / 显示、F4 换布局、F6 / Shift+F6 切标签；
/// modal 可见时 Esc 收起、x 关闭、l 换布局、Tab / Shift+Tab 切标签，↑ / ↓ / j / k、PageUp / PageDown /
/// 空格、Home / End / g / G 滚动内容，其余无修饰键被吞掉。
pub(crate) fn read_live_panel_key(
    input: &egui::InputState,
    panel: &LivePanelKeyContext,
) -> Option<LivePanelKey> {
    let plain = !input.modifiers.command && !input.modifiers.ctrl && !input.modifiers.alt;
    if !plain {
        return None;
    }
    if input.key_pressed(egui::Key::F3) {
        return Some(LivePanelKey::Command(if panel.hidden {
            PanelUiCommand::Show
        } else {
            PanelUiCommand::Hide(panel.id.clone())
        }));
    }
    if input.key_pressed(egui::Key::F4) {
        return Some(LivePanelKey::Command(PanelUiCommand::SetLayout {
            id: panel.id.clone(),
            layout: next_layout(panel.kind),
        }));
    }
    if input.key_pressed(egui::Key::F6) {
        return Some(LivePanelKey::Command(PanelUiCommand::Cycle {
            forward: !input.modifiers.shift,
        }));
    }
    if !panel.modal_visible() {
        return None;
    }
    if panel.diagram_focused {
        // 图拿着键盘：Esc 由图自己吃掉并让出焦点，方向键 / + / - 平移缩放图；面板只阻止终端输入。
        return Some(LivePanelKey::Consumed);
    }
    if input.key_pressed(egui::Key::Escape) {
        return Some(LivePanelKey::Command(PanelUiCommand::Hide(
            panel.id.clone(),
        )));
    }
    if !input.modifiers.shift && input.key_pressed(egui::Key::X) {
        return Some(LivePanelKey::Command(PanelUiCommand::Close(
            panel.id.clone(),
        )));
    }
    if !input.modifiers.shift && input.key_pressed(egui::Key::L) {
        return Some(LivePanelKey::Command(PanelUiCommand::SetLayout {
            id: panel.id.clone(),
            layout: next_layout(PlacementKind::Modal),
        }));
    }
    if input.key_pressed(egui::Key::Tab) {
        return Some(LivePanelKey::Command(PanelUiCommand::Cycle {
            forward: !input.modifiers.shift,
        }));
    }
    if let Some(scroll) = read_scroll_key(input) {
        return Some(LivePanelKey::Scroll {
            panel: panel.id.clone(),
            scroll,
        });
    }
    let typed = input.events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Text(_) | egui::Event::Key { pressed: true, .. }
        )
    });
    typed.then_some(LivePanelKey::Consumed)
}

/// modal 里的滚动键：↑ / ↓ / k / j 一行，← / → 横向一列，PageUp / PageDown / 空格（Shift+空格向上）一页，
/// Home / End（g / G）到顶 / 到底。
fn read_scroll_key(input: &egui::InputState) -> Option<PanelScroll> {
    let shift = input.modifiers.shift;
    if input.key_pressed(egui::Key::ArrowDown) || (!shift && input.key_pressed(egui::Key::J)) {
        return Some(PanelScroll::Lines(1));
    }
    if input.key_pressed(egui::Key::ArrowUp) || (!shift && input.key_pressed(egui::Key::K)) {
        return Some(PanelScroll::Lines(-1));
    }
    if input.key_pressed(egui::Key::PageDown) || (!shift && input.key_pressed(egui::Key::Space)) {
        return Some(PanelScroll::Pages(1));
    }
    if input.key_pressed(egui::Key::PageUp) || (shift && input.key_pressed(egui::Key::Space)) {
        return Some(PanelScroll::Pages(-1));
    }
    if input.key_pressed(egui::Key::ArrowRight) {
        return Some(PanelScroll::Columns(1));
    }
    if input.key_pressed(egui::Key::ArrowLeft) {
        return Some(PanelScroll::Columns(-1));
    }
    if input.key_pressed(egui::Key::Home) || (!shift && input.key_pressed(egui::Key::G)) {
        return Some(PanelScroll::Top);
    }
    if input.key_pressed(egui::Key::End) || (shift && input.key_pressed(egui::Key::G)) {
        return Some(PanelScroll::Bottom);
    }
    None
}

// ---------------------------------------------------------------------------
// 派生状态
// ---------------------------------------------------------------------------

/// 需要派发到后台的工作（[`LivePanelRequest::run`] 在后台线程执行）。
pub(crate) enum LivePanelRequest {
    /// 整体（重）建图表：spec + 当前窗口数据。
    BuildChart {
        key: String,
        generation: u64,
        total: u64,
        /// spec 与数据窗口（共享引用）：序列化与 prepare 都在后台。
        input: crate::workspace::panel::sync::PanelChartInput,
    },
    /// 流式追加：在图表核心的副本（[`termchart::Chart::fork`]）上追加新行并 prepare。
    AppendChart {
        key: String,
        generation: u64,
        total: u64,
        chart: Box<termchart::Chart>,
        rows: Vec<serde_json::Value>,
        /// 场景构建参数（上一次显示的位置 / 尺寸 / ppp / 交互状态）：prepare 之后接着在同一个后台任务里
        /// 构建场景，换入时 UI 线程不再布局。图表还没显示过时为 `None`。
        scene: Option<Box<eguichart::SceneParams>>,
    },
    /// 解析 md 块。
    ParseMarkdown {
        key: String,
        hash: u64,
        text: String,
        /// 文字里的画板从哪里找图片与 `file=`（盖在面板上的文档有自己的文件）。
        place: gsdv_core::board::Place,
    },
}

/// 后台结果与绘制收集的交互，经 `AppEvent::LivePanelView` 回到 app。
// `termchart::Chart` 在列式快路径之后超过 1 KB；事件一次性移交，不值得为它装箱。
#[allow(clippy::large_enum_variant)]
pub(crate) enum LivePanelViewEvent {
    ChartBuilt {
        key: String,
        generation: u64,
        total: u64,
        result: Result<termchart::Chart, String>,
    },
    /// 流式追加的副本已在后台 prepare（换入时 [`termchart::Chart::adopt_prepared`]）。
    ChartAppended {
        key: String,
        generation: u64,
        total: u64,
        chart: Box<termchart::Chart>,
        /// 追加后的数据已构建好的场景（有字体上下文与场景参数时）。
        scene: Option<Box<eguichart::ChartScene>>,
    },
    /// 流式图表的场景过期且估计耗时超出同步预算：app 派发后台构建（`AppEvent::ChartSceneReady`）。
    ChartBuildScene {
        key: String,
        job: Box<eguichart::SceneJob>,
    },
    MarkdownParsed {
        key: String,
        hash: u64,
        blocks: Vec<MarkdownBlock>,
    },
    MarkdownChart {
        key: String,
        id: u64,
        command: MarkdownChartCommand,
    },
    MarkdownChartPrepared {
        key: String,
        id: u64,
        background: Arc<str>,
        result: Result<PreparedChart, String>,
    },
    /// chart 块的键盘焦点变了（`true` = 点 `keys` 徽标后取得，`false` = 再点徽标 / Esc / 点别处后让出）：与 md 块里
    /// 图的 `DiagramFocus` 同一份持有者状态，持有期间 Agent 终端让出键盘。
    ChartFocus { key: String, focused: bool },
    ChartActions {
        key: String,
        actions: Vec<termchart::Action>,
    },
    /// 流式图表绘制后还缺的图片（app 派发后台加载，已缓存的直接提供）。
    ChartLoadImages { key: String, srcs: Vec<String> },
    /// 图片后台加载完成：`markdown` 为真时属于 md 块（合并进它的 chart 块），否则属于流式图表。
    ChartImageLoaded {
        key: String,
        markdown: bool,
        src: String,
        result: Result<termchart::image::LoadedImage, String>,
    },
    /// 键盘滚动面板内容（modal 可见时 ↑ / ↓ / PageUp / PageDown / Home / End / 空格）。
    Scroll { panel: String, scroll: PanelScroll },
    /// 清掉图的键盘焦点状态（Agent 终端发现焦点已不在任何控件上：图被收起、滚出视口、面板关闭）。
    ReleaseDiagramFocus,
}

/// 面板内容的键盘滚动。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PanelScroll {
    /// 按行（正数向下）。
    Lines(i32),
    /// 按页（正数向下）。
    Pages(i32),
    /// 横向按列（正数向右）：画布宽于视口时查看右侧。
    Columns(i32),
    /// 横向按视口宽度翻页（正数向右）：点击边缘指示。
    Viewports(i32),
    /// 到顶。
    Top,
    /// 到底。
    Bottom,
}

/// 一行的滚动距离（px）。
const SCROLL_LINE_PX: f32 = 40.0;

/// 流式图表块。
struct PanelChart {
    spec_hash: u64,
    generation: u64,
    seen_total: u64,
    requested: Option<(u64, u64)>,
    /// 后台进行中的追加（generation, total）：同时只有一个，结果回来后再看有没有新行。
    appending: Option<(u64, u64)>,
    chart: Option<Box<eguichart::Chart>>,
    error: Option<String>,
    window: usize,
    state: termchart::ChartState,
    /// 增量追加次数（测试与调试用）。
    pushes: u64,
    alive: bool,
    /// 图片缓存（重建图表时沿用）。
    images: ChartImages,
    /// 相对图片路径的基准文件（workspace 根目录下的虚拟文件）。
    base: std::path::PathBuf,
}

/// md 块：已解析 blocks + 其中的 ```chart。
#[derive(Default)]
struct PanelMarkdown {
    hash: u64,
    requested: bool,
    blocks: Option<Vec<MarkdownBlock>>,
    charts: MarkdownCharts,
    alive: bool,
    /// 相对图片路径的基准文件（md 块的 `file`，内联文本按 workspace 根目录）。
    base: Option<std::path::PathBuf>,
}

/// 连续几帧位置不变的目标块才算滚到（Markdown 排版在头几帧还会改变块高）。
const SCROLL_STEADY: u8 = 3;

/// 一个 `scroll` 请求的进度。示例：{seq: 3, offset: 1840.0, steady: 3} -> 已滚到，交还用户。
#[derive(Default)]
struct ScrollTo {
    /// 请求序号（`Panel::scroll_to` 的第一项）。
    seq: u64,
    /// 目标块顶端在内容里的位置（points），上一帧测得。
    offset: f32,
    /// 位置连续不变的帧数。
    steady: u8,
}

/// GUI 面板视图状态（绘制缓存，归 app 所有）。
#[derive(Default)]
pub(crate) struct LivePanelView {
    seen: Option<(String, u64)>,
    charts: HashMap<String, PanelChart>,
    markdown: HashMap<String, PanelMarkdown>,
    /// table 块的单元格（文字切成段，引用与网址成为链接）：(块版本, 表格)。
    tables: HashMap<String, (u64, markdown_preview::MarkdownTable)>,
    /// log 块排版缓存：(块版本, 深色主题, ppp 位, 排版结果)。绘制只克隆 `Arc`，不克隆文本。
    logs: HashMap<String, (u64, bool, u32, Arc<egui::Galley>)>,
    /// The panel whose tab the strip was last scrolled to.
    tab_in_sight: Option<String>,
    /// 上一帧的前台面板与实际摆放（键盘 F4 / modal 判断用）。
    pub drawn: Option<(String, PlacementKind)>,
    /// 待执行的键盘滚动（面板 id、动作）：事件处理只记下，绘制时在面板的 ScrollArea 里执行一次。
    scroll: Option<(String, PanelScroll)>,
    /// 每个面板 `scroll` 请求（`Panel::scroll_to`）的进度：Markdown 块的高度在头几帧还会变，
    /// 目标块在内容里的位置连续几帧不变才算滚到，之后归用户滚动。
    scrolled_to: HashMap<String, ScrollTo>,
    /// 上一帧实测的正文视口（作用域、面板 id、points）：回执视口优先用它。
    pub measured: Option<(String, String, Vec2)>,
    /// How much of the panel being drawn is on the screen at a time (pt), set before its blocks are:
    /// the windows of its figures follow it.
    page_height: f32,
    /// 图表 GPU 后端（`AppEvent::ChartGpuReady` 设置；`None` = CPU 路径）。
    pub chart_gpu: Option<eguichart::gpu::ChartGpu>,
    /// 持有键盘焦点的图（块 key，md 块里的图块标识；`None` = 整个 chart 块）：只经 `DiagramFocus` 命令、
    /// [`LivePanelViewEvent::ChartFocus`] 与 [`LivePanelViewEvent::ReleaseDiagramFocus`] 修改；持有期间 Agent 终端让出键盘。
    diagram_focus: Option<(String, Option<u64>)>,
    /// 当前面板的公式文档、TikZ 图文档与 Typst 块状态（全部 md 块按面板顺序各一份，见 `live_panel_math`）；没有面板时为 `None`。
    math: Option<PanelMath>,
    /// 当前面板 md 块的键，按面板顺序（块树先序、去重）。
    math_order: Vec<String>,
    /// 待 app 取走的排版任务与 forget（[`Self::take_math_work`]）。
    math_work: PanelMathWork,
}

impl std::fmt::Debug for LivePanelRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, key) = match self {
            LivePanelRequest::BuildChart { key, .. } => ("BuildChart", key),
            LivePanelRequest::AppendChart { key, .. } => ("AppendChart", key),
            LivePanelRequest::ParseMarkdown { key, .. } => ("ParseMarkdown", key),
        };
        f.debug_struct(kind)
            .field("key", key)
            .finish_non_exhaustive()
    }
}

impl LivePanelRequest {
    /// 在后台线程执行（`background` 是图表主题背景色）；不构建场景。
    #[cfg(test)]
    pub(crate) fn run(self, background: &str) -> LivePanelViewEvent {
        self.run_with_fonts(background, None)
    }

    /// 在后台线程执行；`fonts`（egui 上下文）存在时流式追加在 prepare 之后接着构建场景。
    pub(crate) fn run_with_fonts(
        self,
        background: &str,
        fonts: Option<&egui::Context>,
    ) -> LivePanelViewEvent {
        match self {
            LivePanelRequest::BuildChart {
                key,
                generation,
                total,
                input,
            } => {
                // 与 TUI 共用的构建：窗口与稳定颜色在 prepare 前设好，UI 线程换入后不用再 prepare。
                let result =
                    crate::workspace::panel::sync::build_panel_chart(&input, Some(background));
                LivePanelViewEvent::ChartBuilt {
                    key,
                    generation,
                    total,
                    result,
                }
            }
            LivePanelRequest::AppendChart {
                key,
                generation,
                total,
                mut chart,
                rows,
                scene,
            } => {
                chart.push_rows(rows.iter().map(chart_row));
                // 错误记在副本里，换入后由图表显示。
                let scene = match (chart.prepare(), scene, fonts) {
                    (Ok(prepared), Some(params), Some(fonts)) => {
                        Some(Box::new(params.job(prepared.clone()).build(fonts)))
                    }
                    _ => None,
                };
                LivePanelViewEvent::ChartAppended {
                    key,
                    generation,
                    total,
                    chart,
                    scene,
                }
            }
            LivePanelRequest::ParseMarkdown {
                key,
                hash,
                text,
                place,
            } => {
                let mut blocks = markdown_preview::parse(&text);
                // 图块在后台布局（与文档预览同一个渲染器）；没写 `theme` 的 g6 图跟随面板的深浅。
                let dark = vizshape::style::parse_color(background).is_some_and(|c| {
                    u32::from(c.0) * 299 + u32::from(c.1) * 587 + u32::from(c.2) * 114 < 128_000
                });
                crate::workspace::markdown_diagram::layout_blocks_themed(
                    &mut blocks,
                    fonts,
                    &place,
                    dark,
                );
                LivePanelViewEvent::MarkdownParsed { key, hash, blocks }
            }
        }
    }
}

/// Where a panel's text finds pictures and `file=`: a document beside its file, any other text in the
/// workspace. Example: the panel of /w/docs/a.md -> beside it; "report" in /w -> /w.
fn place_of(scope: &str, panel: &Panel) -> gsdv_core::board::Place {
    let workspace = std::path::PathBuf::from(scope);
    match &panel.document {
        Some(document) => gsdv_core::board::Place {
            document: Some(termchart::source::Origin {
                file: document.path.clone(),
                workspace: Some(workspace),
            }),
            workspace: None,
        },
        None => gsdv_core::board::Place {
            document: None,
            workspace: Some(workspace),
        },
    }
}

impl LivePanelView {
    /// The theme changed: figures take their colours when the text is parsed, so parse it again.
    pub(crate) fn theme_changed(&mut self) {
        self.seen = None;
        for text in self.markdown.values_mut() {
            text.requested = false;
        }
    }

    /// 面板模型变化时同步派生状态（事件阶段调用，版本不变时直接返回）。
    ///
    /// 返回是否有可见变化；需要后台的工作放进 `requests`。
    pub(crate) fn sync(
        &mut self,
        rev: u64,
        scope: &str,
        panel: Option<&Panel>,
        requests: &mut Vec<LivePanelRequest>,
    ) -> bool {
        if self
            .seen
            .as_ref()
            .is_some_and(|(seen_scope, seen_rev)| seen_scope == scope && *seen_rev == rev)
        {
            return false;
        }
        self.seen = Some((scope.to_string(), rev));
        for chart in self.charts.values_mut() {
            chart.alive = false;
        }
        for markdown in self.markdown.values_mut() {
            markdown.alive = false;
        }
        let mut dirty = false;
        let mut live_logs = std::collections::HashSet::new();
        let mut live_tables = std::collections::HashSet::new();
        let mut math_order: Vec<String> = Vec::new();
        if let Some(panel) = panel {
            // 先序遍历：md 块的先后就是公式文档里的先后。
            for (path, block) in walk_blocks(&panel.blocks) {
                let key = block_key(scope, &panel.id, block, &path);
                match (&block.kind, &block.buffer) {
                    (BlockKind::Chart(spec), BlockBuffer::Chart(rows)) => {
                        let base = std::path::Path::new(scope).join("live-panel.json");
                        dirty |= self.sync_chart(key, spec, rows, base, requests);
                    }
                    (BlockKind::Md(md), _) => {
                        if !math_order.contains(&key) {
                            math_order.push(key.clone());
                        }
                        let text = markdown_text(md, block);
                        let hash = hash_text(&text);
                        let entry = self.markdown.entry(key.clone()).or_default();
                        entry.alive = true;
                        entry.base = Some(match &md.file {
                            Some(file) if file.is_absolute() => file.clone(),
                            Some(file) => std::path::Path::new(scope).join(file),
                            None => std::path::Path::new(scope).join("live-panel.md"),
                        });
                        // 文本变了才解析；旧结果显示到新结果到达。
                        if !entry.requested || entry.hash != hash {
                            entry.requested = true;
                            entry.hash = hash;
                            requests.push(LivePanelRequest::ParseMarkdown {
                                key,
                                hash,
                                text: text.to_string(),
                                place: place_of(scope, panel),
                            });
                        }
                    }
                    (BlockKind::Log(_), _) => {
                        live_logs.insert(key);
                    }
                    (BlockKind::Table(table), BlockBuffer::Table(rows)) => {
                        live_tables.insert(key.clone());
                        if self
                            .tables
                            .get(&key)
                            .is_none_or(|(rev, _)| *rev != block.rev)
                        {
                            let cells =
                                markdown_preview::MarkdownTable::plain(&table.columns, rows.iter());
                            self.tables.insert(key, (block.rev, cells));
                        }
                    }
                    _ => {}
                }
            }
        }
        self.charts.retain(|_, chart| chart.alive);
        self.markdown.retain(|_, markdown| markdown.alive);
        self.logs.retain(|key, _| live_logs.contains(key));
        self.tables.retain(|key, _| live_tables.contains(key));
        self.sync_math_document(panel.map(|panel| panel_doc(scope, &panel.id)), math_order);
        dirty
    }

    /// 面板换了 / 关了时换掉公式文档（旧文档交给服务 forget），md 块增删、换序时重新同步。
    /// 示例：面板 `p` 关闭 -> forget `LivePanel { "/ws\u{1f}p" }`；块 1、3 换序 -> 重新编号并提交任务。
    fn sync_math_document(&mut self, doc: Option<String>, order: Vec<String>) {
        if self.math.as_ref().map(PanelMath::doc) != doc.as_deref() {
            if let Some(old) = self.math.take() {
                let target = old.target();
                for job in [
                    &mut self.math_work.job,
                    &mut self.math_work.tikz_job,
                    &mut self.math_work.typst_job,
                ] {
                    if job.as_ref().is_some_and(|job| job.target == target) {
                        *job = None;
                    }
                }
                self.math_work.forget.push(target);
            }
            self.math = doc.map(PanelMath::new);
            self.math_order.clear();
        }
        if self.math_order != order {
            self.math_order = order;
            self.resync_math();
        }
    }

    /// 按面板顺序重新编号 md 块里的公式与图并同步两份文档；键列表变了时记下排版任务（覆盖未取走的旧任务）。
    /// 示例：块 1 的 `\newcommand` 改了 -> 块 1 起的公式换键，任务等 app 取走。
    pub(crate) fn resync_math(&mut self) {
        let Some(math) = self.math.as_mut() else {
            return;
        };
        let index: HashMap<&str, usize> = self
            .math_order
            .iter()
            .enumerate()
            .map(|(index, key)| (key.as_str(), index))
            .collect();
        let mut parsed: Vec<Option<&mut Vec<MarkdownBlock>>> =
            (0..self.math_order.len()).map(|_| None).collect();
        for (key, entry) in self.markdown.iter_mut() {
            if let Some(&at) = index.get(key.as_str()) {
                parsed[at] = entry.blocks.as_mut();
            }
        }
        math.sync(parsed, &mut self.math_work);
    }

    /// app 取走待交给排版服务的工作（同步面板、合并面板事件之后调用）。
    /// 示例：md 块解析完、含 `$x$` -> `job = Some([x])`；再取一次 -> 空。
    pub(crate) fn take_math_work(&mut self) -> PanelMathWork {
        std::mem::take(&mut self.math_work)
    }

    /// `MathTypeset` 里属于面板文档 `doc` 的结果：文档还在时合并。返回是否有可见变化。
    /// 示例：当前面板的 `x^2` 排好 -> `true`；面板已关 -> `false`。
    pub(crate) fn apply_math_typeset(
        &mut self,
        doc: &str,
        results: Vec<(FormulaKey, FormulaResult)>,
    ) -> bool {
        self.math
            .as_mut()
            .filter(|math| math.doc() == doc)
            .is_some_and(|math| math.apply_typeset(results))
    }

    /// `Tikz` 排版结果里属于面板文档 `doc` 的：文档还在时合并。返回是否有可见变化。
    /// 示例：当前面板的图排好 -> `true`；面板已关 -> `false`。
    pub(crate) fn apply_tikz_typeset(
        &mut self,
        doc: &str,
        results: Vec<(FormulaKey, TypesetResult<Picture>)>,
    ) -> bool {
        self.math
            .as_mut()
            .filter(|math| math.doc() == doc)
            .is_some_and(|math| math.apply_tikz_typeset(results))
    }

    /// `Tikz` 资源不可用里属于面板文档 `doc` 的原因。返回是否有可见变化。
    /// 示例：TikZ 快照建不出来 -> 面板的图显示源码。
    pub(crate) fn apply_tikz_unavailable(
        &mut self,
        doc: &str,
        generation: u64,
        reason: Arc<str>,
    ) -> bool {
        self.math
            .as_mut()
            .filter(|math| math.doc() == doc)
            .is_some_and(|math| math.apply_tikz_unavailable(generation, reason))
    }

    /// `Typst` 编译结果里属于面板文档 `doc` 的：文档还在时合并。返回是否有可见变化。
    /// 示例：当前面板的 Typst 块编好 -> `true`；面板已关 -> `false`。
    pub(crate) fn apply_typst_typeset(
        &mut self,
        doc: &str,
        results: Vec<(FormulaKey, TypesetResult<TypstDoc>)>,
    ) -> bool {
        self.math
            .as_mut()
            .filter(|math| math.doc() == doc)
            .is_some_and(|math| math.apply_typst_typeset(results))
    }

    /// `Typst` 资源不可用里属于面板文档 `doc` 的原因。返回是否有可见变化。
    /// 示例：Typst 起不来 -> 面板的 Typst 块显示源码。
    pub(crate) fn apply_typst_unavailable(
        &mut self,
        doc: &str,
        generation: u64,
        reason: Arc<str>,
    ) -> bool {
        self.math
            .as_mut()
            .filter(|math| math.doc() == doc)
            .is_some_and(|math| math.apply_typst_unavailable(generation, reason))
    }

    /// `MathUnavailable` 里属于面板文档 `doc` 的原因。返回是否有可见变化。
    /// 示例：LaTeX 资源缺失 -> 面板公式显示源码。
    pub(crate) fn apply_math_unavailable(
        &mut self,
        doc: &str,
        generation: u64,
        reason: Arc<str>,
    ) -> bool {
        self.math
            .as_mut()
            .filter(|math| math.doc() == doc)
            .is_some_and(|math| math.apply_unavailable(generation, reason))
    }

    fn sync_chart(
        &mut self,
        key: String,
        spec: &ChartBlock,
        rows: &ChartRows,
        base: std::path::PathBuf,
        requests: &mut Vec<LivePanelRequest>,
    ) -> bool {
        let spec_hash = hash_value(&spec.spec);
        let window = spec.window.unwrap_or(DEFAULT_CHART_WINDOW).max(1);
        let entry = self
            .charts
            .entry(key.clone())
            .or_insert_with(|| PanelChart {
                spec_hash,
                generation: u64::MAX,
                seen_total: 0,
                requested: None,
                appending: None,
                chart: None,
                error: None,
                window,
                state: termchart::ChartState::default(),
                pushes: 0,
                alive: true,
                images: ChartImages::default(),
                base: base.clone(),
            });
        entry.base = base;
        entry.alive = true;
        entry.window = window;
        let spec_changed = entry.spec_hash != spec_hash;
        let generation_changed = entry.generation != rows.generation;
        let pending = !spec_changed
            && entry.requested.map(|(generation, _)| generation) == Some(rows.generation);
        if (spec_changed || generation_changed) && !pending {
            // 整体重建：spec + 当前窗口数据（共享引用），后台序列化 + prepare。
            entry.spec_hash = spec_hash;
            entry.requested = Some((rows.generation, rows.total));
            requests.push(LivePanelRequest::BuildChart {
                key,
                generation: rows.generation,
                total: rows.total,
                input: PanelChartInput::new(&spec.spec, rows, Some(window)),
            });
            return false;
        }
        if generation_changed {
            return false;
        }
        // 增量：只送新行（窗口外的旧行由 Chart 的窗口裁掉）。后台在核心副本上追加并 prepare，
        // UI 线程不碰数据也不 prepare；进行中时等结果回来（届时重新检查新行）。
        let Some(chart) = entry.chart.as_mut() else {
            return false;
        };
        if rows.total <= entry.seen_total || entry.appending.is_some() {
            return false;
        }
        let fresh = ((rows.total - entry.seen_total) as usize).min(rows.rows.len());
        let fresh_rows = rows.rows.iter().skip(rows.rows.len() - fresh);
        let Some(fork) = chart.core().fork() else {
            // timingKeyframe 图表没有副本（关键帧缓存属于宿主图表）：就地追加，prepare 留给布局。
            chart.core_mut().push_rows(fresh_rows.map(chart_row));
            entry.seen_total = rows.total;
            entry.pushes += 1;
            return true;
        };
        entry.appending = Some((rows.generation, rows.total));
        requests.push(LivePanelRequest::AppendChart {
            key,
            generation: rows.generation,
            total: rows.total,
            chart: Box::new(fork),
            rows: fresh_rows.cloned().collect(),
            scene: chart
                .scene_params_update(&entry.state, std::time::Instant::now())
                .map(Box::new),
        });
        false
    }

    /// 是否有面板里的图（chart / mermaid / g6）持有键盘焦点（app 状态）。
    ///
    /// 示例：单击面板图、事件合并后 -> `true`；Esc 后 -> `false`。
    pub(crate) fn diagram_focused(&self) -> bool {
        self.diagram_focus.is_some()
    }

    /// md 块 `key` 里持有键盘焦点的 mermaid 块标识（焦点在别的块或没有时为 `None`）。
    ///
    /// 示例：焦点 `("p/md0", 7)` -> `diagram_focus_in("p/md0") == Some(7)`，`diagram_focus_in("p/md1") == None`。
    pub(crate) fn diagram_focus_in(&self, key: &str) -> Option<u64> {
        self.diagram_focus
            .as_ref()
            .filter(|(k, _)| k == key)
            .and_then(|(_, id)| *id)
    }

    /// chart 块 `key` 是否持有键盘焦点（app 状态）。
    ///
    /// 示例：点 chart 块 `p/c0` 的 `keys` 徽标、事件合并后 -> `chart_focused("p/c0") == true`。
    pub(crate) fn chart_focused(&self, key: &str) -> bool {
        self.diagram_focus
            .as_ref()
            .is_some_and(|(k, id)| k == key && id.is_none())
    }

    /// 记下图的焦点变化：取得时成为持有者；让出时只清自己的（点另一幅图时，新图的"取得"可能先于旧图的"让出"
    /// 到达）。返回是否有可见变化。
    ///
    /// 示例：持有者 `("p/md0", Some(7))`，`("p/c0", None)` 取得 -> 持有者换成它；`("p/md0", Some(7))` 再让出 -> 不变。
    fn set_figure_focus(&mut self, owner: (String, Option<u64>), focused: bool) -> bool {
        if focused {
            self.diagram_focus = Some(owner);
        } else if self.diagram_focus.as_ref() == Some(&owner) {
            self.diagram_focus = None;
        }
        true
    }

    /// 合并后台结果 / 交互。返回是否有可见变化。
    ///
    /// 示例：连点两次右缘箭头 -> 待执行滚动合并为 `Viewports(2)`，下一帧翻两屏（ScrollArea 夹到头）。
    pub(crate) fn apply(&mut self, event: LivePanelViewEvent) -> bool {
        match event {
            LivePanelViewEvent::ChartBuilt {
                key,
                generation,
                total,
                result,
            } => {
                let Some(entry) = self.charts.get_mut(&key) else {
                    return false;
                };
                if entry.requested.map(|(requested, _)| requested) != Some(generation) {
                    return false;
                }
                entry.requested = None;
                entry.appending = None;
                entry.generation = generation;
                entry.seen_total = total;
                match result {
                    Ok(mut core) => {
                        // 窗口与稳定颜色已在后台设好并 prepare；这里只在窗口变了时裁剪。
                        if core.window() != Some(entry.window) {
                            core.set_window(Some(entry.window));
                        } else if let Some(old) = entry.chart.as_mut()
                            && entry.error.is_none()
                        {
                            // `set` 换了数据 / spec：在原图表上换入（O(1)），场景与动画来源保留，播放 update
                            // 动画（标签过渡文字、颜料混合、像素场交叉淡化），不是整张图重建后直接跳到新画面。
                            old.core_mut().adopt_prepared(core);
                            entry.images.provide_ready(old);
                            return true;
                        }
                        let mut chart = eguichart::Chart::from_core(core);
                        chart.set_animate_updates(true);
                        if entry.chart.is_none() {
                            chart.set_animate_enter(true);
                        }
                        entry.images.provide_ready(&mut chart);
                        entry.chart = Some(Box::new(chart));
                        entry.error = None;
                    }
                    Err(error) => {
                        entry.chart = None;
                        entry.error = Some(error);
                    }
                }
                true
            }
            LivePanelViewEvent::ChartAppended {
                key,
                generation,
                total,
                chart: fork,
                scene,
            } => {
                let Some(entry) = self.charts.get_mut(&key) else {
                    return false;
                };
                // 被整体重建取代的追加：丢弃（重建已清掉 `appending`）。
                if entry.appending != Some((generation, total)) {
                    return false;
                }
                entry.appending = None;
                // 后台工作期间可能又有新行：下一次同步即使面板版本没变也重新检查。
                self.seen = None;
                if entry.generation != generation || total <= entry.seen_total {
                    return false;
                }
                let Some(chart) = entry.chart.as_mut() else {
                    return false;
                };
                // O(1) 换入数据与 prepare 结果；场景已在后台建好时一并换入（UI 线程不再布局），
                // 否则下一帧 `show_scene` 按估计耗时同帧或后台重建。数据变了且图小时播放 update 动画。
                chart.core_mut().adopt_prepared(*fork);
                if let Some(scene) = scene {
                    chart.accept_scene(*scene, Instant::now());
                }
                entry.seen_total = total;
                entry.pushes += 1;
                true
            }
            LivePanelViewEvent::MarkdownParsed { key, hash, blocks } => {
                let Some(entry) = self.markdown.get_mut(&key) else {
                    return false;
                };
                if entry.hash != hash {
                    return false;
                }
                entry.charts.sync(&blocks);
                entry.blocks = Some(blocks);
                // 新解析的块从 0 编号：立即按面板顺序重新编号（绘制前），公式变了时记下任务。
                self.resync_math();
                true
            }
            LivePanelViewEvent::MarkdownChart {
                key,
                id,
                command: MarkdownChartCommand::DiagramFocus(focused),
            } => self.set_figure_focus((key, Some(id)), focused),
            LivePanelViewEvent::ChartFocus { key, focused } => {
                self.set_figure_focus((key, None), focused)
            }
            LivePanelViewEvent::ReleaseDiagramFocus => self.diagram_focus.take().is_some(),
            LivePanelViewEvent::MarkdownChart { key, id, command } => self
                .markdown
                .get_mut(&key)
                .is_some_and(|entry| entry.charts.apply_command(id, command)),
            LivePanelViewEvent::MarkdownChartPrepared {
                key,
                id,
                background,
                result,
            } => self
                .markdown
                .get_mut(&key)
                .is_some_and(|entry| entry.charts.apply_prepared(id, &background, result)),
            LivePanelViewEvent::ChartLoadImages { .. }
            | LivePanelViewEvent::ChartBuildScene { .. } => false,
            LivePanelViewEvent::ChartImageLoaded {
                key,
                markdown: true,
                src,
                result,
            } => self
                .markdown
                .get_mut(&key)
                .is_some_and(|entry| entry.charts.finish_image(&src, result)),
            LivePanelViewEvent::ChartImageLoaded {
                key,
                markdown: false,
                src,
                result,
            } => {
                let Some(entry) = self.charts.get_mut(&key) else {
                    return false;
                };
                let Some(image) = entry.images.finish(&src, result) else {
                    return false;
                };
                if let Some(chart) = entry.chart.as_mut() {
                    chart_image::provide_if_missing(chart, &src, &image);
                }
                true
            }
            LivePanelViewEvent::ChartActions { key, actions } => {
                let Some(entry) = self.charts.get_mut(&key) else {
                    return false;
                };
                let mut changed = false;
                for action in actions {
                    changed |= entry.state.apply(action);
                }
                changed
            }
            LivePanelViewEvent::Scroll { panel, scroll } => {
                // 同一面板连按的行 / 页滚动累加，到顶 / 到底覆盖之前的。
                let merged = match (self.scroll.take(), scroll) {
                    (Some((p, PanelScroll::Lines(a))), PanelScroll::Lines(b)) if p == panel => {
                        PanelScroll::Lines(a + b)
                    }
                    (Some((p, PanelScroll::Pages(a))), PanelScroll::Pages(b)) if p == panel => {
                        PanelScroll::Pages(a + b)
                    }
                    (Some((p, PanelScroll::Viewports(a))), PanelScroll::Viewports(b))
                        if p == panel =>
                    {
                        PanelScroll::Viewports(a + b)
                    }
                    _ => scroll,
                };
                self.scroll = Some((panel, merged));
                true
            }
        }
    }

    /// md 块里引用的本地图片（按块的基准文件解析成绝对路径），交给后台图片加载。
    pub(crate) fn markdown_image_paths(&self) -> std::collections::BTreeSet<std::path::PathBuf> {
        let mut out = std::collections::BTreeSet::new();
        for entry in self.markdown.values() {
            let (Some(blocks), Some(base)) = (&entry.blocks, &entry.base) else {
                continue;
            };
            for source in markdown_preview::image_sources(blocks) {
                if let Some(path) =
                    crate::workspace::local_image::resolve_markdown_image(base, source)
                {
                    out.insert(path);
                }
            }
        }
        out
    }

    /// 把已加载图片的纹理引用合并进 md 块（解析完成、图片加载完成时调用）。
    pub(crate) fn decorate_markdown_images(&mut self, store: LocalImages<'_>) {
        for entry in self.markdown.values_mut() {
            if let (Some(blocks), Some(base)) = (entry.blocks.as_mut(), entry.base.as_ref()) {
                markdown_preview::decorate_images(blocks, base, store);
            }
        }
    }

    /// 取出发给 `panel` 的待执行滚动（绘制时调用一次）。
    pub(crate) fn take_scroll(&mut self, panel: &str) -> Option<PanelScroll> {
        match &self.scroll {
            Some((p, _)) if p == panel => self.scroll.take().map(|(_, s)| s),
            _ => None,
        }
    }

    /// 图表缺图片的命令：已缓存的直接提供，返回需要后台加载的（地址，基准文件）。
    ///
    /// 适用场景：`ChartLoadImages` 与 md 块的 `LoadImages`。示例：同一地址第二次 -> 空。
    pub(crate) fn request_chart_images(
        &mut self,
        key: &str,
        markdown_id: Option<u64>,
        srcs: Vec<String>,
    ) -> (Vec<String>, Option<std::path::PathBuf>) {
        match markdown_id {
            Some(id) => match self.markdown.get_mut(key) {
                Some(entry) => (entry.charts.request_images(id, srcs), entry.base.clone()),
                None => (Vec::new(), None),
            },
            None => match self.charts.get_mut(key) {
                Some(entry) => (
                    entry.images.request(srcs, entry.chart.as_deref_mut()),
                    Some(entry.base.clone()),
                ),
                None => (Vec::new(), None),
            },
        }
    }

    /// md 块的 chart Prepare 命令：返回需要后台构建的 spec 原文与围栏 info。
    ///
    /// 面板的块没有 Markdown 文件：`file=` / fetch 引用在构建时报出可读错误（面板图表保持内联）。
    pub(crate) fn begin_markdown_chart_prepare(
        &mut self,
        key: &str,
        id: u64,
        background: &Arc<str>,
    ) -> Option<(Arc<str>, Arc<str>)> {
        let charts = &mut self.markdown.get_mut(key)?.charts;
        let source = charts.begin_prepare(id, background)?;
        Some((
            source,
            charts.info(id).unwrap_or_else(|| Arc::from("chart")),
        ))
    }

    /// 图表增量追加次数（测试用）。
    #[cfg(test)]
    pub(crate) fn chart_pushes(&self, key: &str) -> Option<u64> {
        self.charts.get(key).map(|chart| chart.pushes)
    }

    /// 绘制用图表核心里的数据行数（测试用）。
    #[cfg(test)]
    pub(crate) fn chart_rows(&self, key: &str) -> Option<usize> {
        let chart = self.charts.get(key)?.chart.as_ref()?;
        match chart.core().spec().get("data") {
            termchart::Opt::Table(table) => Some(table.len()),
            termchart::Opt::Arr(rows) => Some(rows.len()),
            _ => None,
        }
    }

    /// 流式图表接受一次后台场景构建（已有构建在进行、图表已消失时为 `false`）。
    pub(crate) fn begin_chart_scene(&mut self, key: &str, job: &eguichart::SceneJob) -> bool {
        self.charts
            .get_mut(key)
            .and_then(|entry| entry.chart.as_mut())
            .is_some_and(|chart| chart.begin_build(job))
    }

    /// md 块里的 chart 接受一次后台场景构建。
    pub(crate) fn begin_markdown_scene(
        &mut self,
        key: &str,
        id: u64,
        job: &eguichart::SceneJob,
    ) -> bool {
        self.markdown
            .get_mut(key)
            .is_some_and(|entry| entry.charts.begin_scene(id, job))
    }

    /// 流式图表的场景构建结果（`None` = 失败，下一帧重新请求）。返回是否有可见变化。
    pub(crate) fn apply_chart_scene(
        &mut self,
        key: &str,
        generation: u64,
        scene: Option<Box<eguichart::ChartScene>>,
    ) -> bool {
        let Some(chart) = self
            .charts
            .get_mut(key)
            .and_then(|entry| entry.chart.as_mut())
        else {
            return false;
        };
        match scene {
            Some(scene) => chart.accept_scene(*scene, Instant::now()),
            None => {
                chart.abandon_build(generation);
                true
            }
        }
    }

    /// md 块里 g6 图的重排派发前编号。返回是否派发（块已消失时不派发）。
    pub(crate) fn begin_diagram_relayout(
        &mut self,
        key: &str,
        id: u64,
        job: &mut crate::workspace::diagram::RelayoutJob,
    ) -> bool {
        self.markdown
            .get_mut(key)
            .is_some_and(|entry| entry.charts.begin_relayout(id, job).is_some())
    }

    /// md 块里 g6 图的重排结果。返回是否有可见变化。
    pub(crate) fn accept_diagram_relayout(
        &mut self,
        key: &str,
        id: u64,
        job: &crate::workspace::diagram::RelayoutJob,
        result: crate::workspace::diagram::DiagramResult,
    ) -> bool {
        self.markdown
            .get_mut(key)
            .is_some_and(|entry| entry.charts.accept_relayout(id, job, result))
    }

    /// md 块里 chart 的场景构建结果。返回是否有可见变化。
    pub(crate) fn apply_markdown_scene(
        &mut self,
        key: &str,
        id: u64,
        generation: u64,
        scene: Option<Box<eguichart::ChartScene>>,
    ) -> bool {
        let Some(entry) = self.markdown.get_mut(key) else {
            return false;
        };
        match scene {
            Some(scene) => entry.charts.accept_scene(id, *scene),
            None => {
                entry.charts.abandon_scene(id, generation);
                true
            }
        }
    }

    /// 绘制用图表（测试用）。
    #[cfg(test)]
    pub(crate) fn chart_mut(&mut self, key: &str) -> Option<&mut eguichart::Chart> {
        self.charts.get_mut(key)?.chart.as_deref_mut()
    }

    /// 图表是否已构建（测试用）。
    #[cfg(test)]
    pub(crate) fn chart_ready(&self, key: &str) -> bool {
        self.charts
            .get(key)
            .is_some_and(|chart| chart.chart.is_some())
    }

    /// md 块是否已解析（测试用）。
    #[cfg(test)]
    pub(crate) fn markdown_ready(&self, key: &str) -> bool {
        self.markdown
            .get(key)
            .is_some_and(|entry| entry.blocks.is_some())
    }
}

// ---------------------------------------------------------------------------
// 绘制
// ---------------------------------------------------------------------------

/// 一次面板绘制收集的输出（调用方在 pass 不会被丢弃时投递）。
#[derive(Default)]
pub(crate) struct PanelRenderOutput {
    pub commands: Vec<PanelUiCommand>,
    pub events: Vec<LivePanelViewEvent>,
    /// 最早的动画帧（只用于唤醒）。
    pub next_frame: Option<Instant>,
    /// 可见、还没有纹理的公式（app 投递成 `AppEvent::MathRaster`）。
    pub math_requests: Vec<RasterRequest>,
}

impl PanelRenderOutput {
    fn command(&mut self, command: PanelUiCommand) {
        if !self.commands.contains(&command) {
            self.commands.push(command);
        }
    }

    fn wake(&mut self, at: Option<Instant>) {
        self.next_frame = match (self.next_frame, at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
}

/// Space kept free below a full-screen figure, so its view does not scroll.
const FULL_MARGIN: f32 = 12.0;

/// 绘制所需的只读上下文。
pub(crate) struct PanelRenderCtx<'a> {
    pub scope: &'a str,
    pub kind: PlacementKind,
    pub images: LocalImages<'a>,
    pub now: Instant,
    pub mode: theme::ThemeMode,
    /// 界面语言。
    pub language: AppLanguage,
    /// app 的公式与 TikZ 图纹理缓存（只读；缺的纹理经 [`PanelRenderOutput::math_requests`] 请求）。
    pub math_rasters: &'a MathRasters,
    /// Typst 组件还没就绪时块上方的提示（app 的 `typst_notice`）。
    pub typst_notice: Option<&'a str>,
    /// The panel is one figure over the whole screen.
    pub full: bool,
}

/// 面板状态点颜色：core 的语义色映射到主题色。
///
/// 示例：Interrupted -> `theme::warning()`；`status ok` -> `theme::success()`。
pub(crate) fn state_color(panel: &Panel) -> Color32 {
    match state_tone(panel) {
        StateTone::Primary => theme::primary(),
        StateTone::Success => theme::success(),
        StateTone::Warning => theme::warning(),
        StateTone::Danger => theme::danger(),
        StateTone::Muted => theme::muted(),
    }
}

/// What a panel stands on: a docked one on the app's own background, a modal on its dialog's.
/// Example: dark, docked right -> the colour of the terminal's side.
fn panel_surface(ui: &Ui, kind: PlacementKind) -> Color32 {
    match kind {
        PlacementKind::Modal => ant::Theme::current(ui).surface,
        PlacementKind::Right | PlacementKind::Bottom => theme::bg(),
    }
}

/// 面板：标签栏 + 头部 + 内容（画布宽于视口时加左右边缘指示）。`rect` 是面板矩形。
///
/// 示例：停靠 600pt 宽、画布 968pt、偏移 0 -> 正文 + 右缘渐隐与 `›` 钮。
pub(crate) fn render_panel(
    ui: &mut Ui,
    rect: Rect,
    view: &mut LivePanelView,
    panels: &WorkspacePanels,
    panel: &Panel,
    ctx: &PanelRenderCtx<'_>,
    out: &mut PanelRenderOutput,
) {
    // Modal 已有 Ant 容器和内边距；停靠时由当前面板填满工作区侧栏。
    let inset = if ctx.kind == PlacementKind::Modal {
        Vec2::ZERO
    } else {
        ui.painter_at(rect)
            .rect_filled(rect, CornerRadius::ZERO, panel_surface(ui, ctx.kind));
        DOCKED_INSET
    };
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(inset))
            .layout(Layout::top_down(Align::Min))
            .id_salt(("live-panel", panel.id.as_str())),
    );
    child.set_clip_rect(rect);
    let ui = &mut child;
    render_header(ui, view, panels, panel, ctx, out);
    ui.add_space(HEADER_GAP);
    let scroll = view.take_scroll(&panel.id);
    // Where on the screen blocks reach past the visible width: only there does the edge fade.
    let mut wide: Vec<egui::Rangef> = Vec::new();
    view.page_height = ui.available_height();
    // 正文是双向延伸的画布：块不窄于最小宽度（内容固有宽度或声明的 `width`），超出视口时横向滚动查看。
    let output = ant::AntScrollArea::both()
        .id_salt(("live-panel-body", panel.id.as_str()))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some(scroll) = scroll {
                // egui 的 scroll delta：正数是内容向下 / 向右移（向上 / 向左滚）。
                let page = (ui.clip_rect().height() - SCROLL_LINE_PX).max(SCROLL_LINE_PX);
                let delta = match scroll {
                    PanelScroll::Lines(n) => Vec2::new(0.0, -(n as f32) * SCROLL_LINE_PX),
                    PanelScroll::Pages(n) => Vec2::new(0.0, -(n as f32) * page),
                    PanelScroll::Columns(n) => Vec2::new(-(n as f32) * SCROLL_LINE_PX, 0.0),
                    PanelScroll::Viewports(n) => {
                        Vec2::new(-(n as f32) * ui.clip_rect().width(), 0.0)
                    }
                    PanelScroll::Top => Vec2::new(0.0, f32::INFINITY),
                    PanelScroll::Bottom => Vec2::new(0.0, f32::NEG_INFINITY),
                };
                ui.scroll_with_delta(delta.clamp(Vec2::splat(-1.0e7), Vec2::splat(1.0e7)));
            }
            let width = ui.available_width();
            ui.set_min_width(CANVAS.canvas_width(&panel.blocks, width));
            if panel.blocks.is_empty() {
                let waiting = i18n::text(ctx.language, "Waiting for content…");
                ant::typography(ui, ant::TextKind::Secondary, waiting);
            }
            // `scroll` 请求：它点名的顶层块画完后滚到视口顶端，直到它在内容里的位置稳定。
            let target = panel.scroll_to.as_ref().filter(|(seq, _)| {
                view.scrolled_to
                    .get(&panel.id)
                    .is_none_or(|state| state.seq != *seq || state.steady < SCROLL_STEADY)
            });
            let origin = ui.min_rect().top();
            for (index, block) in panel.blocks.iter().enumerate() {
                if index > 0 {
                    ui.add_space(BLOCK_GAP);
                }
                let top = ui.cursor().top();
                render_block(ui, view, panel, block, &index.to_string(), width, ctx, out);
                if CANVAS.extent(block, width) > width + 0.5 {
                    wide.push(egui::Rangef::new(top, ui.cursor().top()));
                }
                if let Some(link) = reference_link::take(ui.ctx()) {
                    let document = panel.document.as_ref().map(|one| one.path.clone());
                    out.command(PanelUiCommand::OpenReference { document, link });
                }
                if let Some((seq, id)) = target
                    && block.id.as_deref() == Some(id.as_str())
                {
                    let left = ui.min_rect().left();
                    let mark = egui::Rect::from_min_max(
                        egui::pos2(left, top),
                        egui::pos2(left + 1.0, top + 1.0),
                    );
                    ui.scroll_to_rect(mark, Some(Align::TOP));
                    let offset = top - origin;
                    let state = view.scrolled_to.entry(panel.id.clone()).or_default();
                    if state.seq == *seq && (state.offset - offset).abs() < 0.5 {
                        state.steady += 1;
                    } else {
                        *state = ScrollTo {
                            seq: *seq,
                            offset,
                            steady: 0,
                        };
                    }
                    ui.ctx().request_repaint();
                }
            }
            ui.add_space(BLOCK_GAP);
        });
    // 横向边缘指示：只读 ScrollArea 本帧的偏移、视口与内容宽度（egui 持有的唯一滚动状态）。
    let edges = horizontal_edges(
        output.state.clamped_offset().x,
        output.inner_rect.width(),
        output.content_size.x,
    );
    paint_edge_indicators(
        ui,
        ctx.kind,
        &panel.id,
        output.inner_rect,
        (edges, &wide),
        out,
    );
    view.measured = Some((
        ctx.scope.to_string(),
        panel.id.clone(),
        output.inner_rect.size(),
    ));
}

/// 边缘箭头圆钮的半径（pt）。
const EDGE_CHIP_RADIUS: f32 = 12.0;
/// 圆钮的点击区边长（pt，不小于 24）。
const EDGE_CHIP_HIT: f32 = 28.0;
/// 圆钮离正文边缘的距离（pt）。
const EDGE_CHIP_INSET: f32 = 8.0;

/// 画布两侧是否还有内容：`(左侧, 右侧)`；半个点以内的误差算到头。
///
/// 适用场景：每帧决定边缘指示。示例：偏移 0、视口 400、内容 968 -> `(false, true)`；
/// 偏移 568 -> `(true, false)`；内容不宽于视口 -> `(false, false)`。
fn horizontal_edges(offset: f32, viewport: f32, content: f32) -> (bool, bool) {
    (offset > 0.5, offset + viewport < content - 0.5)
}

/// The side `direction` points to. Example: 1 -> right.
fn side(direction: i32) -> Align2 {
    match direction {
        1.. => Align2::RIGHT_CENTER,
        _ => Align2::LEFT_CENTER,
    }
}

/// 正文左右边缘的"那边还有内容"指示：放不下的块那一段渐隐，加一个圆形箭头钮（悬停高亮）；点击投递
/// [`PanelScroll::Viewports`]，下一帧由 ScrollArea 翻一屏。只画和收集事件，不改滚动状态。
/// `wide` 是这些块在屏幕上的纵向范围：放得下的块不被盖住。
///
/// 适用场景：每帧画完正文之后。示例：`edges = (false, true)`、一个宽块在 200..400 -> 右缘 200..400 渐隐，
/// 它中间是 `›` 钮；点它 -> `Scroll { panel, Viewports(1) }`。
fn paint_edge_indicators(
    ui: &mut Ui,
    kind: PlacementKind,
    panel: &str,
    rect: Rect,
    ((left, right), wide): ((bool, bool), &[egui::Rangef]),
    out: &mut PanelRenderOutput,
) {
    let surface = panel_surface(ui, kind);
    let painter = ui.painter_at(rect);
    let shown = |range: &egui::Rangef| {
        let range = range.intersection(rect.y_range());
        (range.span() > 0.0).then_some(range)
    };
    let wide: Vec<egui::Rangef> = wide.iter().filter_map(shown).collect();
    let Some(first) = wide.first().copied() else {
        return;
    };
    for (more, direction) in [(left, -1_i32), (right, 1)] {
        if !more {
            continue;
        }
        for range in &wide {
            let part = Rect::from_x_y_ranges(rect.x_range(), *range);
            edge_fade::paint(&painter, part, side(direction), surface);
        }
        // 圆钮：后注册，命中优先于正文里的控件。
        let offset = EDGE_CHIP_INSET + EDGE_CHIP_RADIUS;
        let center = Pos2::new(
            if direction < 0 {
                rect.left() + offset
            } else {
                rect.right() - offset
            },
            first.center(),
        );
        let label = if direction < 0 {
            "Scroll panel left"
        } else {
            "Scroll panel right"
        };
        let response = ui
            .interact(
                Rect::from_center_size(center, Vec2::splat(EDGE_CHIP_HIT)),
                egui::Id::unique(("live-panel-edge", panel, direction)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let (fill, border) = if response.hovered() {
            (theme::primary_soft(), theme::primary())
        } else {
            (theme::surface(), theme::border())
        };
        painter.circle(center, EDGE_CHIP_RADIUS, fill, Stroke::new(1.0, border));
        edge_fade::chevron(&painter, center, direction > 0, theme::primary());
        if response.clicked() {
            out.events.push(LivePanelViewEvent::Scroll {
                panel: panel.to_string(),
                scroll: PanelScroll::Viewports(direction),
            });
        }
    }
}

/// 还没画过的面板的正文视口估计：面板矩形减去内边距、标签栏（modal 再减外框）。
///
/// 适用场景：回执里新面板的视口。示例：停靠面板 600x800 -> 580x(800-12-32)。
pub(crate) fn estimated_body(kind: PlacementKind, rect: Rect) -> Vec2 {
    let chrome = match kind {
        PlacementKind::Modal => MODAL_CHROME,
        PlacementKind::Right | PlacementKind::Bottom => DOCKED_INSET * 2.0,
    };
    (rect.size() - chrome - Vec2::new(0.0, TAB_ROW_HEIGHT + HEADER_GAP)).max(Vec2::ZERO)
}

/// points -> spec px 视口（高按图表的 1.5pt / px）。
///
/// 适用场景：回执视口换算。示例：600x720pt -> 600x480px。
pub(crate) fn viewport_px(size: Vec2) -> PanelViewport {
    PanelViewport::from_points(
        size.x,
        size.y,
        crate::workspace::markdown_chart::GUI_POINTS_PER_SPEC_PX,
    )
}

/// 头部：标签（或标题）+ 布局切换 / 收起 / 关闭；下一行状态文字与无效更新提示。
fn render_header(
    ui: &mut Ui,
    view: &mut LivePanelView,
    panels: &WorkspacePanels,
    panel: &Panel,
    ctx: &PanelRenderCtx<'_>,
    out: &mut PanelRenderOutput,
) {
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, TAB_ROW_HEIGHT), Sense::hover());
    let mut tabs = ui.new_child(
        UiBuilder::new()
            .max_rect(row)
            .layout(Layout::left_to_right(Align::Center)),
    );
    // 右侧控件先画（right_to_left），剩余宽度给标签。
    tabs.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if icon_button(ui, "close", i18n::text(ctx.language, "Close panel")).clicked() {
            out.command(PanelUiCommand::Close(panel.id.clone()));
        }
        if panel.full {
            // One figure over the screen is only closed.
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let width = ui.available_width();
                ant::table_cell_ellipsis(ui, &panel.title, width, true);
            });
            return;
        }
        if icon_button(ui, "minus", i18n::text(ctx.language, "Hide panel (F3)")).clicked() {
            out.command(PanelUiCommand::Hide(panel.id.clone()));
        }
        let mut selected = match ctx.kind {
            PlacementKind::Right => 0,
            PlacementKind::Bottom => 1,
            PlacementKind::Modal => 2,
        };
        let layouts = [PanelLayout::Right, PanelLayout::Bottom, PanelLayout::Modal];
        let options = [
            ("border-right", "Dock right (F4 cycles layout)"),
            ("border-bottom", "Dock at bottom (F4 cycles layout)"),
            ("expand", "Open as modal (F4 cycles layout)"),
        ]
        .map(|(icon, help)| ant::SegmentedItem {
            icon: ant::OfficialIcon::find(icon, ant::IconStyle::Outlined),
            tooltip: Some(i18n::text(ctx.language, help)),
            ..Default::default()
        });
        let response = ant::segmented_with(
            ui,
            &options,
            &mut selected,
            ant::SegmentedOptions {
                size: Some(ant::Size::Small),
                ..Default::default()
            },
            ant::SegmentedPresentation::default(),
        );
        if response.changed() {
            out.command(PanelUiCommand::SetLayout {
                id: panel.id.clone(),
                layout: layouts[selected],
            });
        }
        ui.add_space(4.0);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            if panels.tabs().len() <= 1 {
                let width = ui.available_width();
                ant::table_cell_ellipsis(ui, &panel.title, width, true);
                return;
            }
            // The open tab comes into sight when it changes; after that the strip is the user's.
            let opened = view.tab_in_sight.as_deref() != Some(panel.id.as_str());
            let strip = ant::AntScrollArea::horizontal()
                .id_salt("live-panel-tabs")
                .auto_shrink([false, true])
                .show_scrollbars(false)
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for candidate in panels.tabs() {
                            let selected = candidate.id == panel.id;
                            let tab = tab(ui, candidate, selected);
                            if selected && opened {
                                tab.scroll_to_me(Some(Align::Center));
                            }
                            if tab.clicked() && !selected {
                                out.command(PanelUiCommand::Select(candidate.id.clone()));
                            }
                        }
                    });
                });
            if !ui.ctx().will_discard() {
                view.tab_in_sight = Some(panel.id.clone());
            }
            let rect = strip.inner_rect;
            let offset = strip.state.clamped_offset().x;
            let (left, right) = horizontal_edges(offset, rect.width(), strip.content_size.x);
            for (more, direction, x) in [
                (left, -1, rect.left() + 5.0),
                (right, 1, rect.right() - 5.0),
            ] {
                if more {
                    let painter = ui.painter_at(rect);
                    let surface = panel_surface(ui, ctx.kind);
                    edge_fade::paint(&painter, rect, side(direction), surface);
                    let at = Pos2::new(x, rect.center().y);
                    edge_fade::chevron(&painter, at, direction > 0, theme::primary());
                }
            }
        });
    });
    let status = status_label(panel, ctx.language, ctx.now);
    let buttons = panel.document.iter().flat_map(|one| &one.buttons);
    if status.is_empty()
        && panel.invalid_updates == 0
        && panel.last_error.is_none()
        && panel.document.is_none()
    {
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (label, command) in buttons {
            if ui
                .add(ant::Button::new(label.as_str()).size(ant::Size::Small))
                .clicked()
            {
                out.command(command.clone());
            }
        }
        if !status.is_empty() {
            ant::badge_with(
                ui,
                &status,
                ant::BadgeContent::Status(ant::BadgeStatus::Default),
                ant::BadgeOptions {
                    color: Some(state_color(panel)),
                    ..Default::default()
                },
            );
        }
        if panel.invalid_updates > 0 {
            let text = format!(
                "⚠ {} invalid update{}",
                panel.invalid_updates,
                if panel.invalid_updates == 1 { "" } else { "s" }
            );
            let response = ant::typography(ui, ant::TextKind::Warning, text);
            if let Some(error) = &panel.last_error {
                ant::tooltip(response, error);
            }
        } else if let Some(error) = &panel.last_error {
            ant::typography(ui, ant::TextKind::Warning, error);
        }
    });
}

/// 绘制面板工具按钮。示例：close -> 带关闭提示的图标按钮。
fn icon_button(ui: &mut Ui, icon: &str, hover: &str) -> egui::Response {
    let icon = ant::OfficialIcon::find(icon, ant::IconStyle::Outlined)
        .expect("official panel action icon");
    ant::tooltip(
        ui.add(
            ant::Button::icon_only(hover, icon)
                .variant(ant::ButtonVariant::Text)
                .size(ant::Size::Small),
        ),
        hover,
    )
}

/// 绘制面板标签。示例：多个面板 -> 当前面板使用选中底色。
fn tab(ui: &mut Ui, panel: &Panel, selected: bool) -> egui::Response {
    let variant = if selected {
        ant::ButtonVariant::Filled
    } else {
        ant::ButtonVariant::Text
    };
    let response = ui.add(
        ant::Button::new(panel.title.as_str())
            .variant(variant)
            .size(ant::Size::Small),
    );
    ant::badge_on(
        ui,
        &response,
        ant::BadgeContent::Dot,
        ant::BadgeOptions {
            color: Some(state_color(panel)),
            offset: egui::vec2(-3.0, 4.0),
            ..Default::default()
        },
    );
    response
}

/// 绘制一个块。
#[allow(clippy::too_many_arguments)]
fn render_block(
    ui: &mut Ui,
    view: &mut LivePanelView,
    panel: &Panel,
    block: &PanelBlock,
    path: &str,
    width: f32,
    ctx: &PanelRenderCtx<'_>,
    out: &mut PanelRenderOutput,
) {
    let key = block_key(ctx.scope, &panel.id, block, path);
    // 块按声明宽度或不窄于最小宽度绘制（可以比父级宽，画布横向延伸）。
    let width = CANVAS.block_width(block, width);
    ui.push_id(("live-panel-block", key.as_str()), |ui| match &block.kind {
        BlockKind::Row(_) => {
            let widths = CANVAS.row_widths(block, width);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = BLOCK_GAP;
                for (index, (child, child_width)) in
                    block.children.iter().zip(widths.iter()).enumerate()
                {
                    ui.allocate_ui_with_layout(
                        Vec2::new(*child_width, ui.available_height().max(1.0)),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(*child_width);
                            render_block(
                                ui,
                                view,
                                panel,
                                child,
                                &format!("{path}.{index}"),
                                *child_width,
                                ctx,
                                out,
                            );
                        },
                    );
                }
            });
        }
        BlockKind::Col(_) => {
            ui.vertical(|ui| {
                ui.set_width(width);
                for (index, child) in block.children.iter().enumerate() {
                    if index > 0 {
                        ui.add_space(BLOCK_GAP);
                    }
                    render_block(
                        ui,
                        view,
                        panel,
                        child,
                        &format!("{path}.{index}"),
                        width,
                        ctx,
                        out,
                    );
                }
            });
        }
        BlockKind::Md(_) => render_markdown(ui, view, &key, width, ctx, out),
        BlockKind::Chart(spec) => {
            render_chart(ui, view, &key, block.rev, spec, width, ctx.language, out)
        }
        BlockKind::Progress(progress) => render_progress(
            ui,
            progress.fraction(),
            progress.label.as_deref(),
            width,
            !panel.finished(),
        ),
        BlockKind::Stat(stat) => render_stat(
            ui,
            &stat.value,
            stat.label.as_deref(),
            stat.delta.as_deref(),
            stat.tone,
            width,
        ),
        BlockKind::Log(log) => {
            let lines = match &block.buffer {
                BlockBuffer::Log(lines) => Some(lines),
                _ => None,
            };
            render_log(ui, view, &key, block.rev, lines, log.lines, width, ctx.mode);
        }
        BlockKind::Table(_) => {
            if let Some((_, table)) = view.tables.get(&key) {
                markdown_preview::render_live_table(ui, table, width, ctx.mode);
            }
        }
        BlockKind::Steps(steps) => render_steps(ui, &steps.items, width),
        BlockKind::Image(image) => render_image(
            ui,
            block.image_path.as_deref(),
            image.height,
            width,
            ctx.images,
            ctx.language,
        ),
    });
}

/// 块声明的高度：大于 40 视为像素，否则按行（约 20px 一行，与 TUI 共用 spec）。
pub(crate) fn block_height_px(height: Option<u32>, default: f32) -> f32 {
    match height {
        Some(height) if height > 40 => height as f32,
        Some(rows) => rows.max(3) as f32 * 20.0,
        None => default,
    }
}

/// chart 块高度（points）：与 TUI 面板同一比例——大于 40 视为 spec 像素（× 1.5，即 16px 一行、一行 24pt），
/// 否则按行（一行 24pt）。
///
/// 示例：`Some(192)` -> 288；`Some(10)` -> 240；`None` -> 288。
pub(crate) fn chart_block_height(height: Option<u32>) -> f32 {
    match height {
        Some(height) if height > 40 => {
            height as f32 * crate::workspace::markdown_chart::GUI_POINTS_PER_SPEC_PX
        }
        Some(rows) => rows.max(3) as f32 * 24.0,
        None => DEFAULT_CHART_HEIGHT,
    }
}

/// 绘制紧凑卡片并传入可用内容宽度。示例：统计块 -> 带边框的指标。
fn card(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui, f32)) {
    ant::card_with(
        ui,
        "",
        ant::CardOptions {
            small: true,
            width: Some(width),
            ..Default::default()
        },
        |ui| {
            let inner = ui.available_width();
            add(ui, inner);
        },
    );
}

fn render_markdown(
    ui: &mut Ui,
    view: &mut LivePanelView,
    key: &str,
    width: f32,
    ctx: &PanelRenderCtx<'_>,
    out: &mut PanelRenderOutput,
) {
    let chart_gpu = view.chart_gpu.clone();
    let focused = view.diagram_focus_in(key);
    let full = ctx
        .full
        .then(|| Vec2::new(width, (ui.clip_rect().height() - FULL_MARGIN).max(120.0)));
    let math = view
        .math
        .as_ref()
        .map(|math| MathPaint::new(math.math(), ctx.math_rasters, ui.ctx()).with_full(full));
    let tikz = view
        .math
        .as_ref()
        .map(|math| MathPaint::new(math.tikz(), ctx.math_rasters, ui.ctx()).with_full(full));
    let typst = view
        .math
        .as_ref()
        .map(|math| MathPaint::new(math.typst(), ctx.math_rasters, ui.ctx()).with_full(full));
    let Some(PanelMarkdown { blocks, charts, .. }) = view.markdown.get_mut(key) else {
        return;
    };
    let Some(blocks) = blocks.as_ref() else {
        ui.label(RichText::new("…").color(theme::muted()));
        return;
    };
    // mermaid 视口按面板底色铺底，没有色块边框。
    let surface = panel_surface(ui, ctx.kind);
    let space = full.map_or(FigureSpace::Page(view.page_height), FigureSpace::Full);
    let mut chart_ctx = ChartRenderContext::new(charts, ctx.mode, space)
        .with_gpu(chart_gpu)
        .with_surface(surface)
        .with_diagram_focus(focused)
        .with_rasters(ctx.math_rasters, ui.ctx());
    // 公式状态是整个面板一份（块里的序号已按面板顺序编好）。
    let mut preview_ctx = markdown_preview::PreviewRenderContext {
        charts: Some(&mut chart_ctx),
        math: math.as_ref(),
        tikz: tikz.as_ref(),
        typst: typst.as_ref(),
        typst_notice: ctx.typst_notice,
        full,
    };
    markdown_preview::render_blocks_with_metrics(ui, blocks, width, ctx.mode, &mut preview_ctx);
    out.math_requests.extend(chart_ctx.take_raster_requests());
    let (commands, next_frame) = chart_ctx.finish();
    if let Some(math) = math {
        out.math_requests.extend(math.into_requests());
    }
    if let Some(tikz) = tikz {
        out.math_requests.extend(tikz.into_requests());
    }
    if let Some(typst) = typst {
        out.math_requests.extend(typst.into_requests());
    }
    for (id, command) in commands {
        out.events.push(LivePanelViewEvent::MarkdownChart {
            key: key.to_string(),
            id,
            command,
        });
    }
    out.wake(next_frame);
}

fn render_chart(
    ui: &mut Ui,
    view: &mut LivePanelView,
    key: &str,
    rev: u64,
    spec: &ChartBlock,
    width: f32,
    language: AppLanguage,
    out: &mut PanelRenderOutput,
) {
    let height = chart_block_height(spec.height).clamp(120.0, 1800.0);
    let size = Vec2::new(width, height);
    let held = view.chart_focused(key);
    let Some(entry) = view.charts.get_mut(key) else {
        placeholder(
            ui,
            size,
            i18n::text(language, "Preparing chart…"),
            theme::muted(),
        );
        return;
    };
    if let Some(chart) = entry.chart.as_mut() {
        if chart.uses_gpu() != view.chart_gpu.is_some() {
            chart.set_gpu(view.chart_gpu.clone());
        }
        let focus = crate::workspace::markdown_chart::response_focus(ui);
        let response = chart.show_scene(ui, size, &entry.state);
        let opens = response.response.clicked()
            && response.response.has_focus() == (focus == Some(response.response.id));
        if opens {
            figure_click::note(ui.ctx(), PanelUiCommand::ShowChart(rev));
        }
        // 键盘模式（`keys` 徽标）与 app 记下的不一致时上报：持有期间 Agent 终端让出键盘（与 md 块里的图同一规则）。
        let has = response.response.has_focus();
        if has != held {
            out.events.push(LivePanelViewEvent::ChartFocus {
                key: key.to_string(),
                focused: has,
            });
        }
        if let Some(job) = response.build {
            out.events.push(LivePanelViewEvent::ChartBuildScene {
                key: key.to_string(),
                job: Box::new(job),
            });
        }
        if !response.actions.is_empty() && !opens {
            out.events.push(LivePanelViewEvent::ChartActions {
                key: key.to_string(),
                actions: response.actions,
            });
        }
        out.wake(response.next_frame);
        let srcs = entry.images.wanted(chart.image_sources());
        if !srcs.is_empty() {
            out.events.push(LivePanelViewEvent::ChartLoadImages {
                key: key.to_string(),
                srcs,
            });
        }
    } else if let Some(error) = &entry.error {
        placeholder(ui, size, error, theme::danger());
    } else {
        placeholder(
            ui,
            size,
            i18n::text(language, "Preparing chart…"),
            theme::muted(),
        );
    }
}

fn placeholder(ui: &mut Ui, size: Vec2, text: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_stroke(
        rect,
        CornerRadius::same(theme::RADIUS_MD),
        Stroke::new(1.0, theme::border()),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(12.0),
        color,
    );
}

fn render_progress(
    ui: &mut Ui,
    fraction: Option<f64>,
    label: Option<&str>,
    width: f32,
    running: bool,
) {
    if let Some(label) = label {
        ant::typography(ui, ant::TextKind::Body, label);
    }
    if fraction.is_none() && running {
        ant::spin(ui, "");
    } else {
        ant::progress_with(
            ui,
            fraction.unwrap_or_default() as f32,
            ant::ProgressOptions {
                width,
                show_info: fraction.is_some(),
                ..Default::default()
            },
            ant::ProgressPresentation::default(),
        );
    }
}

fn tone_color(tone: Tone) -> Color32 {
    match tone {
        Tone::Good => theme::success(),
        Tone::Bad => theme::danger(),
        Tone::Neutral => theme::muted(),
    }
}

fn render_stat(
    ui: &mut Ui,
    value: &str,
    label: Option<&str>,
    delta: Option<&str>,
    tone: Tone,
    width: f32,
) {
    card(ui, width, |ui, inner| {
        let value_color = if matches!(tone, Tone::Neutral) {
            theme::text()
        } else {
            tone_color(tone)
        };
        ant::statistic_with(
            ui,
            label.unwrap_or(""),
            value,
            ant::StatisticOptions {
                value_color: Some(value_color),
                suffix: if inner >= 180.0 {
                    delta.unwrap_or("")
                } else {
                    ""
                },
                formatter: Some(&str::to_owned),
                ..Default::default()
            },
        );
        if inner < 180.0
            && let Some(delta) = delta
        {
            let kind = match tone {
                Tone::Good => ant::TextKind::Success,
                Tone::Bad => ant::TextKind::Danger,
                Tone::Neutral => ant::TextKind::Secondary,
            };
            ant::typography(ui, kind, delta);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_log(
    ui: &mut Ui,
    view: &mut LivePanelView,
    key: &str,
    rev: u64,
    lines: Option<&std::collections::VecDeque<String>>,
    keep: usize,
    width: f32,
    mode: theme::ThemeMode,
) {
    let dark = matches!(mode, theme::ThemeMode::Dark);
    let ppp = ui.ctx().pixels_per_point().to_bits();
    let cached = view
        .logs
        .get(key)
        .is_some_and(|(cached_rev, cached_dark, cached_ppp, _)| {
            *cached_rev == rev && *cached_dark == dark && *cached_ppp == ppp
        });
    if !cached {
        // 版本变了才排版一次；之后每帧只画缓存的 galley（egui 按裁剪区跳过不可见行）。
        let job = ansi_layout_job(
            lines.into_iter().flatten().map(String::as_str),
            FontId::monospace(12.0),
            dark,
        );
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        view.logs.insert(key.to_string(), (rev, dark, ppp, galley));
    }
    let Some((_, _, _, galley)) = view.logs.get(key) else {
        return;
    };
    let galley = galley.clone();
    let visible_rows = keep.clamp(3, 16) as f32;
    card(ui, width, |ui, _| {
        ant::AntScrollArea::both()
            .id_salt(("live-panel-log", key))
            .max_height(visible_rows * 16.0)
            .stick_to_bottom(true)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if galley.is_empty() {
                    ant::typography(ui, ant::TextKind::Secondary, "(no output)");
                } else {
                    // A label, so that lines can be selected and copied.
                    ui.add(egui::Label::new(galley));
                }
            });
    });
}

/// ANSI SGR 前景色 / 粗体 -> egui LayoutJob（其他转义序列丢弃）。
pub(crate) fn ansi_layout_job<'a>(
    lines: impl Iterator<Item = &'a str>,
    font: FontId,
    dark: bool,
) -> LayoutJob {
    let default = if dark {
        theme::text_for(theme::ThemeMode::Dark)
    } else {
        theme::text_for(theme::ThemeMode::Light)
    };
    let mut job = LayoutJob::default();
    let mut first = true;
    for line in lines {
        if !first {
            job.append("\n", 0.0, TextFormat::simple(font.clone(), default));
        }
        first = false;
        let mut color = default;
        let mut chars = line.chars().peekable();
        let mut text = String::new();
        let flush = |job: &mut LayoutJob, text: &mut String, color: Color32| {
            if !text.is_empty() {
                job.append(text, 0.0, TextFormat::simple(font.clone(), color));
                text.clear();
            }
        };
        while let Some(ch) = chars.next() {
            if ch != '\u{1b}' {
                if ch != '\r' {
                    text.push(ch);
                }
                continue;
            }
            // ESC [ params final
            if chars.peek() != Some(&'[') {
                continue;
            }
            chars.next();
            let mut params = String::new();
            let mut final_byte = None;
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    final_byte = Some(next);
                    break;
                }
                params.push(next);
            }
            if final_byte != Some('m') {
                continue;
            }
            flush(&mut job, &mut text, color);
            color = apply_sgr(&params, color, default, dark);
        }
        flush(&mut job, &mut text, color);
    }
    job
}

fn apply_sgr(params: &str, current: Color32, default: Color32, dark: bool) -> Color32 {
    let codes = params
        .split(';')
        .map(|part| part.parse::<u16>().unwrap_or(0))
        .collect::<Vec<_>>();
    let mut color = current;
    let mut index = 0;
    while index < codes.len() {
        match codes[index] {
            0 | 39 => color = default,
            code @ 30..=37 => color = ansi_color((code - 30) as u8, dark, default),
            code @ 90..=97 => color = ansi_color((code - 90 + 8) as u8, dark, default),
            38 => match codes.get(index + 1) {
                Some(5) => {
                    if let Some(n) = codes.get(index + 2) {
                        color = ansi_256(*n as u8, dark, default);
                    }
                    index += 2;
                }
                Some(2) => {
                    if let (Some(r), Some(g), Some(b)) = (
                        codes.get(index + 2),
                        codes.get(index + 3),
                        codes.get(index + 4),
                    ) {
                        color = Color32::from_rgb(*r as u8, *g as u8, *b as u8);
                    }
                    index += 4;
                }
                _ => {}
            },
            48 => {
                // 背景色不画：跳过参数。
                index += match codes.get(index + 1) {
                    Some(5) => 2,
                    Some(2) => 4,
                    _ => 0,
                };
            }
            _ => {}
        }
        index += 1;
    }
    color
}

/// 16 色调色板（按明暗主题调整黑 / 白，保证可读）。
fn ansi_color(index: u8, dark: bool, default: Color32) -> Color32 {
    let muted = if dark {
        Color32::from_rgb(0x94, 0xA3, 0xB8)
    } else {
        Color32::from_rgb(0x64, 0x74, 0x8B)
    };
    match index {
        0 => {
            if dark {
                muted
            } else {
                Color32::from_rgb(0x1F, 0x29, 0x37)
            }
        }
        1 => Color32::from_rgb(0xDC, 0x26, 0x26),
        2 => Color32::from_rgb(0x16, 0xA3, 0x4A),
        3 => Color32::from_rgb(0xCA, 0x8A, 0x04),
        4 => Color32::from_rgb(0x25, 0x63, 0xEB),
        5 => Color32::from_rgb(0xC0, 0x26, 0xD3),
        6 => Color32::from_rgb(0x08, 0x91, 0xB2),
        7 => {
            if dark {
                default
            } else {
                muted
            }
        }
        8 => muted,
        9 => Color32::from_rgb(0xEF, 0x44, 0x44),
        10 => Color32::from_rgb(0x22, 0xC5, 0x5E),
        11 => Color32::from_rgb(0xEA, 0xB3, 0x08),
        12 => Color32::from_rgb(0x3B, 0x82, 0xF6),
        13 => Color32::from_rgb(0xD9, 0x46, 0xEF),
        14 => Color32::from_rgb(0x06, 0xB6, 0xD4),
        _ => default,
    }
}

fn ansi_256(index: u8, dark: bool, default: Color32) -> Color32 {
    match index {
        0..=15 => ansi_color(index, dark, default),
        16..=231 => {
            let n = index - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Color32::from_rgb(level(n / 36), level((n / 6) % 6), level(n % 6))
        }
        _ => {
            let gray = 8 + (index - 232) * 10;
            Color32::from_rgb(gray, gray, gray)
        }
    }
}

/// 沿纵轴绘制协议中的步骤。示例：Failed -> 错误步骤，Skipped -> 跳过图标。
fn render_steps(ui: &mut Ui, items: &[crate::workspace::panel::protocol::StepItem], width: f32) {
    let steps = items
        .iter()
        .map(|item| {
            let mut step = ant::StepItem::new(&item.text);
            step.status = Some(match item.state {
                StepState::Done => ant::StepStatus::Finish,
                StepState::Doing => ant::StepStatus::Process,
                StepState::Failed => ant::StepStatus::Error,
                StepState::Skipped | StepState::Todo => ant::StepStatus::Wait,
            });
            if item.state == StepState::Skipped {
                step.icon = ant::OfficialIcon::find("minus", ant::IconStyle::Outlined);
            }
            step
        })
        .collect::<Vec<_>>();
    ui.vertical(|ui| {
        ui.set_width(width);
        ant::steps_with(
            ui,
            &steps,
            0,
            ant::StepsOptions {
                orientation: ant::StepsOrientation::Vertical,
                size: ant::Size::Small,
                ..Default::default()
            },
            None,
        );
    });
}

fn render_image(
    ui: &mut Ui,
    path: Option<&std::path::Path>,
    height: Option<u32>,
    width: f32,
    images: LocalImages<'_>,
    language: AppLanguage,
) {
    let Some(path) = path else {
        ant::typography(ui, ant::TextKind::Secondary, "(no image)");
        return;
    };
    if let Some(image) = images.image_ref(path) {
        let height = block_height_px(height, markdown_preview::IMAGE_HEIGHT);
        markdown_preview::show_image(ui, image, Some(path), Vec2::new(width, height));
    } else if let Some(error) = images.error(path) {
        ant::typography(
            ui,
            ant::TextKind::Danger,
            format!("{}: {error}", path.display()),
        );
    } else {
        placeholder(
            ui,
            Vec2::new(width, 64.0),
            i18n::text(language, "Loading image…"),
            theme::muted(),
        );
    }
}

#[cfg(test)]
#[path = "live_panel_test.rs"]
mod tests;
