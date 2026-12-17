use super::super::*;
use markdoc::fence::fenced_sources;
use markdoc::layout::TUI_STACK_MIN_CELLS;

/// 把文档行按片段位置拼成纯文本网格（块行显示为 `#`）。
fn grid(document: &MarkdownDocument, width: u16) -> Vec<String> {
    document
        .lines
        .iter()
        .map(|line| {
            let mut cells = vec![' '; usize::from(width)];
            let mut put = |x: u16, text: &str, kind: LineKind| {
                let text = match kind {
                    LineKind::Block { .. } => "#".to_string(),
                    _ => text.to_string(),
                };
                for (offset, ch) in text.chars().enumerate() {
                    if let Some(cell) = cells.get_mut(usize::from(x) + offset) {
                        *cell = ch;
                    }
                }
            };
            put(0, &line.text, line.kind);
            for part in &line.parts {
                put(part.x, &part.text, part.kind);
            }
            cells.into_iter().collect::<String>().trim_end().to_string()
        })
        .collect()
}

fn palette() -> MarkdownPalette {
    MarkdownPalette {
        background: Rgb(0, 0, 0),
        body: Rgb(1, 1, 1),
        heading: Rgb(2, 2, 2),
        subheading: Rgb(3, 3, 3),
        muted: Rgb(4, 4, 4),
        code: Rgb(5, 5, 5),
        rule: Rgb(6, 6, 6),
        inserted: Rgb(7, 7, 7),
        deleted: Rgb(8, 8, 8),
    }
}

/// 接管 `chart` 块（3 行），记录绘制区域。
#[derive(Default)]
struct Charts(Vec<(u64, Rect, u16)>);

impl FencedBlockRenderer for Charts {
    fn measure(&self, info: &str, _: &str, _: u64, _: u16) -> Option<u16> {
        (info == "chart").then_some(3)
    }

    fn draw(&mut self, _: &mut [Line], block: &FencedBlock, area: Rect, skip: u16) {
        self.0.push((block.id, area, skip));
    }
}

const TWO_COLUMNS: &str =
    "Intro\n\n:::: row\n::: col\n# Left\nleft body\n:::\n::: col\nright body\n:::\n::::\n\nOutro\n";

#[test]
fn wide_row_places_columns_side_by_side() {
    let document = markdown_document(TWO_COLUMNS, 70, &NoFencedBlocks);
    assert_eq!(
        grid(&document, 70),
        vec![
            "Intro",
            "",
            "Left                                right body",
            "left body",
            "",
            "Outro",
        ]
    );
    assert_eq!(document.lines[2].kind, LineKind::Heading(1));
    assert_eq!(document.lines[2].parts[0].x, 36);
}

#[test]
fn narrow_row_stacks_columns_in_order() {
    let width = TUI_STACK_MIN_CELLS * 2 + 1;
    let document = markdown_document(TWO_COLUMNS, width, &NoFencedBlocks);
    assert_eq!(
        grid(&document, width),
        vec![
            "Intro",
            "",
            "Left",
            "left body",
            "",
            "right body",
            "",
            "Outro",
        ]
    );
    assert!(document.lines.iter().all(|line| line.parts.is_empty()));
}

#[test]
fn charts_in_columns_use_column_width_and_position() {
    let markdown = ":::: row gap=4\n::: col 2\n```chart\n{}\n```\n:::\n::: col\ntext\n\n```chart\n{\"a\":1}\n```\n:::\n::::\n";
    let document = markdown_document(markdown, 100, &Charts::default());
    assert_eq!(document.blocks.len(), 2);
    assert_eq!((document.blocks[0].x, document.blocks[0].width), (0, 64));
    assert_eq!((document.blocks[1].x, document.blocks[1].width), (68, 32));
    assert_eq!(document.blocks[0].first_line, 0);
    assert_eq!(document.blocks[1].first_line, 1);
    let sources = fenced_sources(markdown);
    assert_eq!(document.blocks[0].id, sources[0].id);
    assert_eq!(document.blocks[1].id, sources[1].id);
    assert_eq!(
        grid(&document, 100)[..4],
        [
            format!("#{}text", " ".repeat(67)),
            format!("#{}#", " ".repeat(67)),
            format!("#{}#", " ".repeat(67)),
            format!("{}#", " ".repeat(68)),
        ]
    );
}

#[test]
fn draw_hands_each_column_block_its_own_area() {
    let markdown =
        ":::: row\n::: col\n```chart\n1\n```\n:::\n::: col\n```chart\n2\n```\n:::\n::::\n";
    let mut cache = MarkdownCache::default();
    let mut renderer = Charts::default();
    let mut lines = vec![Line::default(); 4];
    let mut scroll = 1;
    draw_with(
        &mut lines,
        &mut cache,
        markdown,
        Rect::new(1, 0, 80, 2),
        &mut scroll,
        &palette(),
        &mut renderer,
    );
    let areas: Vec<_> = renderer
        .0
        .iter()
        .map(|(_, area, skip)| (*area, *skip))
        .collect();
    assert_eq!(
        areas,
        vec![(Rect::new(1, 0, 39, 2), 1), (Rect::new(42, 0, 39, 2), 1)]
    );
}

#[test]
fn row_alignment_pads_shorter_columns() {
    let markdown = ":::: row align=bottom\n::: col\na\n\nb\n\nc\n:::\n::: col\nz\n:::\n::::\n";
    let document = markdown_document(markdown, 80, &NoFencedBlocks);
    let rows = grid(&document, 80);
    assert_eq!(rows[0], "a");
    assert_eq!(rows[2], format!("c{}z", " ".repeat(40)));
}

#[test]
fn box_draws_border_and_title() {
    let markdown = "::: box Summary\nAll good.\n:::\n";
    let document = markdown_document(markdown, 24, &NoFencedBlocks);
    assert_eq!(
        grid(&document, 24),
        vec![
            "╭─ Summary ────────────╮",
            "│ All good.            │",
            "╰──────────────────────╯",
        ]
    );
    assert_eq!(document.lines[0].parts[0].kind, LineKind::Heading(3));
}

#[test]
fn unknown_container_and_warning_keep_content_visible() {
    let markdown = "::: callout\nkept\n:::\n:::: row\n::: col\nopen\n";
    let rows = grid(&markdown_document(markdown, 80, &NoFencedBlocks), 80);
    assert_eq!(rows[0], "kept");
    assert!(rows.iter().any(|row| row.trim() == "open"));
    assert!(
        rows.iter()
            .any(|row| row.contains("⚠ unclosed `::: col` (line 5)")),
        "{rows:?}"
    );
}
