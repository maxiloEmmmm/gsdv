//! egui Markdown 预览里的 ```` ```mermaid ```` 块。
//!
//! - 解析（后台）：`markdown_preview::parse` 把围栏块变成 [`MarkdownBlock::Diagram`]；随后同一个后台
//!   任务调用 [`layout_blocks`]，用 egui 字形测量把每个块解析 + 布局好（`diagram::layout_source`，
//!   按源码缓存），结果随 blocks 经 `MarkdownParsed` / `DocumentLoaded` / Live Panel 的
//!   `MarkdownParsed` 事件回到 UI 线程。所以 UI 线程从不解析或布局 mermaid，编辑后随重新解析刷新。
//! - 绘制：正文里的一幅图，没有标题栏、按钮与边框；宽度不够时整体缩小（字号不小于 10pt），
//!   再窄就横向滚动。解析错误画内联错误框（块内行列与改法建议）；警告不显示（`validate` /
//!   chart-check 报告）。
//! - 没有经过 [`layout_blocks`] 的块（Workflow 片段预览）按普通代码块显示。

use crate::gui::diagram::{self, DiagramResult, Transform};
use crate::gui::markdown_preview::MarkdownBlock;
use crate::gui::{markdown_chart, theme};
use eframe::egui::{self, Sense, Ui, vec2};
use std::sync::Arc;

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
    /// 源码哈希（横向滚动状态的 egui id）。
    pub id: u64,
    /// 块内源码。
    pub source: Arc<str>,
    /// 后台布局结果；`None` 表示没有经过 [`layout_blocks`]（按代码块显示）。
    pub layout: Option<DiagramResult>,
}

impl PartialEq for DiagramBlock {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.source == other.source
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
    pub(crate) fn new(source: String) -> Self {
        Self {
            id: xxhash_rust::xxh3::xxh3_64(source.as_bytes()),
            source: Arc::from(source),
            layout: None,
        }
    }
}

/// 给 blocks（含列表、引用、脚注、分栏里的）中的每个 mermaid 块做布局。只在后台线程调用。
///
/// `ctx` 用于 egui 字形测量；没有时按估算字宽排。
pub(crate) fn layout_blocks(blocks: &mut [MarkdownBlock], ctx: Option<&egui::Context>) {
    for block in blocks {
        match block {
            MarkdownBlock::Diagram(diagram) => {
                diagram.layout = Some(diagram::layout_source(&diagram.source, ctx));
            }
            MarkdownBlock::List(list) => {
                for item in &mut list.items {
                    layout_blocks(&mut item.blocks, ctx);
                }
            }
            MarkdownBlock::Quote(children)
            | MarkdownBlock::FootnoteDefinition {
                blocks: children, ..
            } => layout_blocks(children, ctx),
            MarkdownBlock::Layout(layout) => {
                for children in layout.children_mut() {
                    layout_blocks(children, ctx);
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

/// 错误框标题。
pub(crate) const ERROR_TITLE: &str = "mermaid error";

/// 绘制一个 mermaid 块。高度只由布局结果与宽度决定（测量与虚拟化绘制一致）。
pub(crate) fn render_diagram_block(
    ui: &mut Ui,
    block: &DiagramBlock,
    width: f32,
    mode: theme::ThemeMode,
) {
    match &block.layout {
        None => {
            crate::gui::markdown_preview::render_code_block(
                ui,
                Some("mermaid"),
                &block.source,
                width,
                mode,
            );
        }
        Some(Err(error)) => {
            markdown_chart::render_error_box(ui, ERROR_TITLE, &error.text(), width, mode);
        }
        Some(Ok(layout)) => {
            let (scale, size) = fit(layout.size(), width);
            if size.x <= width + 0.5 {
                // 放得下：居中，占满一行宽度。
                let (rect, _) = ui.allocate_exact_size(vec2(width, size.y), Sense::hover());
                if ui.is_rect_visible(rect) {
                    let origin = rect.left_top() + vec2(((width - size.x) / 2.0).floor(), 0.0);
                    diagram::paint(ui.painter(), layout, Transform { origin, scale }, mode);
                }
            } else {
                egui::ScrollArea::horizontal()
                    .id_salt(("mermaid-scroll", block.id))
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
    }
}

#[cfg(test)]
#[path = "markdown_diagram_test.rs"]
mod tests;
