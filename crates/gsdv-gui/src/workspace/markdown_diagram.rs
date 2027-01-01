//! egui Markdown 预览里的 ```` ```mermaid ```` 与 ```` ```g6 ```` 块。
//!
//! - 解析（后台）：`markdown_preview::parse` 把围栏块变成 [`MarkdownBlock::Diagram`]；随后同一个后台
//!   任务调用 [`layout_blocks`]，先按 chart 的引用规则读 `file=`（`termchart::source::resolve_file_block`），
//!   再用 egui 字形测量把每个块解析 + 布局好（`diagram::layout_lang`，按源码缓存），结果随 blocks 经
//!   `MarkdownParsed` / `DocumentLoaded` / Live Panel 的 `MarkdownParsed` 事件回到 UI 线程。所以 UI
//!   线程从不解析、布局图或读文件，编辑后随重新解析刷新；`file=` 读过的文件交给 `chart_deps`，
//!   改动后重新解析文档。
//! - 绘制：正文里的一幅图，没有标题栏、按钮与边框。mermaid 用 `eguidiagram::gpu::show_response` 浏览（GPU 场景，
//!   没有设备或场景还没编译好时 CPU）：默认适应宽度（正文不小于 10pt），放不下时按可读尺寸平移浏览；点右上角
//!   `keys` 徽标才取得焦点（点 / 拖图本身不改焦点），有焦点时滚轮 / 方向键平移，Ctrl/Cmd + 滚轮缩放，双击切换适应宽度 / 原尺寸，小地图；时序图的参与者只在全屏时钉在顶部。
//!   g6 用 `eguidiagram::graph_view::show_graph`：同样的浏览，加上 G6 `behaviors`（没写时：拖画布、缩放、
//!   单击选中、悬停高亮邻居、双击折叠 / 展开）与 `plugins`（minimap、tooltip、grid-line、watermark；
//!   title / legend / hull 已画进几何）。状态归 `MarkdownCharts`
//!   （[`DiagramViews`](crate::workspace::diagram_view::DiagramViews)），绘制只读副本，变化经
//!   `MarkdownChartCommand::DiagramView` 投递；拖动结束、折叠 / 展开经 `DiagramRelayout` 在后台重排。
//!   解析错误画内联错误框；警告不显示（chart-check 报告）。
//! - 动画（`docs/vizgpu-design.md` 第三轮）：画家缓存（`GpuDiagram` / `GraphView`）跨源码变化保留（块身份见
//!   `diagram_view::inherit`），块的几何换了（编辑、Live Panel 更新、`file=` 改动、重排）就从旧几何过渡；
//!   g6 首次显示播 enter。边流动与呼吸 / 涟漪只在画出来且窗口有焦点时推进（[`AnimVisibility`]），画家给的
//!   下一帧时间经 `ChartRenderContext::wake_at` 汇总，宿主只拿它约重绘；没有动画时没有额外重绘。
//! - 没有经过 [`layout_blocks`] 的块（Workflow 片段预览）按普通代码块显示；没有块状态的宿主
//!   （没有 `ChartRenderContext`）画静态图（适应宽度，再窄就横向滚动）。

use crate::workspace::diagram::{
    self, DiagramError, DiagramLang, DiagramLayout, DiagramResult, RelayoutJob, RelayoutKind,
    Transform,
};
use crate::workspace::diagram_view::{DiagramCache, DiagramView};
use crate::workspace::markdown_chart::{ChartRenderContext, MarkdownChartCommand};
use crate::workspace::markdown_preview::{MarkdownBlock, for_each_block, for_each_block_mut};
use crate::workspace::{edge_fade, markdown_chart, theme};
use eframe::egui::{self, Sense, Ui, UiBuilder, vec2};
use eguidiagram::graph_view::{GraphView, Plugins};
use std::sync::Arc;
use termchart::source::{Dep, Origin};
use vizcomp::graph::{Action, Elem, Topology};

