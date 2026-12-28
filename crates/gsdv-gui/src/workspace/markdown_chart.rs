//! egui Markdown 预览里的 ```` ```chart ```` 块。
//!
//! 预览是自研的 pulldown-cmark 渲染器（`markdown_preview`，没有用 egui_commonmark），所以 chart 块
//! 直接成为一种 [`MarkdownBlock`](crate::workspace::markdown_preview::MarkdownBlock)：
//! 解析（后台）时识别围栏、算稳定标识与尺寸提示；绘制时按块状态画图表（正文里的一幅图，没有标题栏、
//! 按钮与边框）；只有出错时画一个写明文件 / spec 与原因的内联错误框。
//!
//! 事件流（全部经唯一 `AppEvent` 队列）：
//! - `MarkdownParsed` / `DocumentLoaded` 处理函数调用 [`MarkdownCharts::sync`]：按块标识保留已有结果，
//!   新块进入 `Pending`，同一位置被改动的块沿用旧图表与交互状态直到新结果到达；
//! - 预览绘制遇到尚未构建（或主题背景变了）的块，收集 [`MarkdownChartCommand::Prepare`]；
//!   图表绘制返回的交互动作收集成 `Apply`。
//!   绘制结束且本 pass 不会被 egui 丢弃时，命令作为 `AppEvent::MarkdownChartCommand` 投递；
//! - `Prepare` 处理函数只派发后台任务（[`PreparedChart::build`]：解析 spec、注入主题背景、
//!   `termchart` prepare），完成后投递 `AppEvent::MarkdownChartPrepared`，处理函数只合并状态；
//! - 影响块高度的变化（错误、首次结果）让文档的预览 metrics 失效，下一帧重新测量。
//!
//! 像素图表由 [`paint_chart`] 用 `eguichart` 绘制（G2 像素布局、抗锯齿、交互）；滚轮缩放只在图表
//! 有焦点或按住 Ctrl 时生效，其余滚轮照常滚动预览。
//!
//! 布局与细分（`eguichart` 的场景）不在 UI 线程做（`docs/eguichart-gpu-design.md` §5）：
//! - 场景过期（数据、尺寸、交互状态变了）且估计耗时在同步预算内（小图）：绘制时同帧构建；
//! - 否则收集 [`MarkdownChartCommand::BuildScene`]，处理函数 [`MarkdownCharts::begin_scene`] 后派发后台
//!   构建，完成后投递 `AppEvent::ChartSceneReady`，处理函数 [`MarkdownCharts::accept_scene`] 只换入 `Arc`；
//!   期间继续画旧场景（大图 resize 时晚 1～2 帧）。

use crate::workspace::chart_image::{self, ChartImages};
use crate::workspace::markdown_board::BoardRasters;
use crate::workspace::markdown_diagram::FigureSpace;
use crate::workspace::markdown_preview::{self, MarkdownBlock};
use crate::workspace::math_raster::{MathRasters, RasterRequest};
use crate::workspace::{chart_block, theme};
use eframe::egui::{
    self, Color32, FontId, Frame, Label, Margin, Rect, RichText, Sense, Stroke, Ui, UiBuilder, Vec2,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

/// GUI 每个 spec px 的高度（points）。终端里 16px = 1 行（`chart_block::chart_rows`），
/// GUI 里一行正文约 24pt：同一个 spec 在两边占差不多的行数，比例一致（`height: 192` 在 TUI 是
/// 12 行、在 GUI 是 288pt）。G2 像素布局的标题、坐标轴与留白比终端里的单行占得多，1:1 显得局促。
pub(crate) const GUI_POINTS_PER_SPEC_PX: f32 = 1.5;
/// spec 没写 `height` 时的图表高度：与 TUI 默认的 16 行相同比例（16 × 16px × 1.5 = 384pt）。
pub(crate) const DEFAULT_CHART_HEIGHT: f32 =
    chart_block::DEFAULT_CHART_ROWS as f32 * 16.0 * GUI_POINTS_PER_SPEC_PX;
/// 图表最小高度。
pub(crate) const MIN_CHART_HEIGHT: f32 = 120.0;
/// 图表最大高度（避免写错的 spec 撑出超长空白）。
pub(crate) const MAX_CHART_HEIGHT: f32 = 1600.0;

/// spec 顶层声明的像素尺寸（解析时算好，绘制时不再扫描源码）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ChartSizeHint {
    /// 顶层 `width`（px）。
    pub width_px: Option<u32>,
    /// 顶层 `height`（px）。
    pub height_px: Option<u32>,
}

impl ChartSizeHint {
    /// 从 spec 源码读取顶层尺寸；非正数或非法值视为未指定。
    ///
    /// 适用场景：后台解析 Markdown。示例：`{"height": 240}` -> `height_px = Some(240)`。
    pub(crate) fn from_source(source: &str) -> Self {
        Self::from_hint(chart_block::spec_size_hint(source))
    }

    /// 由 spec 尺寸（px）换算；非正数或非法值视为未指定。
    pub(crate) fn from_hint(hint: chart_block::SpecSizeHint) -> Self {
        let px = |value: Option<f64>| {
            value
                .filter(|value| *value >= 1.0)
                .map(|value| value.round().min(f64::from(u32::MAX)) as u32)
        };
        Self {
            width_px: px(hint.width),
            height_px: px(hint.height),
        }
    }
}

/// 预览中的一个 chart 块。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChartBlock {
    /// 稳定标识：与 TUI 相同（`markdoc::fence::fenced_block_id`）。只改其他段落时不变。
    pub id: u64,
    /// spec 原文。
    pub source: Arc<str>,
    /// 围栏 info（`chart file=charts/a.json`）。
    pub info: Arc<str>,
    /// `file=` 引用的 spec 文件（错误框里写明）。
    pub file: Option<Arc<str>>,
    /// 尺寸提示。
    pub size: ChartSizeHint,
}

