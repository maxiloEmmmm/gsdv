//! 报告布局（[`markdoc::layout`]）的终端排版：每列按列宽独立排版，再逐行并排合成。
//!
//! 约定：每个函数返回的行里，本次调用新建的围栏块 `first_line` 相对返回的行、`x` 相对返回内容的左边；
//! 调用方把子结果放到自己的坐标里时用 [`shift_blocks`] 平移。

use super::{
    FencedBlock, FencedBlockRenderer, LineKind, LinePart, MarkdownLine, flow_lines,
    wrap_display_text,
};
use crate::text::display_width;
use markdoc::fence::Occurrences;
use markdoc::layout::{self, Container, ContainerKind, LayoutNode, VAlign};

/// 排版上下文：块编号与块列表在整篇文档内共享，保证标识与 [`markdoc::fence::fenced_sources`] 一致。
pub(super) struct Context<'a> {
    pub renderer: &'a dyn FencedBlockRenderer,
    pub occurrences: &'a mut Occurrences,
    pub blocks: &'a mut Vec<FencedBlock>,
    pub links: &'a mut Vec<String>,
}

/// 卡片边框加内边距占用的列数（左右各 2）。
const BOX_CHROME: u16 = 4;

/// 排版一组兄弟节点（纵向）。
pub(super) fn nodes_lines(
    nodes: &[LayoutNode],
    width: u16,
    ctx: &mut Context<'_>,
) -> Vec<MarkdownLine> {
    let mut out: Vec<MarkdownLine> = Vec::new();
    let mut previous_container = false;
    for node in nodes {
        if layout::is_blank(node) {
            continue;
        }
        let first_block = ctx.blocks.len();
        let is_container = matches!(node, LayoutNode::Container(_));
        let lines = match node {
            LayoutNode::Markdown { text, .. } => {
                let (occurrences, blocks) = (&mut *ctx.occurrences, &mut *ctx.blocks);
                flow_lines(text, width, ctx.renderer, occurrences, blocks, ctx.links)
            }
            LayoutNode::Warning(message) => wrap_display_text(&format!("⚠ {message}"), width)
                .into_iter()
                .map(|text| MarkdownLine {
                    text,
                    kind: LineKind::Quote,
                    ..MarkdownLine::default()
                })
                .collect(),
            LayoutNode::Container(container) => container_lines(container, width, ctx),
        };
        if lines.is_empty() {
            continue;
        }
        // 栏与前后内容之间空一行，让分栏区域在紧凑的终端排版里有清楚的边界。
        if !out.is_empty() && (is_container || previous_container) {
            out.push(MarkdownLine::default());
        }
        shift_blocks(&mut ctx.blocks[first_block..], out.len(), 0);
        out.extend(lines);
        previous_container = is_container;
    }
    out
}

fn container_lines(container: &Container, width: u16, ctx: &mut Context<'_>) -> Vec<MarkdownLine> {
    match &container.kind {
        ContainerKind::Row { gap, align } => row_lines(container, *gap, *align, width, ctx),
        ContainerKind::Box { title } if width >= BOX_CHROME + 4 => {
            box_lines(title.as_deref(), &container.children, width, ctx)
        }
        ContainerKind::Box { .. } | ContainerKind::Col { .. } | ContainerKind::Plain => {
            nodes_lines(&container.children, width, ctx)
        }
    }
}