#[cfg(test)]
/// 判断围栏 info 是否为 mermaid 块：第一个词是 `mermaid`。
///
/// 示例：`mermaid` -> true；`mermaid title=x` -> true；`json` -> false。
pub(crate) fn is_mermaid_fence(info: &str) -> bool {
    DiagramLang::of_fence(info) == Some(DiagramLang::Mermaid)
}

/// 预览里的一个图块。
#[derive(Clone, Debug)]
pub(crate) struct DiagramBlock {
    /// 稳定标识（与 chart 块、TUI 相同的 `fenced_block_id`）：浏览状态与 egui id 都按它。
    pub id: u64,
    /// 语言。
    pub lang: DiagramLang,
    /// 块内源码。
    pub source: Arc<str>,
    /// 围栏 info（`mermaid file=diagrams/a.mmd`）。
    pub info: Arc<str>,
    /// `file=` 引用的文件（错误框标题里写明）。
    pub file: Option<Arc<str>>,
    /// 后台布局结果；`None` 表示没有经过 [`layout_blocks`]（按代码块显示）。
    pub layout: Option<DiagramResult>,
    /// `file=` 读过（或尝试读）的文件：宿主观察，改动后重新解析。
    pub deps: Vec<Dep>,
}

impl PartialEq for DiagramBlock {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.lang == other.lang
            && self.source == other.source
            && self.info == other.info
            && self.deps == other.deps
            && match (&self.layout, &other.layout) {
                (None, None) => true,
                (Some(Ok(a)), Some(Ok(b))) => Arc::ptr_eq(a, b),
                (Some(Err(a)), Some(Err(b))) => a == b,
                _ => false,
            }
    }
}

impl DiagramBlock {
    /// 解析到围栏块结束时创建（还没布局）。
    ///
    /// 示例：`new(id, "mermaid file=d/a.mmd", "")` -> `file = Some("d/a.mmd")`；`new(id, "g6", "{}")` -> `lang = G6`。
    pub(crate) fn new(id: u64, info: &str, source: String) -> Self {
        Self {
            id,
            lang: DiagramLang::of_fence(info).unwrap_or(DiagramLang::Mermaid),
            source: Arc::from(source),
            info: Arc::from(info.trim()),
            file: termchart::source::fence_attrs(info).file.map(Arc::from),
            layout: None,
            deps: Vec::new(),
        }
    }
}

/// 收集 blocks（含列表、引用、脚注、分栏里的）中的图块，文档顺序。
///
/// 示例：一个分栏里一个、正文一个 -> 两个。
pub(crate) fn collect_diagram_blocks<'a>(
    blocks: &'a [MarkdownBlock],
    out: &mut Vec<&'a DiagramBlock>,
) {
    for_each_block(blocks, &mut |block| {
        if let MarkdownBlock::Diagram(diagram) = block {
            out.push(diagram);
        }
    });
}

#[cfg(test)]
/// 给 blocks（含列表、引用、脚注、分栏里的）中的每个图块做布局。只在后台线程调用。
///
/// `ctx` 用于 egui 字形测量；没有时按估算字宽排。`origin` 是解析 `file=` 的起点（文档路径与
/// workspace 根）；`None`（Live Panel）时 `file=` 报与 chart 相同的错误。
///
/// 示例：```` ```mermaid file=d/a.mmd ```` + `origin` -> 读 `d/a.mmd` 布局，`deps` 记下这个文件。
pub(crate) fn layout_blocks(
    blocks: &mut [MarkdownBlock],
    ctx: Option<&egui::Context>,
    origin: Option<&Origin>,
) {
    let place = gsdv_core::board::Place {
        document: origin.cloned(),
        workspace: None,
    };
    layout_blocks_themed(blocks, ctx, &place, false);
}