/// 图表内容区尺寸（points）：宽度为可用宽度（spec 写了更窄的 `width` 时取它，1px = 1pt），
/// 高度为 spec `height` × [`GUI_POINTS_PER_SPEC_PX`] 或默认 384，夹在 `[120, 1600]`。
///
/// 适用场景：测量与绘制 chart 块。示例：可用 600、`{"width": 400, "height": 192}` -> 400 x 288。
pub(crate) fn chart_body_size(size: ChartSizeHint, available_width: f32) -> Vec2 {
    let available_width = available_width.max(1.0);
    let width = size
        .width_px
        .map_or(available_width, |width| (width as f32).min(available_width));
    let height = size
        .height_px
        .map_or(DEFAULT_CHART_HEIGHT, |height| {
            height as f32 * GUI_POINTS_PER_SPEC_PX
        })
        .clamp(MIN_CHART_HEIGHT, MAX_CHART_HEIGHT);
    Vec2::new(width.max(1.0), height)
}

/// 解析时给 chart 块编号：完全相同的块按出现次序区分（与 TUI 的标识一致）。
#[derive(Default)]
pub(crate) struct ChartOccurrences(HashMap<(String, u64), usize>);

impl ChartOccurrences {
    /// 生成文档顺序上的下一个 chart 块。
    ///
    /// 适用场景：解析到 ```` ```chart ```` 围栏结束。示例：两个相同的块 -> 不同标识。
    pub(crate) fn block(&mut self, info: &str, source: String) -> ChartBlock {
        let info = info.trim();
        let id = self.id(info, &source);
        ChartBlock {
            id,
            size: ChartSizeHint::from_source(&source),
            source: Arc::from(source),
            file: chart_block::fence_file(info).map(Arc::from),
            info: Arc::from(info),
        }
    }

    /// 文档顺序上下一个围栏块（chart 或 mermaid）的稳定标识：与 TUI 相同；完全相同的块按出现次序区分。
    ///
    /// 示例：两个相同的 ```` ```mermaid ```` 块 -> 不同标识；只改别的段落 -> 标识不变。
    pub(crate) fn id(&mut self, info: &str, source: &str) -> u64 {
        let info = info.trim();
        let content = xxhash_rust::xxh3::xxh3_64(source.as_bytes());
        let count = self.0.entry((info.to_string(), content)).or_insert(0);
        let id = markdoc::fence::fenced_block_id(info, source, *count);
        *count += 1;
        id
    }
}

/// 后台准备好的图表：spec 已解析、主题背景已注入、termchart 已 prepare，包在 `eguichart::Chart` 里
/// （像素布局 / 网格缓存随它保存，绘制时按尺寸与状态复用）。
pub(crate) struct PreparedChart {
    chart: eguichart::Chart,
    /// 用了 `file=` 时合成 spec 的尺寸（块内容里不一定有 `height`）。
    size: Option<ChartSizeHint>,
    /// 合成 spec 文本长度（morph 上限）。
    spec_len: usize,
}

impl std::fmt::Debug for PreparedChart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedChart").finish_non_exhaustive()
    }
}

impl PreparedChart {
    #[cfg(test)]
    /// 解析并 prepare（可能较慢，只在后台线程调用）。
    ///
    /// 适用场景：`MarkdownChartCommand::Prepare` 派发的后台任务。示例：非法 JSON -> `Err("invalid JSON: …")`。
    pub(crate) fn build(source: &str, background: &str) -> Result<Self, String> {
        Self::build_resolved(source, "chart", None, background).0
    }

    /// 先解析块引用的外部文件（`file=`、fetch 数据，相对 `origin`），再构建；同时返回读过的文件
    /// （出错时也有），宿主观察它们以便改动后刷新。只在后台线程调用。
    ///
    /// 示例：`chart file=charts/a.json` + 空内容 -> 读 `charts/a.json` 构建；文件不存在 -> `Err("charts/a.json: file not found")`。
    pub(crate) fn build_resolved(
        source: &str,
        info: &str,
        origin: Option<&termchart::source::Origin>,
        background: &str,
    ) -> (Result<Self, String>, Vec<termchart::source::Dep>) {
        let resolved = chart_block::build_chart_resolved(source, info, origin, Some(background));
        let size = resolved.size.map(ChartSizeHint::from_hint);
        let spec_len = resolved.spec_len;
        let result = resolved.result.map(|chart| {
            // spec 写明了 enter 动画（作者要它）时第一次显示播放，与 TUI 预览一致；没写的图表打开文档时
            // 直接显示终态。
            let enter = declares_enter(chart.spec());
            let mut chart = eguichart::Chart::from_core(chart);
            chart.set_animate_enter(enter);
            Self {
                chart,
                size,
                spec_len,
            }
        });
        (result, resolved.deps)
    }

    /// 共享核心（spec、prepare 结果）。
    pub(crate) fn core(&self) -> &termchart::Chart {
        self.chart.core()
    }

    /// 共享核心（可变）：绘制后端的布局 / 栅格缓存需要。
    pub(crate) fn core_mut(&mut self) -> &mut termchart::Chart {
        self.chart.core_mut()
    }

    /// 首次显示时播放 enter 动画（Live Panel 的 md 图表开启）。
    pub(crate) fn set_animate_enter(&mut self, on: bool) {
        self.chart.set_animate_enter(on);
    }
}

/// spec（或它的某个子视图）是否明确要求 enter 动画：`animate.enter`（不是 `false`）、逐图元的
/// `encode.enterDelay` / `enterDuration` / `enterType`，或 `timingKeyframe` 组合。
///
/// 示例：`{"animate": {"enter": {"type": "growInY"}}}` -> `true`；`{"type": "interval"}` -> `false`；
/// `{"animate": false}` -> `false`；`{"children": [{"encode": {"enterDelay": "t"}}]}` -> `true`。
pub(crate) fn declares_enter(spec: &termchart::Opt) -> bool {
    let animate = spec.get("animate");
    if animate.is_false() {
        return false;
    }
    let enter = animate.get("enter");
    let encode = spec.get("encode");
    (!enter.is_null() && !enter.is_false())
        || ["enterDelay", "enterDuration", "enterType"]
            .iter()
            .any(|key| !encode.get(key).is_null())
        || spec.get("type").str() == Some("timingKeyframe")
        || spec.get("children").arr().iter().any(declares_enter)
}

