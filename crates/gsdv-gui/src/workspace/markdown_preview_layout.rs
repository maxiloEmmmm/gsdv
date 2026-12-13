//! GUI 报告布局：把 `markdoc::layout` 的布局树转成 [`MarkdownBlock::Layout`] 并绘制。
//!
//! 解析在 `markdown_preview::parse` 中完成（随 preview blocks 缓存）；绘制只做列宽分配与 egui 布局。
//! 列宽规则与 TUI 相同（`md_layout::allocate_widths`），`gap=` / `min=` 以单元格为单位，
//! GUI 按 [`md_layout::GUI_PX_PER_CELL`] 换算成像素。

use super::{ChartOccurrences, ChartRenderContext, MarkdownBlock, parse_flow, render_blocks};
use crate::workspace::theme;
use eframe::egui::{
    self, Align, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Stroke, Ui, UiBuilder, Vec2,
};
use markdoc::layout::{
    self as md_layout, ColumnSpec, Container, ContainerKind, LayoutNode, VAlign,
};

/// 堆叠的列之间、卡片标题与内容之间的垂直间距。
const STACK_SPACING: f32 = 12.0;
/// 卡片内边距。
const BOX_PADDING: i8 = 12;

/// 布局块。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LayoutBlock {
    /// 水平分栏。
    Row(LayoutRow),
    /// 带细边框与可选标题的卡片。
    Box {
        title: Option<String>,
        blocks: Vec<MarkdownBlock>,
    },
    /// 普通纵向容器（行外的 col、未知名字、超深嵌套）。
    Plain(Vec<MarkdownBlock>),
    /// 结构问题提示（例如未闭合）。
    Warning(String),
}

/// 一行分栏。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LayoutRow {
    /// 列间距（单元格）。
    pub(crate) gap: u16,
    /// 垂直对齐。
    pub(crate) align: VAlign,
    /// 列。
    pub(crate) columns: Vec<LayoutColumn>,
}

/// 一列。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LayoutColumn {
    /// 权重 × 1000（保持 `Eq`）。
    pub(crate) weight_milli: u32,
    /// 最小宽度（单元格）。
    pub(crate) min: u16,
    /// 内容。
    pub(crate) blocks: Vec<MarkdownBlock>,
}

impl LayoutColumn {
    fn spec(&self) -> ColumnSpec {
        ColumnSpec {
            weight: self.weight_milli as f32 / 1000.0,
            min: f32::from(self.min) * md_layout::GUI_PX_PER_CELL,
        }
    }
}

impl LayoutBlock {
    /// 按文档顺序列出子 block 列表。
    pub(crate) fn children(&self) -> Vec<&[MarkdownBlock]> {
        match self {
            Self::Row(row) => row.columns.iter().map(|c| c.blocks.as_slice()).collect(),
            Self::Box { blocks, .. } | Self::Plain(blocks) => vec![blocks.as_slice()],
            Self::Warning(_) => Vec::new(),
        }
    }

    /// 同 [`Self::children`]，可变。
    pub(crate) fn children_mut(&mut self) -> Vec<&mut Vec<MarkdownBlock>> {
        match self {
            Self::Row(row) => row.columns.iter_mut().map(|c| &mut c.blocks).collect(),
            Self::Box { blocks, .. } | Self::Plain(blocks) => vec![blocks],
            Self::Warning(_) => Vec::new(),
        }
    }
}

/// 解析含布局标记的 Markdown：片段各自走普通解析，chart 编号在全文共享。
pub(super) fn parse_layout(
    markdown: &str,
    chart_occurrences: &mut ChartOccurrences,
) -> Vec<MarkdownBlock> {
    convert_nodes(&md_layout::parse(markdown), chart_occurrences)
}

fn convert_nodes(
    nodes: &[LayoutNode],
    chart_occurrences: &mut ChartOccurrences,
) -> Vec<MarkdownBlock> {
    let mut blocks = Vec::new();
    for node in nodes {
        match node {
            LayoutNode::Markdown { text, .. } => {
                blocks.extend(parse_flow(text, chart_occurrences));
            }
            LayoutNode::Warning(message) => {
                blocks.push(MarkdownBlock::Layout(LayoutBlock::Warning(message.clone())));
            }
            LayoutNode::Container(container) => {
                blocks.push(MarkdownBlock::Layout(convert_container(
                    container,
                    chart_occurrences,
                )));
            }
        }
    }
    blocks
}

fn convert_container(
    container: &Container,
    chart_occurrences: &mut ChartOccurrences,
) -> LayoutBlock {
    match &container.kind {
        ContainerKind::Row { gap, align } => LayoutBlock::Row(LayoutRow {
            gap: *gap,
            align: *align,
            columns: md_layout::row_columns(container)
                .into_iter()
                .map(|(spec, nodes)| LayoutColumn {
                    weight_milli: (spec.weight * 1000.0).round() as u32,
                    min: spec.min as u16,
                    blocks: convert_nodes(nodes, chart_occurrences),
                })
                .collect(),
        }),
        ContainerKind::Box { title } => LayoutBlock::Box {
            title: title.clone(),
            blocks: convert_nodes(&container.children, chart_occurrences),
        },
        ContainerKind::Col { .. } | ContainerKind::Plain => {
            LayoutBlock::Plain(convert_nodes(&container.children, chart_occurrences))
        }
    }
}