/// 同 [`layout_blocks`]，并读好画板（```` ```svg ````，[`crate::workspace::markdown_board::read_boards`]）；`dark`：
/// 界面是深色（没写 `theme` 的 g6 图按 G6 暗色主题解析）。
///
/// 示例：深色模式下一个 ```` ```g6 ```` 块 -> 黑底、浅色标签的几何。
pub(crate) fn layout_blocks_themed(
    blocks: &mut [MarkdownBlock],
    ctx: Option<&egui::Context>,
    place: &gsdv_core::board::Place,
    dark: bool,
) {
    crate::workspace::markdown_board::read_boards(blocks, place, dark);
    let origin = place.document.as_ref();
    for_each_block_mut(blocks, &mut |block| {
        if let MarkdownBlock::Diagram(diagram) = block {
            let (layout, deps) = layout_one(diagram, ctx, origin, dark);
            diagram.layout = Some(layout);
            diagram.deps = deps;
        }
    });
}

/// 一个块：先解析 `file=`（同步 IO），再布局。返回布局结果与读过的文件。
///
/// 示例：没有 `file=` -> 布局块内源码、没有依赖；文件不存在 -> `Err("d/a.mmd: file not found")` + 该文件的依赖。
fn layout_one(
    block: &DiagramBlock,
    ctx: Option<&egui::Context>,
    origin: Option<&Origin>,
    dark: bool,
) -> (DiagramResult, Vec<Dep>) {
    match termchart::source::resolve_file_block(&block.source, &block.info, origin) {
        None => (
            diagram::layout_lang(block.lang, &block.source, ctx, dark),
            Vec::new(),
        ),
        Some(resolution) => {
            let layout = match resolution.result {
                Ok(text) => diagram::layout_lang(block.lang, &text, ctx, dark),
                Err(message) => Err(DiagramError {
                    line: 0,
                    col: 0,
                    message,
                    hint: None,
                }),
            };
            (layout, resolution.deps)
        }
    }
}

/// 图的显示尺寸：自然尺寸按可用宽度缩小（不放大），最小缩放 [`diagram::MIN_SCALE`]。
///
/// 返回（缩放，显示尺寸）。示例：自然宽 800、可用 400 -> 缩放 0.71（下限）、宽 571（横向滚动）。
pub(crate) fn fit(natural: egui::Vec2, available: f32) -> (f32, egui::Vec2) {
    let available = available.max(1.0);
    let scale = if natural.x > available {
        (available / natural.x).max(diagram::MIN_SCALE)
    } else {
        1.0
    };
    (scale, natural * scale)
}

/// The room figures are drawn in, the one place their window's height comes from (as `FigureWindow`
/// in the terminal).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum FigureSpace {
    /// A text or panel of which this height (pt) is on the screen at a time, e.g. Page(1000.0).
    Page(f32),
    /// The one figure of the full-screen view, which fills this size, e.g. Full(1500×900).
    Full(egui::Vec2),
}

impl FigureSpace {
    /// The part of the visible height a figure takes at most: the rest shows that it stands in a page,
    /// which can still be scrolled beside it.
    const SHARE: f32 = 0.75;
    /// The least height (pt) of a window, however low the page is.
    const LEAST: f32 = 160.0;
    /// A figure this much (pt) higher than its window, about a line of text, is drawn whole.
    const SLACK: f32 = 24.0;

    /// The size of the full-screen view; None in a text. Example: Page(800.0) -> None.
    pub(crate) fn full(self) -> Option<egui::Vec2> {
        match self {
            Self::Page(_) => None,
            Self::Full(size) => Some(size),
        }
    }

    /// How high a figure may be, and how much more is still drawn whole. Example: Page(1000.0) ->
    /// (750.0, 24.0); Page(100.0) -> (160.0, 24.0); Full(1500×900) -> (900.0, 0.0).
    fn heights(self) -> (f32, f32) {
        match self {
            Self::Page(visible) => ((visible * Self::SHARE).max(Self::LEAST), Self::SLACK),
            Self::Full(size) => (size.y, 0.0),
        }
    }
}

/// 浏览选项：库默认值（10pt 可读下限、小地图），图四周不留额外边框，最高多少由 `space` 决定；`visible`
/// 决定循环动效推进与否。示例：`view_options(false, …).visible` -> `false`（流动停住、不约下一帧）。
/// Only over the full screen the participants of a sequence diagram stay at the top; in a text or panel
/// the figure moves as one picture.
pub(crate) fn view_options(visible: bool, space: FigureSpace) -> eguidiagram::view::Options {
    let full = space.full().is_some();
    let (max_height, slack) = space.heights();
    eguidiagram::view::Options {
        visible,
        whole: full,
        frozen_header: full,
        max_height,
        slack,
        ..Default::default()
    }
}