/// egui 侧图表交互状态（悬停、图例过滤、框选、缩放……），归 app 状态所有。
///
/// 只经 `AppEvent::MarkdownChartCommand`（`Apply`）修改；绘制路径只读。
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ChartUiState {
    /// 与 termchart / eguichart 共用的交互状态。
    pub chart: termchart::ChartState,
}

/// [`paint_chart`] 的结果。
#[derive(Debug, Default)]
pub(crate) struct ChartPaintOutput {
    /// 交给宿主经 `AppEvent` 应用到 [`ChartUiState`] 的动作。
    pub actions: Vec<termchart::Action>,
    /// 动画进行中时下一帧的时间（只用作唤醒）。
    pub next_frame: Option<Instant>,
    /// 绘制后还缺的图片地址（宿主后台加载后提供）。
    pub images: Vec<String>,
    /// 需要后台构建的场景（大图；小图已在本帧构建）。
    pub build: Option<eguichart::SceneJob>,
    /// The figure itself was clicked (not its `keys` badge).
    pub clicked: bool,
    /// 画完后图表是否持有 egui 焦点（键盘模式）；只预建场景、没有画时为 `None`。
    pub focused: Option<bool>,
}

/// 用 eguichart 画图表。
///
/// 约定：
/// - `rect` 已由调用方按 [`chart_body_size`] 分配（`Sense::hover`），只在可见时调用；图表在
///   `ui.new_child(UiBuilder::new().max_rect(rect))` 里分配自己的交互区域；
/// - 只读 `state`；交互产生的动作放进返回值，由宿主作为 `AppEvent` 应用，
///   不在这里修改 app 状态（egui multipass 可能对同一帧调用多次）；
/// - 场景（布局 + 细分）缓存在 `chart` 里，多次调用不重建；过期的大图场景放进返回值的 `build`，
///   由宿主在后台构建（[`eguichart::Chart::show_scene`]）。
pub(crate) fn paint_chart(
    ui: &mut Ui,
    rect: Rect,
    chart: &mut PreparedChart,
    state: &ChartUiState,
    mode: theme::ThemeMode,
    gpu: Option<&eguichart::gpu::ChartGpu>,
) -> ChartPaintOutput {
    let _ = mode; // 主题背景已在构建时注入 spec。
    if chart.chart.uses_gpu() != gpu.is_some() {
        chart.chart.set_gpu(gpu.cloned());
    }
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    let focused = response_focus(ui);
    let response = chart
        .chart
        .show_scene(&mut child, rect.size(), &state.chart);
    ChartPaintOutput {
        actions: response.actions,
        next_frame: response.next_frame,
        images: chart.chart.image_sources(),
        build: response.build,
        clicked: response.response.clicked()
            && response.response.has_focus() == (focused == Some(response.response.id)),
        focused: Some(response.response.has_focus()),
    }
}

/// The widget with the keyboard before a figure is drawn, to tell a click on its `keys` badge (which
/// changes it) from one on the figure.
pub(crate) fn response_focus(ui: &Ui) -> Option<egui::Id> {
    ui.memory(|memory| memory.focused())
}

/// 视口附近（还不可见）的图：场景过期时只派发后台构建，不画。
fn prefetch_chart(
    ui: &Ui,
    rect: Rect,
    chart: &mut PreparedChart,
    state: &ChartUiState,
    gpu: Option<&eguichart::gpu::ChartGpu>,
) -> Option<ChartPaintOutput> {
    if chart.chart.uses_gpu() != gpu.is_some() {
        chart.chart.set_gpu(gpu.cloned());
    }
    let job = chart.chart.scene_job(
        rect,
        &state.chart,
        ui.ctx().pixels_per_point(),
        Instant::now(),
    )?;
    Some(ChartPaintOutput {
        actions: Vec::new(),
        next_frame: None,
        images: Vec::new(),
        build: Some(job),
        clicked: false,
        focused: None,
    })
}

/// 图表块当前内容。
enum ChartBody {
    /// 等待后台构建。
    Pending,
    /// 可绘制的图表。
    Ready(Box<PreparedChart>),
    /// spec 错误（可读信息）。
    Failed(String),
}

/// 单个 chart 块的状态。
pub(crate) struct ChartEntry {
    /// 当前 spec 原文。
    source: Arc<str>,
    /// 围栏 info（解析 `file=`）。
    info: Arc<str>,
    /// 合成 spec 的尺寸（`file=` 块，构建后才知道）；`None` 时用块内容里的尺寸。
    size: Option<ChartSizeHint>,
    /// 合成 spec 文本长度（morph 上限）。
    spec_len: usize,
    body: ChartBody,
    /// 已派发构建所用的主题背景；`None` 表示还没派发（或源码 / 主题变了需要重新派发）。
    requested: Option<Arc<str>>,
    /// 原文被改动、旧图表仍在显示，新结果还没到。
    updating: bool,
    /// 交互状态。
    ui: ChartUiState,
    /// 最近一次在视口或视口附近的 pass（`cumulative_pass_nr`；GPU 预算按它释放最久没看的图）。
    seen: u64,
}

impl markdoc::fence::BlockEntry for ChartEntry {
    /// （原文，围栏 info）。
    type Block = (Arc<str>, Arc<str>);

    /// 新块等待构建。示例：`fresh((spec, "chart"))` -> `ChartBody::Pending`、未派发。
    fn fresh((source, info): Self::Block) -> Self {
        Self {
            spec_len: source.len(),
            source,
            info,
            size: None,
            body: ChartBody::Pending,
            requested: None,
            updating: false,
            ui: ChartUiState::default(),
            seen: 0,
        }
    }

    /// 原文被改动：旧图表与交互状态沿用到新结果到达。
    ///
    /// 示例：已画出的块改了数据 -> `updating = true`、重新派发；还没画出的 -> 回到 Pending。
    fn renew(&mut self, (source, info): Self::Block) {
        self.updating = self.is_ready();
        if !self.updating {
            self.body = ChartBody::Pending;
        }
        self.source = source;
        self.info = info;
        self.requested = None;
    }
}

impl ChartEntry {
    /// 测试辅助：交互状态。示例：点图例后 -> 过滤集合非空。
    #[cfg(test)]
    pub(crate) fn ui_state(&self) -> &ChartUiState {
        &self.ui
    }