/// 一行的列宽（像素）；`None` 表示太窄、改为纵向堆叠。
pub(crate) fn row_widths(row: &LayoutRow, width: f32) -> Option<Vec<f32>> {
    let specs: Vec<ColumnSpec> = row.columns.iter().map(LayoutColumn::spec).collect();
    md_layout::allocate_widths(
        width,
        f32::from(row.gap) * md_layout::GUI_PX_PER_CELL,
        &specs,
        md_layout::GUI_STACK_MIN_PX,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_layout(
    ui: &mut Ui,
    block: &LayoutBlock,
    width: f32,
    mode: theme::ThemeMode,
    depth: usize,
    heading_offsets: &mut Vec<f32>,
    origin_y: f32,
    charts: Option<&mut ChartRenderContext<'_>>,
) {
    match block {
        LayoutBlock::Row(row) => render_row(
            ui,
            row,
            width,
            mode,
            depth,
            heading_offsets,
            origin_y,
            charts,
        ),
        LayoutBlock::Plain(blocks) => {
            ui.vertical(|ui| {
                ui.set_width(width);
                render_blocks(
                    ui,
                    blocks,
                    width,
                    mode,
                    depth,
                    heading_offsets,
                    origin_y,
                    charts,
                    None,
                );
            });
        }
        LayoutBlock::Box { title, blocks } => {
            let inner = (width - 2.0 * f32::from(BOX_PADDING) - 2.0).max(80.0);
            Frame::new()
                .stroke(Stroke::new(
                    1.0,
                    theme::muted_for(mode).gamma_multiply(0.45),
                ))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_MD))
                .inner_margin(Margin::same(BOX_PADDING))
                .show(ui, |ui| {
                    ui.set_width(inner);
                    if let Some(title) = title.as_deref().filter(|t| !t.trim().is_empty()) {
                        ui.label(
                            RichText::new(title.trim())
                                .font(FontId::new(15.0, theme::markdown_strong_font_family()))
                                .color(theme::text_for(mode)),
                        );
                        ui.add_space(STACK_SPACING * 0.5);
                    }
                    render_blocks(
                        ui,
                        blocks,
                        inner,
                        mode,
                        depth,
                        heading_offsets,
                        origin_y,
                        charts,
                        None,
                    );
                });
        }
        LayoutBlock::Warning(message) => {
            ui.label(
                RichText::new(format!("⚠ {message}"))
                    .size(12.0)
                    .color(theme::warning_for(mode)),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_row(
    ui: &mut Ui,
    row: &LayoutRow,
    width: f32,
    mode: theme::ThemeMode,
    depth: usize,
    heading_offsets: &mut Vec<f32>,
    origin_y: f32,
    mut charts: Option<&mut ChartRenderContext<'_>>,
) {
    let Some(widths) = row_widths(row, width) else {
        // 太窄：按顺序纵向堆叠，每列占满整行。
        ui.vertical(|ui| {
            ui.set_width(width);
            for (index, column) in row.columns.iter().enumerate() {
                if index > 0 {
                    ui.add_space(STACK_SPACING);
                }
                render_blocks(
                    ui,
                    &column.blocks,
                    width,
                    mode,
                    depth,
                    heading_offsets,
                    origin_y,
                    charts.as_deref_mut(),
                    None,
                );
            }
        });
        return;
    };
    let gap = f32::from(row.gap) * md_layout::GUI_PX_PER_CELL;
    let top_left = ui.cursor().min;
    // 居中/底部对齐需要各列高度：用上一帧的测量值，变化时请求 egui 重跑本帧。
    let align_id = ui.scope_id().with((
        "md-layout-row",
        top_left.x.round() as i32,
        (top_left.y - origin_y).round() as i32,
    ));
    let previous: Option<Vec<f32>> = (row.align != VAlign::Top)
        .then(|| ui.data(|data| data.get_temp(align_id)))
        .flatten();
    let tallest = previous
        .as_ref()
        .map_or(0.0, |heights| heights.iter().copied().fold(0.0, f32::max));
    let mut heights = Vec::with_capacity(widths.len());
    let mut bottom = top_left.y;
    let mut x = top_left.x;
    for (index, (column, column_width)) in row.columns.iter().zip(&widths).enumerate() {
        let measured = previous.as_ref().and_then(|heights| heights.get(index));
        let offset = match (row.align, measured) {
            (VAlign::Center, Some(height)) => ((tallest - height) * 0.5).max(0.0),
            (VAlign::Bottom, Some(height)) => (tallest - height).max(0.0),
            _ => 0.0,
        };
        let rect = Rect::from_min_size(
            Pos2::new(x, top_left.y + offset),
            Vec2::new(*column_width, f32::INFINITY),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("md-layout-col", index))
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_width(*column_width);
        render_blocks(
            &mut child,
            &column.blocks,
            *column_width,
            mode,
            depth,
            heading_offsets,
            origin_y,
            charts.as_deref_mut(),
            None,
        );
        let content = child.min_rect();
        heights.push(content.height());
        bottom = bottom.max(content.bottom());
        x += column_width + gap;
    }
    if row.align != VAlign::Top && previous.as_ref() != Some(&heights) {
        ui.data_mut(|data| data.insert_temp(align_id, heights));
        ui.ctx().request_discard("markdown layout row alignment");
    }
    ui.advance_cursor_after_rect(Rect::from_min_max(
        top_left,
        Pos2::new(top_left.x + width, bottom),
    ));
}

#[cfg(test)]
#[path = "markdown_preview_layout_test.rs"]
mod tests;