/// 图块画出来时，动画是否推进。只在块真的被画（在视口里、所在页面 / 面板 / workspace 是当前显示的）时才会问，
/// 没画的块不推进也不约重绘；画出来的块再看窗口：失焦时停住。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AnimVisibility {
    /// 窗口有焦点：循环动效推进、过渡照常播。
    Shown,
    /// 窗口失焦：循环停在当前相位、过渡不再约帧（再次可见时直接是结束后的样子）。
    Unfocused,
}

impl AnimVisibility {
    /// 从窗口状态得到可见性。示例：`of(true)` -> `Shown`；`of(false)` -> `Unfocused`。
    pub(crate) fn of(window_focused: bool) -> Self {
        if window_focused {
            Self::Shown
        } else {
            Self::Unfocused
        }
    }

    /// 交给画家的 `Options::visible`。示例：`Unfocused.visible()` -> `false`。
    pub(crate) fn visible(self) -> bool {
        self == Self::Shown
    }
}

/// 绘制一个图块。高度只由布局结果、浏览状态、宽度与看得见的高度（[`FigureSpace`]）决定（测量与虚拟化绘制一致）。
///
/// 有 `charts`（文档预览、Live Panel）时用浏览控件；状态变化收集成 `DiagramView` 命令，由宿主作为
/// `AppEvent` 应用（egui multipass 可能对同一帧调用多次，这里不改 app 状态）。
pub(crate) fn render_diagram_block(
    ui: &mut Ui,
    block: &DiagramBlock,
    width: f32,
    mode: theme::ThemeMode,
    charts: Option<&mut ChartRenderContext<'_>>,
) {
    match (&block.layout, charts) {
        (None, _) => {
            crate::workspace::markdown_preview::render_code_block(
                ui,
                Some(block.lang.name()),
                &block.source,
                width,
                mode,
            );
        }
        (Some(Err(error)), _) => {
            markdown_chart::render_error_box(
                ui,
                &error_title(block.lang, block.file.as_deref()),
                &error.text(),
                width,
                mode,
            );
        }
        (Some(Ok(layout)), Some(charts)) => {
            render_browse(ui, block, layout, width, mode, charts);
        }
        (Some(Ok(layout)), None) => render_static(ui, block.id, layout, width, mode),
    }
}