    /// 测试辅助：spec 错误。示例：非法 JSON -> `Some("invalid JSON: …")`。
    #[cfg(test)]
    pub(crate) fn error(&self) -> Option<&str> {
        match &self.body {
            ChartBody::Failed(message) => Some(message),
            ChartBody::Pending | ChartBody::Ready(_) => None,
        }
    }

    /// 是否已有可绘制的图表（包括改动后等待新结果期间沿用的旧图表）。
    pub(crate) fn is_ready(&self) -> bool {
        matches!(self.body, ChartBody::Ready(_))
    }

    /// 是否已经用该背景派发（或完成）构建。
    fn prepared_for(&self, background: &str) -> bool {
        self.requested.as_deref() == Some(background)
    }
}

/// 预览发给 app 的 chart 块命令（经 `AppEvent::MarkdownChartCommand`）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MarkdownChartCommand {
    /// 用该主题背景构建图表（首次显示或主题变化）。
    Prepare {
        /// 注入 spec 的宿主背景（`#rrggbb`）。
        background: Arc<str>,
    },
    /// 应用图表交互动作。
    Apply(Vec<termchart::Action>),
    /// 图表缺这些图片（app 派发后台加载，已缓存的直接提供）。
    LoadImages(Vec<String>),
    /// 场景过期且估计耗时超出同步预算：在后台构建（同时只有一个，结果经 `AppEvent::ChartSceneReady` 回来）。
    BuildScene(Box<eguichart::SceneJob>),
    /// 释放 GPU 侧（离视口很远、文档的图表 GPU buffer 超出 [`PREVIEW_GPU_BUDGET`]；回到附近时后台重建）。
    ReleaseGpu,
    /// mermaid / g6 块的新状态（拖动、滚动、缩放、焦点后的按键、g6 的选中 / 悬停；`DiagramViews::set`）。
    DiagramView(Box<crate::workspace::diagram_view::DiagramView>),
    /// 画板的新视图（拖动、滚动、缩放；`BoardViews::set_browse`）。
    BoardView(eguidiagram::view::Browse),
    /// g6 块交互后要重排（拖动结束、折叠 / 展开）：app 编号后派发后台，结果经 `AppEvent::DiagramRelaid` 回来。
    DiagramRelayout(Box<crate::workspace::diagram::RelayoutJob>),
    /// 图（chart / mermaid / g6 块）的键盘焦点变了（`true` = 点 `keys` 徽标后取得，`false` = 再点徽标 / Esc / 点别处后
    /// 让出）。只有跟踪焦点的宿主（Live Panel，[`ChartRenderContext::with_diagram_focus`]）发；文档预览忽略。
    DiagramFocus(bool),
}

/// 一篇文档的图表 GPU buffer 预算（实例、网格、像素场；层缓存纹理另有 eguichart 的全局 64 MB 预算）。
/// 超出时按最久没到视口附近的顺序释放离视口超过一屏的图（[`MarkdownChartCommand::ReleaseGpu`]）。
pub(crate) const PREVIEW_GPU_BUDGET: u64 = 128 << 20;

/// 要释放 GPU 侧的图：`charts` 是按最近看到的 pass 升序排好的（pass，id，字节数），总量超出 `budget` 时
/// 从最久没看的开始释放，直到不超出；这个 pass 在视口附近的图（`seen >= pass`）不释放。
pub(crate) fn release_order(charts: &[(u64, u64, u64)], pass: u64, budget: u64) -> Vec<u64> {
    let mut total: u64 = charts.iter().map(|c| c.2).sum();
    let mut out = Vec::new();
    for &(seen, id, bytes) in charts {
        if total <= budget || seen >= pass {
            break;
        }
        out.push(id);
        total -= bytes;
    }
    out
}

/// 视口上下各一屏之内算"附近"：滚到这里就在后台预建场景，滚到视口时已经就绪（不闪）。
fn near_viewport(ui: &Ui, rect: Rect) -> bool {
    let clip = ui.clip_rect();
    clip.expand2(egui::vec2(0.0, clip.height()))
        .intersects(rect)
}

/// 场景构建结果的归属（`AppEvent::ChartSceneReady`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChartSceneOwner {
    /// 文档预览里的 chart 块（按 workspace 路径路由：序号会因关闭 workspace 移位）。
    Markdown {
        workspace: std::path::PathBuf,
        id: u64,
    },
    /// Live Panel md 块里的 chart 块。
    LivePanelMarkdown { key: String, id: u64 },
    /// Live Panel 的流式图表块。
    LivePanelChart { key: String },
}

/// 一个文档里的全部 chart 块（`DocumentState` 拥有）。
#[derive(Default)]
pub(crate) struct MarkdownCharts {
    /// 文档顺序的 chart 块及其状态。
    blocks: markdoc::fence::BlockSet<ChartEntry>,
    /// 文档内图表共用的图片缓存。
    images: ChartImages,
    /// 同一文档里 ```` ```mermaid ```` / ```` ```g6 ```` 块的状态（与 chart 块共用同步、命令与 `file=` 观察）。
    diagrams: crate::workspace::diagram_view::DiagramViews,
    /// 画板（```` ```svg ````）的浏览与过渡状态。
    boards: crate::workspace::board_view::BoardViews,
}

impl std::fmt::Debug for MarkdownCharts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MarkdownCharts")
            .field("order", &self.blocks.order)
            .finish_non_exhaustive()
    }
}

impl MarkdownCharts {
    /// 按新解析的 blocks 同步 chart 块（`AppEvent` 处理函数里调用，只改内存状态）。
    ///
    /// 标识不变的块保留结果与交互状态（不重新 prepare）；消失的块丢弃；同一位置的块原文被改动时
    /// 沿用旧图表与交互状态直到新结果到达。返回块集合是否变化。
    pub(crate) fn sync(&mut self, blocks: &[MarkdownBlock]) -> bool {
        let boards_changed = self.boards.sync(blocks);
        let diagrams_changed = self.diagrams.sync(blocks) || boards_changed;
        let mut sources = Vec::new();
        markdown_preview::collect_chart_blocks(blocks, &mut sources);
        let order: Vec<u64> = sources.iter().map(|block| block.id).collect();
        let pairs = markdoc::fence::pair_by_position(&self.blocks.order, &order);
        let blocks = sources
            .into_iter()
            .map(|block| (block.id, (block.source.clone(), block.info.clone())))
            .collect();
        if !self.blocks.sync(blocks, &pairs) {
            return diagrams_changed;
        }
        true
    }

