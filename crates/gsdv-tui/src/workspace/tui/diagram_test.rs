use super::*;

/// 测试辅助：按 mermaid 构建（代替后台任务）。示例：`flowchart LR\nA-->B` -> Ok。
fn build_diagram(source: &str) -> DiagramBuild {
    build_lang(DiagramLang::Mermaid, source, &g6::Overrides::default())
}

/// 测试辅助：该块是否已构建且没出错。示例：重建期间旧排版仍在 -> true。
fn is_ready(blocks: &DiagramBlocks, id: u64) -> bool {
    matches!(
        blocks.entries.get(&id).map(|e| &e.body),
        Some(Body::Ready { .. })
    )
}

const FLOW: &str =
    "flowchart LR\n  A[Start] --> B{Valid?}\n  B -->|yes| C[(Store)]\n  B -->|no| D[Reject]\n";

/// 同步并在当前线程完成构建（代替后台任务）。
fn ready(blocks: &mut ChartBlocks, markdown: &str) {
    blocks.sync(markdown);
    for request in blocks.diagrams.take_requests() {
        blocks.apply_diagram_built(request.id, build_diagram(&request.source));
    }
}

fn draw_preview(
    blocks: &mut ChartBlocks,
    markdown: &str,
    rect: TuiRect,
    focused: Option<u64>,
) -> (Vec<RenderLine>, Vec<HitRegion>) {
    let mut cache = termframe::markdown::MarkdownCache::default();
    let mut scroll = 0;
    let mut lines = vec![RenderLine::default(); usize::from(rect.y + rect.height)];
    let mut hit_regions = Vec::new();
    let mut renderer = TuiChartRenderer {
        workbench: "doc",
        charts: blocks,
        viewport_rows: rect.height,
        focused,
        hit_regions: &mut hit_regions,
        now: Instant::now(),
    };
    termframe::markdown::draw_with(
        &mut lines,
        &mut cache,
        markdown,
        rect,
        &mut scroll,
        &tui_markdown_palette().to_termframe(),
        &mut renderer,
    );
    (lines, hit_regions)
}