/// 浏览控件：先按状态算高度占位；只有可见时才处理输入与绘制（测量整篇文档时不画）。
fn render_browse(
    ui: &mut Ui,
    block: &DiagramBlock,
    base: &Arc<DiagramLayout>,
    width: f32,
    mode: theme::ThemeMode,
    charts: &mut ChartRenderContext<'_>,
) {
    let id = block.id;
    let style = charts.diagram_style(mode);
    let state = charts.diagram_view(id);
    // g6 图拖动 / 折叠后重排出的几何（基于这份解析结果时）优先。
    let layout = charts
        .diagrams_mut()
        .relaid(id, base)
        .unwrap_or_else(|| base.clone());
    // 占位高度与 `show_graph` 同一份选项：G6 minimap 插件代替浏览小地图（没有贴边滚动条的边槽）。
    let opts = eguidiagram::view::Options {
        g6_minimap: layout
            .graph
            .as_ref()
            .and_then(|m| m.interaction.plugins.minimap),
        ..view_options(true, charts.space())
    };
    let height = eguidiagram::view::height(&layout.geom, &style, &state.browse, &opts, width);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let mut next = state.clone();
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(("diagram-view", id))
            .max_rect(rect),
    );
    let key = charts.diagram_style_key(mode);
    let gpu = charts.diagram_gpu();
    // 走到这里的块已经画在当前显示的页面 / 面板里，再看窗口焦点。
    let shown = AnimVisibility::of(ui.ctx().input(|i| i.focused));
    let paint = Paint {
        style: &style,
        gpu,
        key,
        shown,
        space: charts.space(),
    };
    let focus = markdown_chart::response_focus(ui);
    let (response, wake) = match &layout.graph {
        None => show_mermaid(&mut child, id, &layout, &paint, &mut next, charts),
        Some(model) => {
            let (response, actions, wake) =
                show_g6(&mut child, id, &layout, model, &paint, &mut next, charts);
            let from = Arc::as_ptr(base) as usize;
            // In a text a click opens the figure; selecting and folding are for the full view.
            let opens = opens_full(&response, focus, &state, &next, charts);
            let actions = if opens { Vec::new() } else { actions };
            for job in relayout_jobs(model, &layout, &actions, charts, id, from) {
                charts.push_command(id, MarkdownChartCommand::DiagramRelayout(Box::new(job)));
            }
            (response, wake)
        }
    };
    if charts.full().is_none() {
        fade_cut_sides(ui, rect, &next.browse, style.palette.bg);
    }
    // 动画的下一帧：只是重绘唤醒，由宿主交给 `request_repaint_after`。
    charts.wake_at(wake);
    if opens_full(&response, focus, &state, &next, charts) {
        crate::workspace::figure_click::note_fence(ui.ctx(), &block.info, &block.source);
    } else if next != state {
        charts.push_command(id, MarkdownChartCommand::DiagramView(Box::new(next)));
    }
    // 跟踪焦点的宿主（Live Panel）：egui 焦点与 app 记下的不一致时上报（与 chart 块同一处）。
    charts.track_focus(id, response.has_focus());
}

/// Fade the sides at which the figure goes on beyond its window. Example: a sequence diagram of 900
/// points in a window of 480 -> its bottom; dragged to the end -> its top.
pub(crate) fn fade_cut_sides(
    ui: &Ui,
    rect: egui::Rect,
    browse: &eguidiagram::view::Browse,
    surface: egui::Color32,
) {
    let painter = ui.painter_at(rect);
    for side in browse.cut_sides() {
        edge_fade::paint(&painter, rect, side, surface);
    }
}

/// Whether this pass has a click that opens the figure over the screen: one in a text, not on the
/// `keys` badge (it changes the focus) or the minimap (it moves the view).
fn opens_full(
    response: &egui::Response,
    focus: Option<egui::Id>,
    before: &DiagramView,
    after: &DiagramView,
    charts: &ChartRenderContext<'_>,
) -> bool {
    charts.full().is_none()
        && response.clicked()
        && response.has_focus() == (focus == Some(response.id))
        && before.browse.view == after.browse.view
}

/// 一帧里画图块的公共输入。
struct Paint<'a> {
    /// 外观（主题配色、表面底色）。
    style: &'a eguidiagram::Style,
    /// GPU 设备（`None` = CPU 路径）。
    gpu: Option<eguidiagram::gpu::VizGpu>,
    /// 外观键（变了就作废 GPU 场景）。
    key: crate::workspace::diagram_view::StyleKey,
    /// 动画是否推进。
    shown: AnimVisibility,
    /// The room the figure is drawn in.
    space: FigureSpace,
}