    /// 块的围栏 info（构建时解析 `file=`）。
    pub(crate) fn info(&self, id: u64) -> Option<Arc<str>> {
        self.blocks.entries.get(&id).map(|entry| entry.info.clone())
    }

    /// 块是否还在文档里。
    pub(crate) fn contains(&self, id: u64) -> bool {
        self.blocks.entries.contains_key(&id)
            || self.diagrams.contains(id)
            || self.boards.contains(id)
    }

    /// 换了一篇文档：丢掉图块的状态与绘制缓存（新文档的图不从上一篇的图过渡，g6 按首次显示播 enter）。
    ///
    /// 示例：`DocumentLoaded` 载入另一个文件 -> 调用一次，随后的 `sync` 把新块当作新块。
    pub(crate) fn forget_diagrams(&mut self) {
        self.diagrams.forget();
        self.boards = Default::default();
    }

    /// 是否是图块（mermaid / g6：`file=` 改动时重新解析文档，而不是重建图表）。
    pub(crate) fn is_diagram(&self, id: u64) -> bool {
        self.diagrams.contains(id) || self.boards.contains(id)
    }

    /// g6 块的重排派发前编号（`DiagramRelayout` 命令处理里调用）；块已消失时返回 `None`。
    ///
    /// 示例：拖动结束 -> `Some(1)`，app 随后派发后台重排。
    pub(crate) fn begin_relayout(
        &mut self,
        id: u64,
        job: &mut crate::workspace::diagram::RelayoutJob,
    ) -> Option<u64> {
        self.diagrams.begin_relayout(id, job)
    }

    /// 换入后台重排结果（只收最新代数；失败的丢弃）。返回块高度是否可能变化。
    ///
    /// 示例：折叠后的新几何到达 -> `true`（图的尺寸变了）。
    pub(crate) fn accept_relayout(
        &mut self,
        id: u64,
        job: &crate::workspace::diagram::RelayoutJob,
        result: crate::workspace::diagram::DiagramResult,
    ) -> bool {
        match result {
            Ok(layout) => self.diagrams.accept_relayout(id, job, layout),
            Err(error) => {
                log::warn!("g6 relayout failed: {}", error.text());
                false
            }
        }
    }

    /// 块引用的外部文件变了：沿用旧图表（标成更新中），下次绘制重新派发构建，结果到达时播放
    /// update 动画——与原文被编辑相同。块已消失时返回 `false`。
    pub(crate) fn files_changed(&mut self, id: u64) -> bool {
        let Some(entry) = self.blocks.entries.get_mut(&id) else {
            return false;
        };
        entry.updating = entry.is_ready();
        entry.requested = None;
        true
    }

    #[cfg(test)]
    /// 块状态。
    pub(crate) fn entry(&self, id: u64) -> Option<&ChartEntry> {
        self.blocks.entries.get(&id)
    }

    #[cfg(test)]
    /// 文档顺序的块标识。
    pub(crate) fn ids(&self) -> &[u64] {
        &self.blocks.order
    }

    /// 标记开始用 `background` 构建；已经在构建（或已完成）时返回 `None`，否则返回要构建的源码。
    ///
    /// 适用场景：`Prepare` 命令去重。示例：同一帧两次 Prepare -> 只派发一次。
    pub(crate) fn begin_prepare(&mut self, id: u64, background: &Arc<str>) -> Option<Arc<str>> {
        let entry = self.blocks.entries.get_mut(&id)?;
        if entry.prepared_for(background) {
            return None;
        }
        entry.requested = Some(background.clone());
        Some(entry.source.clone())
    }

    /// 装入后台结果。块已消失或背景过期（主题又变了）时丢弃。返回块高度是否可能变化。
    pub(crate) fn apply_prepared(
        &mut self,
        id: u64,
        background: &str,
        result: Result<PreparedChart, String>,
    ) -> bool {
        let Some(entry) = self.blocks.entries.get_mut(&id) else {
            return false;
        };
        if !entry.prepared_for(background) {
            return false;
        }
        match result {
            Ok(mut chart) => {
                entry.size = chart.size;
                entry.spec_len = chart.spec_len;
                // 与 TUI 一致：原文被改动（数据更新）时在原图表上换入新数据，播放 update 动画（morph），
                // 不是整张图替换后直接跳到新画面。关键帧图表与超大源码仍然替换。
                let morph = entry.updating
                    && entry.spec_len <= chart_block::MORPH_SOURCE_LIMIT
                    && chart.core().keyframe_step().is_none()
                    && matches!(&entry.body, ChartBody::Ready(old) if old.core().keyframe_step().is_none());
                match &mut entry.body {
                    ChartBody::Ready(old) if morph => {
                        let core = std::mem::replace(
                            chart.core_mut(),
                            termchart::Chart::new(termchart::Opt::Null),
                        );
                        old.chart.set_animate_updates(true);
                        old.core_mut().adopt_prepared(core);
                        self.images.provide_ready(&mut old.chart);
                    }
                    _ => {
                        self.images.provide_ready(&mut chart.chart);
                        entry.body = ChartBody::Ready(Box::new(chart));
                    }
                }
            }
            Err(message) => entry.body = ChartBody::Failed(message),
        }
        entry.updating = false;
        true
    }

    /// 应用预览发来的命令（`Prepare` 由 app 单独处理）。返回块高度是否可能变化。
    pub(crate) fn apply_command(&mut self, id: u64, command: MarkdownChartCommand) -> bool {
        if let MarkdownChartCommand::DiagramView(view) = command {
            // 图块：缩放变了时块高度跟着变（浏览控件的高度随缩放）。
            return self.diagrams.set(id, *view);
        }
        if let MarkdownChartCommand::BoardView(browse) = command {
            return self.boards.set_browse(id, browse);
        }
        let Some(entry) = self.blocks.entries.get_mut(&id) else {
            return false;
        };
        match command {
            MarkdownChartCommand::Prepare { .. }
            | MarkdownChartCommand::LoadImages(_)
            | MarkdownChartCommand::BuildScene(_) => false,
            MarkdownChartCommand::Apply(actions) => {
                for action in actions {
                    entry.ui.chart.apply(action);
                }
                false
            }
            MarkdownChartCommand::ReleaseGpu => {
                if let ChartBody::Ready(chart) = &mut entry.body {
                    chart.chart.release_gpu();
                }
                false
            }
            MarkdownChartCommand::DiagramView(_)
            | MarkdownChartCommand::BoardView(_)
            | MarkdownChartCommand::DiagramFocus(_)
            | MarkdownChartCommand::DiagramRelayout(_) => false,
        }
    }
}

