use super::*;
use crate::gui::markdown_preview::{self, MarkdownBlock};

const REPORT: &str = "# Report\n\nIntro.\n\n:::: row\n::: col 2\n## Left\n\n```chart\n{\"type\":\"interval\"}\n```\n:::\n::: col\n## Right\n\n```chart\n{\"type\":\"line\"}\n```\n:::\n::::\n\n## After\n";

fn row(blocks: &[MarkdownBlock]) -> &LayoutRow {
    blocks
        .iter()
        .find_map(|block| match block {
            MarkdownBlock::Layout(LayoutBlock::Row(row)) => Some(row),
            _ => None,
        })
        .expect("row block")
}

#[test]
fn parse_builds_row_with_weighted_columns() {
    let blocks = markdown_preview::parse(REPORT);
    let row = row(&blocks);
    assert_eq!(row.columns.len(), 2);
    assert_eq!(row.columns[0].weight_milli, 2000);
    assert_eq!(row.columns[1].weight_milli, 1000);
    assert!(matches!(
        row.columns[0].blocks[0],
        MarkdownBlock::Heading { level: 2, .. }
    ));
    assert!(matches!(row.columns[1].blocks[1], MarkdownBlock::Chart(_)));
}

#[test]
fn charts_inside_columns_are_collected_in_document_order_with_tui_ids() {
    let blocks = markdown_preview::parse(REPORT);
    let mut charts = Vec::new();
    markdown_preview::collect_chart_blocks(&blocks, &mut charts);
    let gui: Vec<u64> = charts.iter().map(|chart| chart.id).collect();
    let tui: Vec<u64> = termframe::markdown::fenced_sources(REPORT)
        .iter()
        .map(|source| source.id)
        .collect();
    assert_eq!(gui.len(), 2);
    assert_eq!(gui, tui);
}

#[test]
fn plain_markdown_parse_is_unchanged() {
    let markdown = "# A\n\ntext ::: not a fence\n";
    assert!(
        markdown_preview::parse(markdown)
            .iter()
            .all(|block| !matches!(block, MarkdownBlock::Layout(_)))
    );
}

#[test]
fn row_widths_follow_weights_and_stack_below_threshold() {
    let blocks = markdown_preview::parse(REPORT);
    let row = row(&blocks);
    let gap = f32::from(row.gap) * md_layout::GUI_PX_PER_CELL;
    let widths = row_widths(row, 900.0).expect("wide row fits");
    assert!((widths[0] - (900.0 - gap) * 2.0 / 3.0).abs() < 0.01);
    assert!((widths.iter().sum::<f32>() + gap - 900.0).abs() < 0.01);
    // 窄列提升到最小宽度。
    let widths = row_widths(row, 600.0).expect("still fits with min");
    assert!((widths[1] - md_layout::GUI_STACK_MIN_PX).abs() < 0.01);
    // 两列放不下 2 × 260 + gap：堆叠。
    assert!(row_widths(row, 2.0 * md_layout::GUI_STACK_MIN_PX + gap - 1.0).is_none());
}

#[test]
fn unclosed_div_renders_warning_block() {
    let blocks = markdown_preview::parse("::: box Notes\nbody\n");
    let MarkdownBlock::Layout(LayoutBlock::Box { title, blocks }) = &blocks[0] else {
        panic!("{blocks:?}");
    };
    assert_eq!(title.as_deref(), Some("Notes"));
    assert!(matches!(
        blocks.last(),
        Some(MarkdownBlock::Layout(LayoutBlock::Warning(message))) if message.contains("unclosed")
    ));
}

/// 渲染一帧，返回标题偏移。
fn heading_offsets(markdown: &str, width: f32) -> Vec<f32> {
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 2000.0))),
        ..Default::default()
    };
    ctx.run_ui(input.clone(), |_| {}).textures_delta.clear();
    let blocks = markdown_preview::parse(markdown);
    let mut offsets = Vec::new();
    let mut output = ctx.run_ui(input, |ui| {
        offsets = markdown_preview::render_blocks_with_heading_offsets(
            ui,
            &blocks,
            width,
            theme::ThemeMode::Light,
        );
    });
    output.textures_delta.clear();
    offsets
}

#[test]
fn headings_inside_columns_keep_document_order_for_outline() {
    let markdown =
        "# Top\n\n:::: row\n::: col\n## Left\n:::\n::: col\n## Right\n:::\n::::\n\n## After\n";
    let wide = heading_offsets(markdown, 900.0);
    assert_eq!(wide.len(), 4, "one offset per outline entry");
    // 并排：左右两列标题同高，之后的标题在下面。
    assert!((wide[1] - wide[2]).abs() < 0.5, "{wide:?}");
    assert!(wide[3] > wide[2]);
    // 堆叠：按文档顺序递增。
    let narrow = heading_offsets(markdown, 400.0);
    assert_eq!(narrow.len(), 4);
    assert!(
        narrow.windows(2).all(|pair| pair[0] < pair[1]),
        "{narrow:?}"
    );
}

/// 居中对齐用上一帧的列高：第二帧起不再请求 discard（不会每帧重跑）。
#[test]
fn centered_row_settles_without_repeated_discards() {
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 2000.0))),
        ..Default::default()
    };
    ctx.run_ui(input.clone(), |_| {}).textures_delta.clear();
    let blocks = markdown_preview::parse(
        ":::: row align=center\n::: col\na\n\nb\n\nc\n\nd\n:::\n::: col\nshort\n:::\n::::\n",
    );
    let mut discards = Vec::new();
    for _ in 0..4 {
        let mut output = ctx.run_ui(input.clone(), |ui| {
            markdown_preview::render_blocks_with_heading_offsets(
                ui,
                &blocks,
                900.0,
                theme::ThemeMode::Light,
            );
            discards.push(ui.ctx().will_discard());
        });
        output.textures_delta.clear();
    }
    assert!(!discards.last().copied().unwrap_or(true), "{discards:?}");
}