/// mermaid：GPU 浏览（有设备时，场景在后台编译，好之前这一帧 CPU），否则 CPU 浏览。两条路径都从块的绘制缓存
/// 取动画时间线，几何换了就过渡。返回 egui 响应与下一帧的唤醒时间（过渡中、或有流动且可见时才有）。
fn show_mermaid(
    ui: &mut Ui,
    id: u64,
    layout: &DiagramLayout,
    paint: &Paint<'_>,
    next: &mut DiagramView,
    charts: &mut ChartRenderContext<'_>,
) -> (egui::Response, Option<std::time::Instant>) {
    let visible = paint.shown.visible();
    let opts = view_options(visible, paint.space);
    let views = charts.diagrams_mut();
    let Some(gpu) = paint.gpu.clone() else {
        if !matches!(views.cache_mut(id), Some(DiagramCache::Cpu(..))) {
            views.put_cache(id, DiagramCache::Cpu(Box::default()));
        }
        let Some(DiagramCache::Cpu(anim)) = views.cache_mut(id) else {
            unreachable!("刚放入 CPU 时间线");
        };
        let response =
            eguidiagram::view::show(ui, &layout.geom, paint.style, &mut next.browse, anim, &opts);
        return (response, anim.next_wake());
    };
    if !matches!(views.cache_mut(id), Some(DiagramCache::Gpu(..))) {
        views.put_cache(
            id,
            DiagramCache::Gpu(Box::new(eguidiagram::gpu::GpuDiagram::new(gpu)), paint.key),
        );
    }
    let Some(DiagramCache::Gpu(cache, cached_key)) = views.cache_mut(id) else {
        unreachable!("刚放入 GPU 缓存");
    };
    if *cached_key != paint.key {
        // 换了主题 / 底色：场景按新配色重编译。
        cache.invalidate();
        *cached_key = paint.key;
    }
    // 几何的 `Arc` 换了（块被改写、`file=` 改动）时画家自己从旧几何过渡（原因默认 `Data`）。
    let shown = eguidiagram::gpu::show_response(
        ui,
        &layout.geom,
        paint.style,
        &mut next.browse,
        cache,
        &opts,
    );
    (shown.response, shown.next_frame)
}

/// g6：图控件（浏览 + G6 behaviors / plugins），内容走 GPU（有设备时）或 CPU。返回 egui 响应、宿主要处理的动作与
/// 下一帧的唤醒时间。
fn show_g6(
    ui: &mut Ui,
    id: u64,
    layout: &DiagramLayout,
    model: &Arc<diagram::G6Model>,
    paint: &Paint<'_>,
    next: &mut DiagramView,
    charts: &mut ChartRenderContext<'_>,
) -> (egui::Response, Vec<Action>, Option<std::time::Instant>) {
    let views = charts.diagrams_mut();
    if !matches!(views.cache_mut(id), Some(DiagramCache::Graph { .. })) {
        views.put_cache(
            id,
            DiagramCache::Graph {
                view: Box::default(),
                key: paint.key,
                model: 0,
            },
        );
    }
    let Some(DiagramCache::Graph {
        view: gv,
        key: cached_key,
        model: configured,
    }) = views.cache_mut(id)
    else {
        unreachable!("刚放入 g6 控件");
    };
    // 控件跨源码变化保留（动画时间线在里面）：模型换了就按新模型重配交互（options 里的 behaviors / plugins 可能改了）。
    let model_key = Arc::as_ptr(model) as usize;
    if *configured != model_key {
        configure(gv, model);
        *configured = model_key;
    }
    match (&paint.gpu, &mut gv.gpu) {
        (Some(device), None) => gv.gpu = Some(eguidiagram::gpu::GpuDiagram::new(device.clone())),
        (None, Some(_)) => gv.gpu = None,
        _ => {}
    }
    if *cached_key != paint.key {
        if let Some(cache) = gv.gpu.as_mut() {
            cache.invalidate();
        }
        *cached_key = paint.key;
    }
    // 交互配置跟着模型（重排后模型换了，配置不变；折叠集合按新模型）。
    gv.folded = model.net.folded.clone();
    gv.browse = next.browse;
    gv.set_state(next.graph.clone());
    // 拖动松开 / 折叠展开时控件自己设了原因（Layout / Collapse / Expand），重排的几何到达时按它过渡；
    // 其余换几何（改写、`file=`）按默认 `Data`。
    let response = eguidiagram::graph_view::show_graph(
        ui,
        &layout.geom,
        paint.style,
        gv,
        &view_options(paint.shown.visible(), paint.space),
    );
    next.browse = gv.browse;
    next.graph = gv.state.clone();
    (response.response, response.actions, response.next_frame)
}