impl MarkdownCharts {
    fn ready_chart(&mut self, id: u64) -> Option<&mut eguichart::Chart> {
        match &mut self.blocks.entries.get_mut(&id)?.body {
            ChartBody::Ready(chart) => Some(&mut chart.chart),
            ChartBody::Pending | ChartBody::Failed(_) => None,
        }
    }

    /// 块 `id` 的图表（测试用）。
    #[cfg(test)]
    pub(crate) fn chart_mut(&mut self, id: u64) -> Option<&mut eguichart::Chart> {
        self.ready_chart(id)
    }

    /// `BuildScene` 命令：块 `id` 的图表接受这次后台构建时返回 `true`（已有构建在进行、块已消失时为 `false`）。
    pub(crate) fn begin_scene(&mut self, id: u64, job: &eguichart::SceneJob) -> bool {
        self.ready_chart(id)
            .is_some_and(|chart| chart.begin_build(job))
    }

    /// 换入后台构建好的场景（O(1)；过期代数丢弃）。返回是否换入。
    pub(crate) fn accept_scene(&mut self, id: u64, scene: eguichart::ChartScene) -> bool {
        self.ready_chart(id)
            .is_some_and(|chart| chart.accept_scene(scene, Instant::now()))
    }

    /// 后台构建失败：清掉进行中的标记，下一帧重新请求。
    pub(crate) fn abandon_scene(&mut self, id: u64, generation: u64) {
        if let Some(chart) = self.ready_chart(id) {
            chart.abandon_build(generation);
        }
    }

    /// `LoadImages` 命令：已缓存的图片交给块 `id` 的图表，返回需要后台加载的新地址。
    ///
    /// 适用场景：app 处理 `MarkdownChartCommand::LoadImages`。示例：同一地址第二次 -> 空。
    pub(crate) fn request_images(&mut self, id: u64, srcs: Vec<String>) -> Vec<String> {
        let chart = self
            .blocks
            .entries
            .get_mut(&id)
            .and_then(|entry| match &mut entry.body {
                ChartBody::Ready(chart) => Some(&mut chart.chart),
                ChartBody::Pending | ChartBody::Failed(_) => None,
            });
        self.images.request(srcs, chart)
    }

    /// 合并后台图片结果并交给缺它的图表。返回是否有图表拿到了图片。
    pub(crate) fn finish_image(
        &mut self,
        src: &str,
        result: Result<termchart::image::LoadedImage, String>,
    ) -> bool {
        let Some(image) = self.images.finish(src, result) else {
            return false;
        };
        let mut provided = false;
        for entry in self.blocks.entries.values_mut() {
            if let ChartBody::Ready(chart) = &mut entry.body {
                let before = chart.chart.image_sources().len();
                chart_image::provide_if_missing(&mut chart.chart, src, &image);
                provided |= chart.chart.image_sources().len() != before;
            }
        }
        provided
    }
}

/// 绘制 chart 块时的上下文：块状态 + 本 pass 收集的命令。
pub(crate) struct ChartRenderContext<'a> {
    charts: &'a mut MarkdownCharts,
    /// 当前主题背景（`#rrggbb`），注入 spec。
    background: Arc<str>,
    commands: Vec<(u64, MarkdownChartCommand)>,
    next_frame: Option<Instant>,
    /// 图表 GPU 后端（`None` = CPU 路径）。
    gpu: Option<eguichart::gpu::ChartGpu>,
    /// 本 pass 的 `cumulative_pass_nr`（画过图表块时才有）。
    pass: Option<u64>,
    /// 块所在表面的底色（Live Panel 的面板底色）；`None` = 预览底色。mermaid 浏览视口按它铺底。
    surface: Option<Color32>,
    /// 图（chart / mermaid / g6 块）的键盘焦点跟踪：`None` = 不跟踪（文档预览）；`Some(f)` = 跟踪，`f` 是这组块里
    /// 当前持有焦点的块（Live Panel：焦点持有期间 Agent 终端让出键盘）。
    diagram_focus: Option<Option<u64>>,
    /// The room figures are drawn in: a text, where a click opens one over the screen, or that view.
    space: FigureSpace,
    /// 画板的纹理（[`Self::with_rasters`]）；没有时画板不画。
    rasters: Option<BoardRasters<'a>>,
}

impl<'a> ChartRenderContext<'a> {
    /// 画板从 app 的纹理缓存取像素；缺的由 [`Self::take_raster_requests`] 交出。
    pub(crate) fn with_rasters(mut self, cache: &'a MathRasters, ctx: &egui::Context) -> Self {
        self.rasters = Some(BoardRasters::new(cache, ctx));
        self
    }

