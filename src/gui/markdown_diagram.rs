//! egui Markdown 预览里的 ```` ```mermaid ```` 块。
//!
//! - 解析（后台）：`markdown_preview::parse` 把围栏块变成 [`MarkdownBlock::Diagram`]；随后同一个后台
//!   任务调用 [`layout_blocks`]，先按 chart 的引用规则读 `file=`（`termchart::source::resolve_file_block`），
//!   再用 egui 字形测量把每个块解析 + 布局好（`diagram::layout_source`，按源码缓存），结果随 blocks 经
//!   `MarkdownParsed` / `DocumentLoaded` / Live Panel 的 `MarkdownParsed` 事件回到 UI 线程。所以 UI
//!   线程从不解析、布局 mermaid 或读文件，编辑后随重新解析刷新；`file=` 读过的文件交给 `chart_watch`，
//!   改动后重新解析文档。
//! - 绘制：正文里的一幅图，没有标题栏、按钮与边框，用 `eguidiagram::view` 浏览：默认适应宽度（正文
//!   不小于 10pt），放不下时按可读尺寸平移浏览；单击取得焦点，有焦点时滚轮 / 方向键平移，Ctrl/Cmd +
//!   滚轮缩放，双击切换适应宽度 / 原尺寸，小地图与时序图冻结表头。浏览状态归 `MarkdownCharts`
//!   （[`DiagramViews`](crate::gui::diagram_view::DiagramViews)），绘制只读副本，变化经
//!   `MarkdownChartCommand::DiagramView` 投递。解析错误画内联错误框；警告不显示（chart-check 报告）。
//! - 没有经过 [`layout_blocks`] 的块（Workflow 片段预览）按普通代码块显示；没有块状态的宿主
//!   （没有 `ChartRenderContext`）画静态图（适应宽度，再窄就横向滚动）。

use crate::gui::diagram::{self, DiagramError, DiagramResult, Transform};
use crate::gui::markdown_chart::{ChartRenderContext, MarkdownChartCommand};
use crate::gui::markdown_preview::MarkdownBlock;
use crate::gui::{markdown_chart, theme};
use eframe::egui::{self, Sense, Ui, UiBuilder, vec2};
use std::sync::Arc;
use termchart::source::{Dep, Origin};

/// 判断围栏 info 是否为 mermaid 块：第一个词是 `mermaid`。
///
/// 示例：`mermaid` -> true；`mermaid title=x` -> true；`json` -> false。
pub(crate) fn is_mermaid_fence(info: &str) -> bool {
    info.split(|c: char| c.is_whitespace() || c == '{' || c == ',')
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("mermaid"))
}

/// 预览里的一个 mermaid 块。
#[derive(Clone, Debug)]
pub(crate) struct DiagramBlock {
    /// 稳定标识（与 chart 块、TUI 相同的 `fenced_block_id`）：浏览状态与 egui id 都按它。
    pub id: u64,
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

impl Eq for DiagramBlock {}

impl DiagramBlock {
    /// 解析到围栏块结束时创建（还没布局）。
    ///
    /// 示例：`new(id, "mermaid file=d/a.mmd", "")` -> `file = Some("d/a.mmd")`。
    pub(crate) fn new(id: u64, info: &str, source: String) -> Self {
        Self {
            id,
            source: Arc::from(source),
            info: Arc::from(info.trim()),
            file: termchart::source::fence_attrs(info).file.map(Arc::from),
            layout: None,
            deps: Vec::new(),
        }
    }
}

/// 收集 blocks（含列表、引用、脚注、分栏里的）中的 mermaid 块，文档顺序。
///
/// 示例：一个分栏里一个、正文一个 -> 两个。
pub(crate) fn collect_diagram_blocks<'a>(
    blocks: &'a [MarkdownBlock],
    out: &mut Vec<&'a DiagramBlock>,
) {
    for block in blocks {
        match block {
            MarkdownBlock::Diagram(diagram) => out.push(diagram),
            MarkdownBlock::List(list) => {
                for item in &list.items {
                    collect_diagram_blocks(&item.blocks, out);
                }
            }
            MarkdownBlock::Quote(children)
            | MarkdownBlock::FootnoteDefinition {
                blocks: children, ..
            } => collect_diagram_blocks(children, out),
            MarkdownBlock::Layout(layout) => {
                for children in layout.children() {
                    collect_diagram_blocks(children, out);
                }
            }
            MarkdownBlock::Paragraph(_)
            | MarkdownBlock::Heading { .. }
            | MarkdownBlock::CodeBlock { .. }
            | MarkdownBlock::Table(_)
            | MarkdownBlock::Image { .. }
            | MarkdownBlock::Chart(_)
            | MarkdownBlock::Rule => {}
        }
    }
}