/// 按 G6 `behaviors` / `plugins` 配置控件（没写 `behaviors` 时用浏览默认：拖画布、缩放、单击选中、悬停高亮邻居、
/// 双击折叠 / 展开；图例的 `trigger` 总是跟着 legend 插件）。只改配置，不动交互状态与动画时间线。
/// 示例：`behaviors: ["drag-element"]` -> 只开拖元素。
fn configure(gv: &mut GraphView, model: &diagram::G6Model) {
    let ix = &model.interaction;
    gv.behaviors = ix.effective();
    gv.trees = g6::collapsible_trees(&model.net);
    gv.plugins = Plugins {
        tooltip: ix.plugins.tooltip,
        grid_line: ix.plugins.grid_line.map(|g| {
            (
                g.size as f32,
                egui::Color32::from_rgb(g.stroke.0, g.stroke.1, g.stroke.2),
                g.follow,
            )
        }),
        watermark: ix.plugins.watermark.clone(),
        minimap: ix.plugins.minimap,
    };
}

/// 控件交上来的动作 -> 后台重排：拖动结束按新中心重建（`drag-element-force` 时重跑布局），折叠 / 展开带新的
/// 覆盖重新解析。其余（选中）控件自己处理。
///
/// 示例：`DragEnd { elems: [Node(2)], offset: (40, 0) }` -> `Moved`，节点 2 的中心右移 40。
fn relayout_jobs(
    model: &Arc<diagram::G6Model>,
    layout: &DiagramLayout,
    actions: &[Action],
    charts: &mut ChartRenderContext<'_>,
    id: u64,
    base: usize,
) -> Vec<RelayoutJob> {
    let mut out = Vec::new();
    for action in actions {
        let kind = match action {
            Action::DragEnd {
                elems,
                offset,
                relayout,
            } => {
                let Some(DiagramCache::Graph { view: gv, .. }) =
                    charts.diagrams_mut().cache_mut(id)
                else {
                    continue;
                };
                let index = gv.index(&layout.geom);
                let centers = (0..model.net.nodes.len())
                    .map(|i| {
                        let c = index.center(Elem::Node(i))?;
                        Some(if elems.contains(&Elem::Node(i)) {
                            (c.0 + offset.0, c.1 + offset.1)
                        } else {
                            c
                        })
                    })
                    .collect();
                RelayoutKind::Moved {
                    centers,
                    relayout: *relayout,
                }
            }
            Action::ToggleCollapse(e) => {
                let mut overrides = model.overrides.clone();
                if !g6::toggle_collapse(&model.net, *e, &mut overrides) {
                    continue;
                }
                RelayoutKind::Collapse(overrides)
            }
            _ => continue,
        };
        out.push(RelayoutJob {
            base,
            model: model.clone(),
            kind,
            generation: 0,
        });
    }
    out
}

/// 静态图（没有块状态的宿主）：放得下时居中；放不下时缩小（字号不小于 10pt），再窄就横向滚动。
fn render_static(
    ui: &mut Ui,
    id: u64,
    layout: &diagram::DiagramLayout,
    width: f32,
    mode: theme::ThemeMode,
) {
    let (scale, size) = fit(layout.size(), width);
    if size.x <= width + 0.5 {
        let (rect, _) = ui.allocate_exact_size(vec2(width, size.y), Sense::hover());
        if ui.is_rect_visible(rect) {
            let origin = rect.left_top() + vec2(((width - size.x) / 2.0).floor(), 0.0);
            diagram::paint(ui.painter(), layout, Transform { origin, scale }, mode);
        }
    } else {
        egui_antd::AntScrollArea::horizontal()
            .id_salt(("diagram-scroll", id))
            .max_width(width)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                if ui.is_rect_visible(rect) {
                    diagram::paint(
                        &ui.painter_at(rect.intersect(ui.clip_rect())),
                        layout,
                        Transform {
                            origin: rect.left_top(),
                            scale,
                        },
                        mode,
                    );
                }
            });
    }
}

#[cfg(test)]
#[path = "markdown_diagram_test.rs"]
mod tests;

pub(crate) use gsdv_core::diagram_block::{error_title, is_diagram_fence};

impl Eq for DiagramBlock {}