fn row_lines(
    row: &Container,
    gap: u16,
    align: VAlign,
    width: u16,
    ctx: &mut Context<'_>,
) -> Vec<MarkdownLine> {
    let columns = layout::row_columns(row);
    let specs: Vec<_> = columns.iter().map(|(spec, _)| *spec).collect();
    let Some(widths) = layout::allocate_cells(width, gap, &specs, layout::TUI_STACK_MIN_CELLS)
    else {
        // 太窄：按顺序纵向堆叠，每列占满整行。
        let mut out: Vec<MarkdownLine> = Vec::new();
        for (_, nodes) in &columns {
            let first_block = ctx.blocks.len();
            let lines = nodes_lines(nodes, width, ctx);
            if lines.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push(MarkdownLine::default());
            }
            shift_blocks(&mut ctx.blocks[first_block..], out.len(), 0);
            out.extend(lines);
        }
        return out;
    };
    let mut rendered = Vec::with_capacity(columns.len());
    let mut x = 0_u16;
    for ((_, nodes), column_width) in columns.iter().zip(&widths) {
        let first_block = ctx.blocks.len();
        let lines = nodes_lines(nodes, (*column_width).max(1), ctx);
        rendered.push((lines, first_block..ctx.blocks.len(), x));
        x = x.saturating_add(*column_width).saturating_add(gap);
    }
    let height = rendered
        .iter()
        .map(|(lines, ..)| lines.len())
        .max()
        .unwrap_or(0);
    let mut out = vec![MarkdownLine::default(); height];
    for (lines, blocks, x) in rendered {
        let pad = match align {
            VAlign::Top => 0,
            VAlign::Center => (height - lines.len()) / 2,
            VAlign::Bottom => height - lines.len(),
        };
        shift_blocks(&mut ctx.blocks[blocks], pad, x);
        for (index, line) in lines.into_iter().enumerate() {
            place(&mut out[pad + index], line, x);
        }
    }
    out
}

fn box_lines(
    title: Option<&str>,
    children: &[LayoutNode],
    width: u16,
    ctx: &mut Context<'_>,
) -> Vec<MarkdownLine> {
    let first_block = ctx.blocks.len();
    let inner = nodes_lines(children, width - BOX_CHROME, ctx);
    shift_blocks(&mut ctx.blocks[first_block..], 1, BOX_CHROME / 2);
    let span = usize::from(width) - 2;
    let mut out = Vec::with_capacity(inner.len() + 2);
    let mut top = rule_line("╭", span, "╮");
    if let Some(title) = title.filter(|title| !title.trim().is_empty()) {
        let title = crate::text::clip_text_to(title.trim(), span.saturating_sub(4));
        let mut text = String::from("╭─ ");
        text.push_str(&" ".repeat(display_width(title)));
        text.push(' ');
        let used = display_width(&text);
        text.push_str(&"─".repeat((usize::from(width) - 1).saturating_sub(used)));
        text.push('╮');
        top.text = text;
        top.parts.push(LinePart {
            x: 3,
            text: title.to_string(),
            kind: LineKind::Heading(3),
        });
    }
    out.push(top);
    for line in inner {
        let mut row = MarkdownLine {
            text: "│".to_string(),
            kind: LineKind::Rule,
            ..MarkdownLine::default()
        };
        place(&mut row, line, BOX_CHROME / 2);
        row.parts.push(LinePart {
            x: width - 1,
            text: "│".to_string(),
            kind: LineKind::Rule,
        });
        out.push(row);
    }
    out.push(rule_line("╰", span, "╯"));
    out
}

fn rule_line(left: &str, span: usize, right: &str) -> MarkdownLine {
    MarkdownLine {
        text: format!("{left}{}{right}", "─".repeat(span)),
        kind: LineKind::Rule,
        ..MarkdownLine::default()
    }
}

/// 把一行内容放到 `target` 的 `dx` 列处。
fn place(target: &mut MarkdownLine, source: MarkdownLine, dx: u16) {
    let has_main = !source.text.is_empty() || matches!(source.kind, LineKind::Block { .. });
    if has_main {
        let target_free = target.text.is_empty() && !matches!(target.kind, LineKind::Block { .. });
        if dx == 0 && target_free {
            target.text = source.text;
            target.kind = source.kind;
        } else {
            target.parts.push(LinePart {
                x: dx,
                text: source.text,
                kind: source.kind,
            });
        }
    }
    target
        .parts
        .extend(source.parts.into_iter().map(|part| LinePart {
            x: part.x.saturating_add(dx),
            ..part
        }));
}

fn shift_blocks(blocks: &mut [FencedBlock], dy: usize, dx: u16) {
    for block in blocks {
        block.first_line += dy;
        block.x = block.x.saturating_add(dx);
    }
}

#[cfg(test)]
#[path = "markdown_columns_test.rs"]
mod tests;