/// 给 blocks（含列表、引用、脚注、分栏里的）中的每个 mermaid 块做布局。只在后台线程调用。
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
    for block in blocks {
        match block {
            MarkdownBlock::Diagram(diagram) => {
                let (layout, deps) = layout_one(diagram, ctx, origin);
                diagram.layout = Some(layout);
                diagram.deps = deps;
            }
            MarkdownBlock::List(list) => {
                for item in &mut list.items {
                    layout_blocks(&mut item.blocks, ctx, origin);
                }
            }
            MarkdownBlock::Quote(children)
            | MarkdownBlock::FootnoteDefinition {
                blocks: children, ..
            } => layout_blocks(children, ctx, origin),
            MarkdownBlock::Layout(layout) => {
                for children in layout.children_mut() {
                    layout_blocks(children, ctx, origin);
                }
            }
            MarkdownBlock::Paragraph(_)
            | MarkdownBlock::Heading { .. }
            | MarkdownBlock::CodeBlock { .. }
            | MarkdownBlock::Table(_)
            | MarkdownBlock::Image { .. }
            | MarkdownBlock::Chart(_)
            | MarkdownBlock::Rule => {}
        }
    }
}

/// 一个块：先解析 `file=`（同步 IO），再布局。返回布局结果与读过的文件。
///
/// 示例：没有 `file=` -> 布局块内源码、没有依赖；文件不存在 -> `Err("d/a.mmd: file not found")` + 该文件的依赖。
fn layout_one(
    block: &DiagramBlock,
    ctx: Option<&egui::Context>,
    origin: Option<&Origin>,
) -> (DiagramResult, Vec<Dep>) {
    match termchart::source::resolve_file_block(&block.source, &block.info, origin) {
        None => (diagram::layout_source(&block.source, ctx), Vec::new()),
        Some(resolution) => {
            let layout = match resolution.result {
                Ok(text) => diagram::layout_source(&text, ctx),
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

/// 错误框标题：写明是哪个块（`file=` 的文件名或内联源码）。
///
/// 示例：`Some("d/a.mmd")` -> `mermaid error · d/a.mmd`；`None` -> `mermaid error`。
pub(crate) fn error_title(file: Option<&str>) -> String {
    match file {
        Some(file) => format!("mermaid error · {file}"),
        None => "mermaid error".to_string(),
    }
}

/// 浏览选项：库默认值（10pt 可读下限、最高 480pt、小地图与冻结表头），图四周不留额外边框。
fn view_options() -> eguidiagram::view::Options {
    eguidiagram::view::Options::default()
}

/// 绘制一个 mermaid 块。高度只由布局结果、浏览状态与宽度决定（测量与虚拟化绘制一致）。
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
            crate::gui::markdown_preview::render_code_block(
                ui,
                Some("mermaid"),
                &block.source,
                width,
                mode,
            );
        }
        (Some(Err(error)), _) => {
            markdown_chart::render_error_box(
                ui,
                &error_title(block.file.as_deref()),
                &error.text(),
                width,
                mode,
            );
        }
        (Some(Ok(layout)), Some(charts)) => {
            render_browse(ui, block.id, layout, width, mode, charts);
        }
        (Some(Ok(layout)), None) => render_static(ui, block.id, layout, width, mode),
    }
}

/// 浏览控件：先按状态算高度占位；只有可见时才处理输入与绘制（测量整篇文档时不画）。
fn render_browse(
    ui: &mut Ui,
    id: u64,
    layout: &diagram::DiagramLayout,
    width: f32,
    mode: theme::ThemeMode,
    charts: &mut ChartRenderContext<'_>,
) {
    let style = charts.diagram_style(mode);
    let opts = view_options();
    let state = charts.diagram_view(id);
    let height = eguidiagram::view::height(&layout.geom, &style, &state, &opts, width);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let mut next = state;
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(("mermaid-view", id))
            .max_rect(rect),
    );
    let response = eguidiagram::view::show(&mut child, &layout.geom, &style, &mut next, &opts);
    if next != state {
        charts.push_command(id, MarkdownChartCommand::DiagramView(next));
    }
    // 跟踪焦点的宿主（Live Panel）：egui 焦点与 app 记下的不一致时上报（单击取得、Esc / 点别处让出）。
    // 为什么：Agent 终端每帧保持焦点，只有 app 状态知道"图拿着键盘"时它才让出；终端先于面板绘制，
    // 下一帧（事件合并后）就不再抢回。图不可见时没有这一步，egui 自己丢掉焦点，终端发现后清掉状态。
    if let Some(owner) = charts.diagram_focus() {
        let has = response.has_focus();
        if has != (owner == Some(id)) {
            charts.push_command(id, MarkdownChartCommand::DiagramFocus(has));
        }
    }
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
        egui::ScrollArea::horizontal()
            .id_salt(("mermaid-scroll", id))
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
