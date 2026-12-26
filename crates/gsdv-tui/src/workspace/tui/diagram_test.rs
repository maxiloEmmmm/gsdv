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
        hovered: None,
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
    assert_eq!(
        blocks.diagrams.rows(*id, 100, FigureWindow::of(40, false)),
        1
    );
    assert!(blocks.apply_diagram_built(*id, build_diagram(source)));
    let rows = blocks.diagrams.rows(*id, 100, FigureWindow::of(40, false));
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
    assert!(text.contains("drag · keys ↗"), "{text}");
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
            hovered: None,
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

/// 测试辅助：按请求在当前线程完成后台构建（含过渡），换入结果。示例：重写后 -> 动画器开始过渡。
fn finish(blocks: &mut ChartBlocks) {
    for request in blocks.diagrams.take_requests() {
        let id = request.id;
        let (result, _) = build_diagram_resolved(request, None);
        blocks.apply_diagram_built(id, result);
    }
}

/// 测试辅助：第一个图块的 id。示例：一个 mermaid 块的文档 -> 它的 id。
fn first_id(blocks: &ChartBlocks) -> u64 {
    blocks.diagrams.order[0]
}

const FLOWING: &str = "flowchart LR\n  a[Client] e1@--> b[API]\n  e1@{ animate: true }\n";

const TREE: &str = r#"{"data": {"id": "app", "children": [
  {"id": "ui", "children": [{"id": "panels"}, {"id": "editor"}]},
  {"id": "core", "children": [{"id": "store"}]}]},
 "node": {"style": {"labelText": {"expr": "d.id"}, "labelPlacement": "right"}},
 "layout": {"type": "indented", "direction": "LR", "indent": 60, "getHeight": {"expr": "16"}, "getWidth": {"expr": "16"}}}"#;

#[test]
fn rewriting_a_drawn_block_transitions_from_the_current_frame() {
    let md = format!("```mermaid\n{FLOW}```\n");
    let mut blocks = ChartBlocks::default();
    ready(&mut blocks, &md);
    draw_preview(&mut blocks, &md, TuiRect::new(0, 0, 100, 30), None);
    let edited = md.replace("D[Reject]", "D[Reject] --> E[Retry]");
    assert!(blocks.sync(&edited));
    let requests = blocks.diagrams.take_requests();
    assert_eq!(requests.len(), 1);
    let request = requests.into_iter().next().unwrap();
    let id = request.id;
    let morph = request
        .morph
        .as_ref()
        .expect("drawn block sends its current frame");
    assert_eq!(morph.change, Change::Data);
    // 过渡在后台建好，随结果一起回来。
    let (result, _) = build_diagram_resolved(request, None);
    let Ok(built) = result.as_ref() else {
        panic!("built");
    };
    assert!(built.morph.as_ref().is_some_and(|m| m.tween.is_some()));
    blocks.apply_diagram_built(id, result);
    let now = Instant::now();
    assert!(blocks.diagrams.transitioning(id, now));
    // 过渡中可见就唤醒（16 ms 一帧），结束后不再唤醒（没有循环动效）。
    draw_preview(&mut blocks, &edited, TuiRect::new(0, 0, 100, 30), None);
    assert!(blocks.next_frame(now).is_some());
    assert!(blocks.animating());
    let later = now + Duration::from_secs(5);
    assert!(!blocks.diagrams.transitioning(id, later));
    assert_eq!(blocks.next_frame(later), None);
}

#[test]
fn stale_background_tweens_are_rebuilt_on_the_ui_thread_for_small_diagrams() {
    let md = format!("```mermaid\n{FLOW}```\n");
    let mut blocks = ChartBlocks::default();
    ready(&mut blocks, &md);
    draw_preview(&mut blocks, &md, TuiRect::new(0, 0, 100, 30), None);
    let edited = md.replace("D[Reject]", "D[Reject] --> E[Retry]");
    blocks.sync(&edited);
    let request = blocks.diagrams.take_requests().pop().expect("request");
    let id = request.id;
    let stale = request.morph.as_ref().map(|m| m.seq);
    // 后台构建期间动画器换过几何（例如换档）：起点过期。
    blocks.diagrams.entries.get_mut(&id).unwrap().seq += 1;
    let (result, _) = build_diagram_resolved(request, None);
    blocks.apply_diagram_built(id, result);
    assert_ne!(stale, Some(blocks.diagrams.entries[&id].seq));
    // 小图：UI 线程从当前画面重建过渡。
    assert!(blocks.diagrams.transitioning(id, Instant::now()));
}

#[test]
fn hidden_blocks_never_wake_the_loop() {
    let md = format!("```mermaid\n{FLOWING}```\n");
    let mut blocks = ChartBlocks::default();
    ready(&mut blocks, &md);
    let now = Instant::now();
    // 还没画过：没有动画器，也不唤醒。
    assert_eq!(blocks.next_frame(now), None);
    draw_preview(&mut blocks, &md, TuiRect::new(0, 0, 100, 30), None);
    // 画出来了：流动的边每 33 ms 一帧，mermaid 不播 enter。
    assert!(!blocks.diagrams.enter_pending(first_id(&blocks)));
    assert!(blocks.next_frame(now).is_some());
    assert!(blocks.animating());
    // 下一帧没画它（滚出视口、切走预览、面板收起）：不推进、不唤醒。
    blocks.begin_frame();
    assert_eq!(blocks.next_frame(now), None);
    assert!(!blocks.animating());
}