fn plain(line: &RenderLine) -> String {
    let mut columns: Vec<char> = Vec::new();
    for overlay in &line.overlays {
        let text = termframe::text::ansi_plain_columns(&overlay.text);
        for (offset, ch) in text.chars().enumerate() {
            let x = usize::from(overlay.x) + offset;
            if columns.len() <= x {
                columns.resize(x + 1, ' ');
            }
            columns[x] = ch;
        }
    }
    columns
        .into_iter()
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn screen(lines: &[RenderLine]) -> String {
    lines.iter().map(plain).collect::<Vec<_>>().join("\n")
}

#[test]
fn mermaid_blocks_are_synced_built_in_background_and_drawn() {
    let md = format!("# Doc\n\n```mermaid\n{FLOW}```\n\nafter\n");
    let mut blocks = ChartBlocks::default();
    assert!(blocks.sync(&md));
    let requests = blocks.diagrams.take_requests();
    assert_eq!(requests.len(), 1, "one background build per block");
    assert!(blocks.diagrams.take_requests().is_empty());
    let (id, source) = (&requests[0].id, &requests[0].source);
    // 构建完成前只占一行，什么都不画。
    assert_eq!(blocks.diagrams.rows(*id, 100, 30), 1);
    assert!(blocks.apply_diagram_built(*id, build_diagram(source)));
    let rows = blocks.diagrams.rows(*id, 100, 30);
    assert!(rows >= 3, "{rows}");
    let (lines, _) = draw_preview(&mut blocks, &md, TuiRect::new(0, 0, 100, 40), None);
    let text = screen(&lines);
    for label in ["Start", "Valid?", "Store", "Reject", "yes", "after"] {
        assert!(text.contains(label), "{label} missing:\n{text}");
    }
}

#[test]
fn parse_errors_draw_an_inline_box_with_position_and_hint() {
    let md = "```mermaid\nflowchart LR\n  A[oops --> B\n```\n";
    let mut blocks = ChartBlocks::default();
    ready(&mut blocks, md);
    let (lines, _) = draw_preview(&mut blocks, md, TuiRect::new(0, 0, 80, 20), None);
    let text = screen(&lines);
    assert!(text.contains("mermaid error"), "{text}");
    assert!(text.contains("line 2:"), "{text}");
    assert!(text.contains("hint:"), "{text}");
}

#[test]
fn wide_diagrams_scroll_horizontally_with_keys_and_drag() {
    let wide = "flowchart LR\n  a[alpha one] --> b[bravo two] --> c[charlie three] --> d[delta four] --> e[echo five] --> f[foxtrot six]\n";
    let md = format!("```mermaid\n{wide}```\n");
    let mut blocks = ChartBlocks::default();
    ready(&mut blocks, &md);
    let id = blocks.diagrams.take_requests();
    assert!(id.is_empty());
    let (lines, hits) = draw_preview(&mut blocks, &md, TuiRect::new(0, 0, 30, 20), None);
    let text = screen(&lines);
    assert!(text.contains("click, ←/→"), "{text}");
    assert!(!text.contains("foxtrot"), "clipped, not squeezed");
    let region = hits
        .iter()
        .find_map(|hit| match &hit.left {
            Some(HitAction::ChartArea(region)) => Some(region.clone()),
            _ => None,
        })
        .expect("wide diagram registers a pointer region");
    let id = region.id;
    // ← / → 滚动（夹在图宽之内），拖动也能滚。
    assert_eq!(
        blocks.handle_input(id, ChartInput::Key(ChartKey::Right)),
        (true, true)
    );
    assert_eq!(blocks.diagrams.scroll_x(id), Some(8));
    for _ in 0..100 {
        blocks.handle_input(id, ChartInput::Key(ChartKey::Right));
    }
    let (lines, _) = draw_preview(&mut blocks, &md, TuiRect::new(0, 0, 30, 20), Some(id));
    let text = screen(&lines);
    assert!(text.contains("foxtrot"), "{text}");
    assert!(text.contains("Esc"), "focused hint: {text}");
    let max = blocks.diagrams.scroll_x(id).unwrap();
    blocks.handle_input(id, ChartInput::DragStart(10, 1));
    blocks.handle_input(id, ChartInput::Drag(20, 1));
    assert_eq!(blocks.diagrams.scroll_x(id), Some(max - 10));
    // 滚轮不归图：继续滚动预览。
    assert_eq!(
        blocks.handle_input(id, ChartInput::Wheel(1, 1, 1)),
        (false, false)
    );
}

#[test]
fn diagrams_inside_layout_columns_use_the_column_width() {
    let md = format!(
        ":::: row\n::: col\n```mermaid\n{FLOW}```\n:::\n::: col\nnotes on the right\n:::\n::::\n"
    );
    let mut blocks = ChartBlocks::default();
    ready(&mut blocks, &md);
    let (lines, _) = draw_preview(&mut blocks, &md, TuiRect::new(0, 0, 120, 30), None);
    let text = screen(&lines);
    assert!(text.contains("Start"), "{text}");
    assert!(text.contains("notes on the right"), "{text}");
    let doc = termframe::markdown::markdown_document(
        &md,
        120,
        &TuiChartRenderer {
            workbench: "doc",
            charts: &mut blocks,
            viewport_rows: 30,
            focused: None,
            hit_regions: &mut Vec::new(),
            now: Instant::now(),
        },
    );
    let block = doc.blocks.first().expect("diagram block");
    assert!(block.width < 70, "column width {}", block.width);
}

#[test]
fn editing_keeps_the_old_diagram_until_the_new_one_arrives() {
    let md = format!("```mermaid\n{FLOW}```\n");
    let mut blocks = ChartBlocks::default();
    ready(&mut blocks, &md);
    let edited = md.replace("Reject", "Refuse");
    assert!(blocks.sync(&edited));
    let requests = blocks.diagrams.take_requests();
    assert_eq!(requests.len(), 1);
    let id = requests[0].id;
    assert!(
        is_ready(&blocks.diagrams, id),
        "old layout stays while rebuilding"
    );
    blocks.apply_diagram_built(id, build_diagram(&requests[0].source));
    let (lines, _) = draw_preview(&mut blocks, &edited, TuiRect::new(0, 0, 100, 30), None);
    assert!(screen(&lines).contains("Refuse"));
}

#[test]
fn build_errors_are_readable() {
    let Err(error) = build_diagram("pie\n \"a\": 1\n") else {
        panic!("pie is not supported");
    };
    assert!(error.contains("line 1:1"), "{error}");
    assert!(error.contains("hint: "), "{error}");
}