    /// 画画板时用纹理；没有纹理缓存的宿主 -> `None`（什么都不画）。
    pub(crate) fn with_board_rasters<T>(
        &mut self,
        draw: impl FnOnce(&mut BoardRasters<'a>) -> T,
    ) -> Option<T> {
        self.rasters.as_mut().map(draw)
    }

    /// 本 pass 画板缺的纹理（调用方投递成 `AppEvent::MathRaster`）；取一次。
    pub(crate) fn take_raster_requests(&mut self) -> Vec<RasterRequest> {
        self.rasters
            .take()
            .map(BoardRasters::into_requests)
            .unwrap_or_default()
    }

    /// 画板的状态（浏览、过渡）。
    pub(crate) fn boards_mut(&mut self) -> &mut crate::workspace::board_view::BoardViews {
        &mut self.charts.boards
    }

    /// The room figures are drawn in, e.g. Page(800.0).
    pub(crate) fn space(&self) -> FigureSpace {
        self.space
    }

    /// The size of the full-screen view; None in a text.
    pub(crate) fn full(&self) -> Option<Vec2> {
        self.space.full()
    }

    /// 为一次预览绘制创建上下文；测量与绘制用同一个 `space`。示例：看得见 800pt 的预览 ->
    /// `new(charts, mode, FigureSpace::Page(800.0))`。
    pub(crate) fn new(
        charts: &'a mut MarkdownCharts,
        mode: theme::ThemeMode,
        space: FigureSpace,
    ) -> Self {
        Self {
            charts,
            background: Arc::from(background_hex(theme::bg_for(mode))),
            commands: Vec::new(),
            next_frame: None,
            gpu: None,
            pass: None,
            surface: None,
            diagram_focus: None,
            space,
            rasters: None,
        }
    }

    /// 跟踪图（chart / mermaid / g6 块）的键盘焦点：`focused` 是这组块里当前（app 状态中）持有焦点的块。块的焦点与它
    /// 不一致时发 [`MarkdownChartCommand::DiagramFocus`]（[`Self::track_focus`]）。
    ///
    /// 示例：`.with_diagram_focus(None)` + 点块 7 的 `keys` 徽标 -> 命令 `(7, DiagramFocus(true))`。
    pub(crate) fn with_diagram_focus(mut self, focused: Option<u64>) -> Self {
        self.diagram_focus = Some(focused);
        self
    }

    /// 上报块 `id` 这一帧画完后的 egui 焦点（图表、图块共用）：跟踪焦点的宿主（Live Panel）里与 app 记下的不一致时
    /// 发 [`MarkdownChartCommand::DiagramFocus`]（点 `keys` 徽标取得、再点徽标 / Esc / 点别处让出）；文档预览不跟踪。
    ///
    /// 为什么：Agent 终端每帧保持焦点，只有 app 状态知道"图拿着键盘"时它才让出；终端先于面板绘制，下一帧（事件
    /// 合并后）就不再抢回。图不可见时不调用，egui 自己丢掉焦点，终端发现后清掉状态。
    ///
    /// 示例：`.with_diagram_focus(None)` + `track_focus(7, true)` -> 命令 `(7, DiagramFocus(true))`；文档预览 -> 无命令。
    pub(crate) fn track_focus(&mut self, id: u64, has: bool) {
        if let Some(owner) = self.diagram_focus
            && has != (owner == Some(id))
        {
            self.push(id, MarkdownChartCommand::DiagramFocus(has));
        }
    }

    /// 块画在另一种表面上（Live Panel）：mermaid 视口用这个底色，与周围一致。
    ///
    /// 示例：`.with_surface(ant_theme.surface)`。
    pub(crate) fn with_surface(mut self, surface: Color32) -> Self {
        self.surface = Some(surface);
        self
    }

    /// 图块外观的键（主题、底色）：变了就作废 GPU 场景。示例：切到深色 -> `(true, 深色底)`。
    pub(crate) fn diagram_style_key(
        &self,
        mode: theme::ThemeMode,
    ) -> crate::workspace::diagram_view::StyleKey {
        let bg = self.surface.unwrap_or_else(|| theme::bg_for(mode));
        (mode == theme::ThemeMode::Dark, bg.to_array())
    }

    /// 图块的 GPU 设备（与图表共用同一个 `VizGpu`；`None` = CPU 路径）。
    pub(crate) fn diagram_gpu(&self) -> Option<eguidiagram::gpu::VizGpu> {
        self.gpu.as_ref().map(|gpu| gpu.core().clone())
    }

    /// 图块的状态（绘制缓存、重排结果）。
    pub(crate) fn diagrams_mut(&mut self) -> &mut crate::workspace::diagram_view::DiagramViews {
        &mut self.charts.diagrams
    }

    /// mermaid 块的外观：主题配色，底色取表面色（有的话）。
    pub(crate) fn diagram_style(&self, mode: theme::ThemeMode) -> eguidiagram::Style {
        match self.surface {
            Some(bg) => crate::workspace::diagram::style_on(mode, bg),
            None => crate::workspace::diagram::style(mode),
        }
    }

    /// 图表用 GPU 后端画（`None` = CPU 路径）。
    pub(crate) fn with_gpu(mut self, gpu: Option<eguichart::gpu::ChartGpu>) -> Self {
        self.gpu = gpu;
        self
    }

    /// 取出本 pass 收集的命令（调用方在 pass 不会被丢弃时投递成 AppEvent）与最早动画帧。
    pub(crate) fn finish(mut self) -> (Vec<(u64, MarkdownChartCommand)>, Option<Instant>) {
        self.trim_gpu();
        (self.commands, self.next_frame)
    }

    /// 文档的图表 GPU buffer 超出 [`PREVIEW_GPU_BUDGET`] 时，释放这个 pass 不在视口附近、最久没看的图。
    fn trim_gpu(&mut self) {
        let Some(pass) = self.pass else {
            return;
        };
        let mut charts: Vec<(u64, u64, u64)> = self
            .charts
            .blocks
            .entries
            .iter()
            .filter_map(|(id, e)| match &e.body {
                ChartBody::Ready(c) => Some((e.seen, *id, c.chart.gpu_bytes())),
                _ => None,
            })
            .filter(|c| c.2 > 0)
            .collect();
        charts.sort_unstable();
        for id in release_order(&charts, pass, PREVIEW_GPU_BUDGET) {
            self.push(id, MarkdownChartCommand::ReleaseGpu);
        }
    }

    /// 图块当前的状态副本（绘制只读）。
    ///
    /// 示例：没显示过的块 -> 初始状态（第一帧适应宽度）。
    pub(crate) fn diagram_view(&self, id: u64) -> crate::workspace::diagram_view::DiagramView {
        self.charts.diagrams.get(id)
    }

    /// 图块的动画唤醒时间（只作为重绘唤醒，与 chart 块的取最早）。示例：流动的边 -> 约 33 ms 后；`None` 不变。
    pub(crate) fn wake_at(&mut self, at: Option<Instant>) {
        if let Some(at) = at {
            self.next_frame = Some(self.next_frame.map_or(at, |current| current.min(at)));
        }
    }

    /// mermaid 块绘制产生的命令（与 chart 命令一起投递成 AppEvent）。
    pub(crate) fn push_command(&mut self, id: u64, command: MarkdownChartCommand) {
        self.push(id, command);
    }

    fn push(&mut self, id: u64, command: MarkdownChartCommand) {
        if !self
            .commands
            .iter()
            .any(|(queued, existing)| *queued == id && *existing == command)
        {
            self.commands.push((id, command));
        }
    }
}

/// 颜色转 `#rrggbb`。
pub(crate) fn background_hex(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

/// 绘制一个 chart 块：正文里的一幅图（没有标题栏、按钮与边框）；spec 出错时是内联错误框。
///
/// 适用场景：`markdown_preview` 遇到 [`MarkdownBlock::Chart`]。高度只由块状态与宽度决定，
/// 测量（metrics）与虚拟化绘制得到相同结果。
pub(crate) fn render_chart_block(
    ui: &mut Ui,
    block: &ChartBlock,
    width: f32,
    mode: theme::ThemeMode,
    ctx: &mut ChartRenderContext<'_>,
) {
    let background = ctx.background.clone();
    if let Some(entry) = ctx.charts.blocks.entries.get(&block.id)
        && !entry.prepared_for(&background)
    {
        ctx.push(block.id, MarkdownChartCommand::Prepare { background });
    }
    ui.push_id(("markdown-chart", block.id), |ui| {
        render_body(ui, block, width.max(80.0), mode, ctx);
    });
}

/// 内容：错误框或图表（等待构建时为同尺寸的空白占位）。
fn render_body(
    ui: &mut Ui,
    block: &ChartBlock,
    width: f32,
    mode: theme::ThemeMode,
    ctx: &mut ChartRenderContext<'_>,
) {
    let Some(entry) = ctx.charts.blocks.entries.get_mut(&block.id) else {
        // 块还没同步（解析结果刚到）：按图表尺寸占位，避免高度跳动。
        let size = chart_body_size(block.size, width);
        ui.allocate_exact_size(size, Sense::hover());
        return;
    };
    let block_size = entry.size.unwrap_or(block.size);
    let state = &entry.ui;
    let mut seen = false;
    let output = match &mut entry.body {
        ChartBody::Failed(message) => {
            render_error(ui, block.file.as_deref(), message, width, mode);
            None
        }
        ChartBody::Pending => {
            let size = ctx
                .space
                .full()
                .unwrap_or_else(|| chart_body_size(block_size, width));
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            if ui.is_rect_visible(rect) {
                ui.painter().rect_filled(
                    rect,
                    egui::CornerRadius::same(theme::RADIUS_SM),
                    theme::muted_for(mode).gamma_multiply(0.05),
                );
            }
            None
        }
        ChartBody::Ready(chart) => {
            let size = ctx
                .space
                .full()
                .unwrap_or_else(|| chart_body_size(block_size, width));
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            // 只画可见的图表：测量整篇文档时不做图表布局与绘制。视口附近的图在后台预建场景
            // （被 GPU 预算释放过的图滚回来时不闪）。
            if ui.is_rect_visible(rect) {
                seen = true;
                Some(paint_chart(ui, rect, chart, state, mode, ctx.gpu.as_ref()))
            } else if near_viewport(ui, rect) {
                seen = true;
                prefetch_chart(ui, rect, chart, state, ctx.gpu.as_ref())
            } else {
                None
            }
        }
    };
    if seen {
        let pass = ui.ctx().cumulative_pass_nr();
        entry.seen = pass;
        ctx.pass = Some(pass);
    }
    let Some(output) = output else {
        return;
    };
    if output.clicked && ctx.space.full().is_none() {
        crate::workspace::figure_click::note_fence(ui.ctx(), &block.info, &block.source);
    } else if !output.actions.is_empty() {
        ctx.push(block.id, MarkdownChartCommand::Apply(output.actions));
    }
    let images = ctx.charts.images.wanted(output.images);
    if !images.is_empty() {
        ctx.push(block.id, MarkdownChartCommand::LoadImages(images));
    }
    if let Some(job) = output.build {
        ctx.push(block.id, MarkdownChartCommand::BuildScene(Box::new(job)));
    }
    if let Some(has) = output.focused {
        ctx.track_focus(block.id, has);
    }
    ctx.wake_at(output.next_frame);
}

/// 错误框标题：写明是哪个块（`file=` 的文件名或内联 spec）。
///
/// 示例：`Some("charts/a.json")` -> `chart error · charts/a.json`；`None` -> `chart spec error`。
pub(crate) fn error_title(file: Option<&str>) -> String {
    match file {
        Some(file) => format!("chart error · {file}"),
        None => "chart spec error".to_string(),
    }
}

/// 内联错误框：标题写明文件 / spec，下面是折行的错误原因。
fn render_error(
    ui: &mut Ui,
    file: Option<&str>,
    message: &str,
    width: f32,
    mode: theme::ThemeMode,
) {
    render_error_box(ui, &error_title(file), message, width, mode);
}

/// 内联错误框（chart 与 mermaid 块共用）：`title` 写明是哪个块，下面是折行的原因。
pub(crate) fn render_error_box(
    ui: &mut Ui,
    title: &str,
    message: &str,
    width: f32,
    mode: theme::ThemeMode,
) {
    Frame::new()
        .fill(theme::danger_for(mode).gamma_multiply(0.08))
        .stroke(Stroke::new(
            1.0,
            theme::danger_for(mode).gamma_multiply(0.45),
        ))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width((width - 22.0).max(60.0));
            ui.add(
                Label::new(
                    RichText::new(title)
                        .font(FontId::new(11.0, theme::markdown_monospace_font_family()))
                        .color(theme::danger_for(mode).gamma_multiply(0.8)),
                )
                .truncate(),
            );
            ui.add_space(4.0);
            ui.add(
                Label::new(
                    RichText::new(format!("✗ {message}"))
                        .font(FontId::new(13.0, theme::markdown_monospace_font_family()))
                        .color(theme::danger_for(mode)),
                )
                .wrap(),
            );
        });
}

#[cfg(test)]
#[path = "markdown_chart_test.rs"]
mod tests;