#[test]
fn static_diagrams_add_no_frames() {
    let md = format!("```mermaid\n{FLOW}```\n");
    let mut blocks = ChartBlocks::default();
    ready(&mut blocks, &md);
    draw_preview(&mut blocks, &md, TuiRect::new(0, 0, 100, 30), None);
    assert_eq!(blocks.next_frame(Instant::now()), None);
    assert!(!blocks.animating());
}

#[test]
fn g6_enter_waits_until_the_block_is_on_screen() {
    let md = format!("```g6\n{TREE}\n```\n");
    let mut blocks = ChartBlocks::default();
    blocks.sync(&md);
    finish(&mut blocks);
    let id = first_id(&blocks);
    assert!(blocks.diagrams.enter_pending(id));
    let now = Instant::now();
    assert!(!blocks.start_visible_enters(now), "not drawn yet");
    // 第一帧留空，batch_end 开始 enter。
    let (lines, _) = draw_preview(&mut blocks, &md, TuiRect::new(0, 0, 100, 30), None);
    assert!(!screen(&lines).contains("panels"), "{}", screen(&lines));
    assert!(blocks.start_visible_enters(now));
    assert!(blocks.diagrams.transitioning(id, now));
    assert!(blocks.next_frame(now).is_some());
}

#[test]
fn folding_a_tree_node_transitions_with_collapse() {
    let md = format!("```g6\n{TREE}\n```\n");
    let mut blocks = ChartBlocks::default();
    blocks.sync(&md);
    finish(&mut blocks);
    let id = first_id(&blocks);
    draw_preview(&mut blocks, &md, TuiRect::new(0, 0, 100, 30), None);
    blocks.start_visible_enters(Instant::now());
    draw_preview(&mut blocks, &md, TuiRect::new(0, 0, 100, 30), None);
    // 光标移到第一个节点（根），`c` 折叠。
    blocks
        .diagrams
        .handle(id, DiagramInput::Graph(GraphKey::Next));
    assert!(
        blocks
            .diagrams
            .handle(id, DiagramInput::Graph(GraphKey::Collapse))
    );
    let requests = blocks.diagrams.take_requests();
    assert_eq!(requests.len(), 1);
    let change = requests[0].morph.as_ref().map(|m| m.change.clone());
    assert!(matches!(change, Some(Change::Collapse(_))), "{change:?}");
    for request in requests {
        let (result, _) = build_diagram_resolved(request, None);
        blocks.apply_diagram_built(id, result);
    }
    assert!(blocks.diagrams.transitioning(id, Instant::now()));
}

/// A sequence diagram of `messages` messages between two participants, as a document.
fn sequence(messages: usize) -> String {
    let lines: String = (1..=messages)
        .map(|at| format!("  U->>P: part {at}\n"))
        .collect();
    format!(
        "```mermaid\nsequenceDiagram\n  participant U as Uploader\n  participant P as Proxy\n{lines}```\n"
    )
}

/// The `rows` by 80 screen with `markdown` in it, its figure over the whole of it when `full`.
fn sequence_screen(blocks: &mut ChartBlocks, markdown: &str, rows: u16, full: bool) -> String {
    blocks.full = full;
    let rect = TuiRect::new(0, 0, 80, rows);
    screen(&draw_preview(blocks, markdown, rect, None).0)
}

#[test]
fn a_figure_one_row_over_its_window_is_drawn_whole() {
    let window = FigureWindow::of(40, false);
    assert_eq!(window.place(30, true), (30, false));
    assert_eq!(window.place(31, true), (31, false));
    assert_eq!(window.place(32, true), (30, true));
    assert_eq!(window.place(31, false), (30, true));
    assert_eq!(FigureWindow::of(40, true).place(41, true), (39, true));

    let markdown = sequence(14);
    let mut blocks = ChartBlocks::default();
    ready(&mut blocks, &markdown);
    let id = first_id(&blocks);
    let high = blocks.diagrams.rows(id, 80, FigureWindow::of(400, false));
    // The page in which three quarters are one row less than the figure, and the next smaller one.
    let page = (8..400).find(|rows| FigureWindow::of(*rows, false).rows == high - 1);
    let page = page.expect("such a page");
    assert_eq!(
        blocks.diagrams.rows(id, 80, FigureWindow::of(page, false)),
        high
    );
    let whole = sequence_screen(&mut blocks, &markdown, page, false);
    assert!(!whole.contains("drag"), "{whole}");
    assert_eq!(whole.matches("Proxy").count(), 2, "both ends: {whole}");
    let browsed = sequence_screen(&mut blocks, &markdown, page - 2, false);
    assert!(browsed.contains("drag · keys ↗"), "{browsed}");
}

#[test]
fn a_browsed_sequence_moves_as_one_picture_except_over_the_full_screen() {
    let markdown = sequence(40);
    let mut blocks = ChartBlocks::default();
    ready(&mut blocks, &markdown);
    let id = first_id(&blocks);
    for full in [false, true] {
        let before = sequence_screen(&mut blocks, &markdown, 40, full);
        assert!(
            before.contains("Uploader") && !before.contains('▔'),
            "{before}"
        );
        blocks.handle_input(id, ChartInput::DragStart(10, 20));
        blocks.handle_input(id, ChartInput::Drag(10, 8));
        blocks.handle_input(id, ChartInput::DragEnd(10, 8));
        let after = sequence_screen(&mut blocks, &markdown, 40, full);
        assert_eq!(after.contains("Uploader"), full, "full {full}: {after}");
        assert_eq!(after.contains('▔'), full, "full {full}: {after}");
        // Back to the top for the next round.
        blocks.handle_input(id, ChartInput::DragStart(10, 8));
        blocks.handle_input(id, ChartInput::Drag(10, 20));
        blocks.handle_input(id, ChartInput::DragEnd(10, 20));
    }
}
