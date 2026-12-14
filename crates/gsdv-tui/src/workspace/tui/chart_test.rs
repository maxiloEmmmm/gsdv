use super::*;
use crossterm::event::{KeyEventKind, KeyEventState};

const BAR: &str = r#"{"type":"interval","height":160,
  "data":[{"g":"a","v":3},{"g":"b","v":5},{"g":"c","v":2}],
  "encode":{"x":"g","y":"v","color":"g"}}"#;

fn doc(blocks: &[&str]) -> String {
    let mut out = String::from("# Title\n\nintro\n\n");
    for block in blocks {
        out.push_str("```chart\n");
        out.push_str(block);
        out.push_str("\n```\n\ntext\n\n");
    }
    out
}

/// 同步并在当前线程完成构建（测试里代替后台任务）。
fn ready(blocks: &mut ChartBlocks, markdown: &str) -> Vec<u64> {
    blocks.sync(markdown);
    let requests = blocks.take_requests();
    for (id, source) in &requests {
        blocks.apply_built(
            *id,
            crate::workspace::chart_block::build_chart(source, Some("#0b1016")),
        );
    }
    // 静态断言：跳过 enter 动画（动画测试自己打开）。
    for entry in blocks.blocks.entries.values_mut() {
        entry.enter_pending = false;
    }
    blocks.blocks.order.clone()
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn region(id: u64) -> ChartRegion {
    ChartRegion {
        key: "directory".into(),
        id,
        x: 10,
        y: 5,
        width: 40,
        height: 8,
        skip: 3,
        skip_x: 0,
    }
}

/// 绘制整篇预览，返回帧与命中区。
fn draw_preview(
    blocks: &mut ChartBlocks,
    cache: &mut termframe::markdown::MarkdownCache,
    markdown: &str,
    rect: TuiRect,
    scroll: &mut usize,
) -> (Vec<RenderLine>, Vec<HitRegion>) {
    let mut lines = vec![RenderLine::default(); usize::from(rect.y + rect.height)];
    let mut hit_regions = Vec::new();
    blocks.begin_frame();
    let mut renderer = TuiChartRenderer {
        workbench: "directory",
        charts: blocks,
        viewport_rows: rect.height,
        focused: None,
        hovered: None,
        hit_regions: &mut hit_regions,
        now: Instant::now(),
    };
    termframe::markdown::draw_with(
        &mut lines,
        cache,
        markdown,
        rect,
        scroll,
        &tui_markdown_palette().to_termframe(),
        &mut renderer,
    );
    (lines, hit_regions)
}

fn plain(line: &RenderLine) -> String {
    // 后画的 overlay 在上层：按列合成可见文本。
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

#[test]
fn sync_detects_chart_fences_and_ignores_other_code() {
    let mut blocks = ChartBlocks::default();
    let markdown = format!("{}```json\n{{}}\n```\n", doc(&[BAR, "{}"]));
    assert!(blocks.sync(&markdown));
    assert_eq!(blocks.blocks.order.len(), 2);
    assert!(!blocks.sync(&markdown), "unchanged text is not rescanned");
    assert_eq!(blocks.take_requests().len(), 2);
    assert!(
        blocks.take_requests().is_empty(),
        "each block is built once"
    );
}

#[test]
fn editing_other_text_keeps_chart_and_interaction_state() {
    let mut blocks = ChartBlocks::default();
    let ids = ready(&mut blocks, &doc(&[BAR]));
    blocks.blocks.entries.get_mut(&ids[0]).unwrap().state.locked = true;
    blocks.sync(&format!("{}\nmore text", doc(&[BAR])));
    assert!(blocks.take_requests().is_empty());
    assert!(blocks.blocks.entries[&ids[0]].state.locked);
    assert!(blocks.blocks.entries[&ids[0]].chart().is_some());
}

#[test]
fn editing_chart_in_place_morphs_existing_chart() {
    let mut blocks = ChartBlocks::default();
    let ids = ready(&mut blocks, &doc(&[BAR]));
    let edited = BAR.replace("\"v\":5", "\"v\":9");
    blocks.sync(&doc(&[&edited]));
    let new_id = blocks.blocks.order[0];
    assert_ne!(new_id, ids[0]);
    let entry = &blocks.blocks.entries[&new_id];
    assert!(
        entry.updating,
        "old chart is kept until the new one is ready"
    );
    assert!(entry.chart().is_some());
    // 旧图表先渲染一帧（有旧布局），再装入新结果。
    let now = Instant::now() + Duration::from_secs(5);
    let entry = blocks.blocks.entries.get_mut(&new_id).unwrap();
    if let ChartBody::Ready(chart) = &mut entry.body {
        chart.render(40, 10, &ChartState::default(), now);
    }
    let requests = blocks.take_requests();
    assert_eq!(requests.len(), 1);
    blocks.apply_built(
        new_id,
        crate::workspace::chart_block::build_chart(&requests[0].1, None),
    );
    let entry = blocks.blocks.entries.get_mut(&new_id).unwrap();
    let ChartBody::Ready(chart) = &mut entry.body else {
        panic!("chart ready");
    };
    chart.render(40, 10, &ChartState::default(), now);
    assert!(
        chart.next_frame(now).is_some(),
        "data update plays a morph animation"
    );
}

#[test]
fn stale_build_results_for_removed_blocks_are_dropped() {
    let mut blocks = ChartBlocks::default();
    blocks.sync(&doc(&[BAR]));
    let (id, source) = blocks.take_requests().remove(0);
    blocks.sync("no charts");
    assert!(blocks.blocks.entries.is_empty());
    assert!(!blocks.apply_built(
        id,
        crate::workspace::chart_block::build_chart(&source, None),
    ));
}

#[test]
fn chart_height_comes_from_spec_and_clamps_to_viewport() {
    let mut blocks = ChartBlocks::default();
    let mut hits = Vec::new();
    let renderer = |blocks: &mut ChartBlocks, hits: &mut Vec<HitRegion>, rows| {
        let renderer = TuiChartRenderer {
            workbench: "directory",
            charts: blocks,
            viewport_rows: rows,
            focused: None,
            hovered: None,
            hit_regions: hits,
            now: Instant::now(),
        };
        (
            renderer.measure("chart", BAR, 1, 60),
            renderer.measure("chart", "{}", 2, 60),
            renderer.measure("rust", "{}", 3, 60),
        )
    };
    // 160px -> 10 行；没写 height -> 默认 16 行（块没有标题栏）。
    assert_eq!(
        renderer(&mut blocks, &mut hits, 40),
        (Some(10), Some(16), None)
    );
    assert_eq!(renderer(&mut blocks, &mut hits, 8).1, Some(8), "clamped");
}

#[test]
fn spec_errors_render_as_inline_error_box_without_chrome() {
    let mut blocks = ChartBlocks::default();
    let markdown = doc(&[r#"{"type": "interval", "data": [1,"#]);
    let _ids = ready(&mut blocks, &markdown);
    let mut cache = termframe::markdown::MarkdownCache::default();
    let (lines, hits) = draw_preview(
        &mut blocks,
        &mut cache,
        &markdown,
        TuiRect::new(0, 0, 60, 30),
        &mut 0,
    );
    let text: Vec<String> = lines.iter().map(plain).collect();
    assert!(
        text[2].starts_with("╭ chart spec error ") && text[2].ends_with('╮'),
        "{text:?}"
    );
    assert!(text[3].starts_with("│ ✗ invalid JSON"), "{text:?}");
    let bottom = text.iter().position(|line| line.starts_with('╰')).unwrap();
    assert_eq!(text[bottom + 1], "text", "error box shrinks to its message");
    assert!(
        !text
            .iter()
            .any(|line| line.contains("[Copy]") || line.contains("[Source]")),
        "{text:?}"
    );
    assert!(
        hits.iter()
            .all(|hit| !matches!(hit.left, Some(HitAction::ChartArea(_))))
    );
}

#[test]
fn file_ref_errors_name_the_spec_file_in_the_error_box() {
    let rows = super::error_box(
        "chart file=charts/a.json",
        "charts/a.json: file not found",
        50,
    );
    assert!(
        rows[0].0.starts_with("╭ chart error · charts/a.json "),
        "{rows:?}"
    );
    assert!(
        rows[1].0.starts_with("│ ✗ charts/a.json: file not found"),
        "{rows:?}"
    );
    assert!(
        rows.iter().all(|(row, _)| display_width(row) == 50),
        "{rows:?}"
    );
}

#[test]
fn render_is_cached_until_size_or_state_changes() {
    let mut blocks = ChartBlocks::default();
    let markdown = doc(&[r#"{"type":"interval","animate":false,"height":160,
      "data":[{"g":"a","v":3},{"g":"b","v":5}],"encode":{"x":"g","y":"v"}}"#]);
    let ids = ready(&mut blocks, &markdown);
    let mut cache = termframe::markdown::MarkdownCache::default();
    let rect = TuiRect::new(0, 0, 50, 30);
    draw_preview(&mut blocks, &mut cache, &markdown, rect, &mut 0);
    let first = blocks.blocks.entries[&ids[0]]
        .rendered
        .as_ref()
        .unwrap()
        .rows[0]
        .clone();
    assert!(!blocks.animating(), "animate:false has no frames");
    draw_preview(&mut blocks, &mut cache, &markdown, rect, &mut 0);
    let again = blocks.blocks.entries[&ids[0]]
        .rendered
        .as_ref()
        .unwrap()
        .rows[0]
        .clone();
    assert!(Arc::ptr_eq(&first, &again), "cache hit reuses encoded rows");
    blocks
        .blocks
        .entries
        .get_mut(&ids[0])
        .unwrap()
        .state
        .pointer = Some((5, 5));
    draw_preview(&mut blocks, &mut cache, &markdown, rect, &mut 0);
    let changed = blocks.blocks.entries[&ids[0]]
        .rendered
        .as_ref()
        .unwrap()
        .rows[0]
        .clone();
    assert!(!Arc::ptr_eq(&first, &changed), "state change re-renders");
}

#[test]
fn enter_animation_schedules_frames_only_while_visible() {
    let mut blocks = ChartBlocks::default();
    let markdown = doc(&[BAR]);
    let ids = ready(&mut blocks, &markdown);
    blocks
        .blocks
        .entries
        .get_mut(&ids[0])
        .unwrap()
        .enter_pending = true;
    let now = Instant::now();
    assert!(!blocks.start_visible_enters(now), "not on screen yet");
    let mut cache = termframe::markdown::MarkdownCache::default();
    let rect = TuiRect::new(0, 0, 50, 30);
    // 第一次出现：内容区留空，batch_end 才开始动画。
    draw_preview(&mut blocks, &mut cache, &markdown, rect, &mut 0);
    assert!(blocks.blocks.entries[&ids[0]].rendered.is_none());
    assert!(blocks.start_visible_enters(Instant::now()));
    draw_preview(&mut blocks, &mut cache, &markdown, rect, &mut 0);
    assert!(blocks.animating());
    assert!(blocks.next_frame(Instant::now()).is_some());
    blocks.begin_frame();
    assert!(blocks.next_frame(Instant::now()).is_none(), "scrolled away");
}

#[test]
fn partially_scrolled_chart_draws_only_visible_raster_rows() {
    let mut blocks = ChartBlocks::default();
    let markdown = format!("{}{}", doc(&[BAR]), "tail\n\n".repeat(20));
    let ids = ready(&mut blocks, &markdown);
    let mut cache = termframe::markdown::MarkdownCache::default();
    // 视口 8 行：图表 160px 夹到 8 行画布。行：0 标题、1 intro、2..10 画布、10 text。
    let rect = TuiRect::new(4, 2, 50, 8);
    let mut scroll = 5;
    let (lines, hits) = draw_preview(&mut blocks, &mut cache, &markdown, rect, &mut scroll);
    assert_eq!(scroll, 5);
    let rows = &blocks.blocks.entries[&ids[0]]
        .rendered
        .as_ref()
        .unwrap()
        .rows;
    assert_eq!(rows.len(), 8);
    // 滚动 5：画布第 3 行出现在 rect 顶部，画布剩下 5 行可见，之后是正文。
    for screen in 0..5 {
        let line = &lines[2 + screen];
        assert_eq!(
            line.overlays.last().unwrap().text.as_ref() as &str,
            &*rows[3 + screen]
        );
    }
    assert_eq!(plain(&lines[7]).trim(), "text");
    let chart = hits
        .iter()
        .find_map(|hit| match &hit.left {
            Some(HitAction::ChartArea(region)) => Some(region.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!((chart.y, chart.height, chart.skip), (2, 5, 3));
    assert_eq!(chart.local(10, 2), (6, 3));
    assert!(lines[0].overlays.is_empty() && lines[1].overlays.is_empty());
}

#[test]
fn chart_region_is_found_above_markdown_region() {
    let mut hits = vec![HitRegion {
        rect: TuiRect::new(0, 0, 80, 20),
        left: Some(HitAction::MarkdownPlaceCursor {
            key: "directory".into(),
            origin_x: 0,
            origin_y: 0,
        }),
        right: None,
    }];
    hits.push(HitRegion {
        rect: TuiRect::new(10, 5, 40, 8),
        left: Some(HitAction::ChartArea(region(7))),
        right: None,
    });
    assert_eq!(chart_region_at(&hits, 12, 6).map(|r| r.id), Some(7));
    assert_eq!(chart_region_at(&hits, 2, 6), None);
}

#[test]
fn plain_wheel_over_chart_scrolls_preview_until_keys_badge_enters_keyboard_mode() {
    let mut pointer = ChartPointer::default();
    let wheel = mouse(MouseEventKind::ScrollDown, 12, 6);
    assert_eq!(
        pointer.route(&wheel, Some(region(7))),
        ChartRoute::PassThrough(Vec::new())
    );
    // 按住 Ctrl 不需要焦点。
    let ctrl = MouseEvent {
        modifiers: KeyModifiers::CONTROL,
        ..wheel
    };
    assert!(matches!(
        pointer.route(&ctrl, Some(region(7))),
        ChartRoute::Wheel(_)
    ));
    // 点击图表只交互，不进入键盘模式：滚轮仍然滚动预览。
    pointer.route(
        &mouse(MouseEventKind::Down(MouseButton::Left), 12, 6),
        Some(region(7)),
    );
    pointer.route(
        &mouse(MouseEventKind::Up(MouseButton::Left), 12, 6),
        Some(region(7)),
    );
    assert_eq!(pointer.focused, None);
    assert_eq!(
        pointer.route(&wheel, Some(region(7))),
        ChartRoute::PassThrough(Vec::new())
    );
    // 按右上角的 `keys` 徽标（区域 (10, 5, 40) 第 5 行 44..50 列）进入键盘模式后滚轮交给图表，
    // 坐标按裁剪偏移换算。
    assert_eq!(
        pointer.route(
            &mouse(MouseEventKind::Down(MouseButton::Left), 46, 5),
            Some(region(7)),
        ),
        ChartRoute::Consumed(Vec::new())
    );
    assert_eq!(pointer.focused, Some(("directory".into(), 7)));
    assert_eq!(
        pointer.route(&wheel, Some(region(7))),
        ChartRoute::Wheel(ChartCommand::Input {
            key: "directory".into(),
            id: 7,
            input: ChartInput::Wheel(2, 4, -1),
        })
    );
    // 其他图表仍然滚动预览。
    assert_eq!(
        pointer.route(&wheel, Some(region(8))),
        ChartRoute::PassThrough(Vec::new())
    );
    // 点击图表外释放焦点并交给原有逻辑。
    assert_eq!(
        pointer.route(&mouse(MouseEventKind::Down(MouseButton::Left), 1, 1), None),
        ChartRoute::PassThrough(Vec::new())
    );
    assert_eq!(pointer.focused, None);
}

#[test]
fn hover_moves_into_chart_and_leaves_when_pointer_exits() {
    let mut pointer = ChartPointer::default();
    let route = pointer.route(&mouse(MouseEventKind::Moved, 11, 5), Some(region(7)));
    assert_eq!(
        route,
        ChartRoute::Consumed(vec![ChartCommand::Input {
            key: "directory".into(),
            id: 7,
            input: ChartInput::Move(1, 3),
        }])
    );
    let route = pointer.route(&mouse(MouseEventKind::Moved, 1, 1), None);
    assert_eq!(
        route,
        ChartRoute::PassThrough(vec![ChartCommand::Input {
            key: "directory".into(),
            id: 7,
            input: ChartInput::Leave,
        }])
    );
    assert_eq!(pointer.hovered, None);
}

#[test]
fn scrolling_preview_hides_tooltip_of_hovered_chart() {
    let mut pointer = ChartPointer::default();
    pointer.route(&mouse(MouseEventKind::Moved, 11, 5), Some(region(7)));
    assert_eq!(
        pointer.route(&mouse(MouseEventKind::ScrollDown, 11, 5), Some(region(7))),
        ChartRoute::PassThrough(vec![ChartCommand::Input {
            key: "directory".into(),
            id: 7,
            input: ChartInput::Leave,
        }])
    );
    assert_eq!(pointer.hovered, None);
}

#[test]
fn click_without_drag_becomes_click_and_drag_is_captured() {
    let mut pointer = ChartPointer::default();
    pointer.route(
        &mouse(MouseEventKind::Down(MouseButton::Left), 12, 6),
        Some(region(7)),
    );
    let ChartRoute::Consumed(commands) = pointer.route(
        &mouse(MouseEventKind::Up(MouseButton::Left), 12, 6),
        Some(region(7)),
    ) else {
        panic!("consumed");
    };
    assert!(matches!(
        commands[0],
        ChartCommand::CancelBrush { id: 7, .. }
    ));
    assert!(matches!(
        commands[1],
        ChartCommand::Input {
            input: ChartInput::Click(2, 4),
            ..
        }
    ));
    // 拖出图表区域：仍由按下的图表捕获，坐标夹在区域边缘。
    pointer.route(
        &mouse(MouseEventKind::Down(MouseButton::Left), 12, 6),
        Some(region(7)),
    );
    pointer.route(
        &mouse(MouseEventKind::Drag(MouseButton::Left), 70, 30),
        None,
    );
    assert_eq!(
        pointer.route(&mouse(MouseEventKind::Up(MouseButton::Left), 70, 30), None),
        ChartRoute::Consumed(vec![ChartCommand::Input {
            key: "directory".into(),
            id: 7,
            input: ChartInput::DragEnd(39, 10),
        }])
    );
    // 没有拖动中的图表时，松开交给原有逻辑。
    assert_eq!(
        pointer.route(&mouse(MouseEventKind::Up(MouseButton::Left), 70, 30), None),
        ChartRoute::PassThrough(Vec::new())
    );
}

#[test]
fn focused_chart_takes_arrow_keys_and_escape_releases_focus() {
    let mut pointer = ChartPointer::default();
    let key = |code| KeyEvent {
        code,
        modifiers: KeyModifiers::NONE,
        kind: KeyEventKind::Press,
        state: KeyEventState::NONE,
    };
    assert_eq!(pointer.route_key(&key(KeyCode::Left)), None, "no focus");
    pointer.focused = Some(("directory".into(), 7));
    assert!(matches!(
        pointer.route_key(&key(KeyCode::Left)),
        Some(ChartCommand::Input {
            input: ChartInput::Key(ChartKey::Left),
            ..
        })
    ));
    assert_eq!(pointer.route_key(&key(KeyCode::Char('x'))), None);
    assert!(matches!(
        pointer.route_key(&key(KeyCode::Esc)),
        Some(ChartCommand::Input {
            input: ChartInput::Key(ChartKey::Escape),
            ..
        })
    ));
    assert_eq!(pointer.focused, None);
}

#[test]
fn wheel_zoom_reacts_only_when_spec_enables_it() {
    let zoomable = r#"{"type":"line","interaction":{"sliderWheel":true},
      "data":[{"x":1,"y":1},{"x":2,"y":3},{"x":3,"y":2},{"x":4,"y":5}],
      "encode":{"x":"x","y":"y"},"animate":false}"#;
    let mut blocks = ChartBlocks::default();
    let markdown = doc(&[zoomable, BAR]);
    let ids = ready(&mut blocks, &markdown);
    let mut cache = termframe::markdown::MarkdownCache::default();
    draw_preview(
        &mut blocks,
        &mut cache,
        &markdown,
        TuiRect::new(0, 0, 60, 60),
        &mut 0,
    );
    let (reacted, changed) = blocks.handle_input(ids[0], ChartInput::Wheel(30, 8, 1));
    assert!(reacted && changed, "sliderWheel zooms");
    let (reacted, _) = blocks.handle_input(ids[1], ChartInput::Wheel(30, 5, 1));
    assert!(
        !reacted,
        "plain chart ignores the wheel so the preview scrolls"
    );
}

#[test]
fn legend_click_filters_series() {
    let mut blocks = ChartBlocks::default();
    let markdown = doc(&[BAR]);
    let ids = ready(&mut blocks, &markdown);
    let mut cache = termframe::markdown::MarkdownCache::default();
    draw_preview(
        &mut blocks,
        &mut cache,
        &markdown,
        TuiRect::new(0, 0, 60, 40),
        &mut 0,
    );
    let entry = &blocks.blocks.entries[&ids[0]];
    let ChartBody::Ready(chart) = &entry.body else {
        panic!("ready");
    };
    // 在画布里找到图例项 "b"（■ b）。
    let raster = chart.raster();
    let mut legend = None;
    for y in 0..raster.height() {
        let row = raster.row_text(y);
        if let Some(index) = row.find("■ b") {
            legend = Some((row[..index].chars().count() as u16 + 2, y));
            break;
        }
    }
    let (x, y) = legend.expect("legend rendered");
    let (reacted, changed) = blocks.handle_input(ids[0], ChartInput::Click(x, y));
    assert!(reacted && changed);
    assert!(!blocks.blocks.entries[&ids[0]].state.hidden.is_empty());
}

/// 临时目录里的文档：一个 `file=` 块（spec 读 CSV，相对 spec 文件）和一个内联 spec + fetch CSV 的块。
fn file_reference_fixture(name: &str) -> (std::path::PathBuf, String) {
    let dir = std::env::temp_dir().join(format!("gsdv-tui-chartref-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("charts")).unwrap();
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(
        dir.join("charts/bar.json"),
        r#"{"type": "interval", "title": "From file", "height": 128,
            "data": {"type": "fetch", "value": "../data/v.csv"}, "encode": {"x": "g", "y": "v"}}"#,
    )
    .unwrap();
    std::fs::write(dir.join("data/v.csv"), "g,v\na,3\nb,5\n").unwrap();
    let markdown = "# Doc\n\n```chart file=charts/bar.json\n```\n\n```chart\n{\"type\": \"line\", \"title\": \"Inline fetch\", \"data\": {\"type\": \"fetch\", \"value\": \"data/v.csv\"}, \"encode\": {\"x\": \"g\", \"y\": \"v\"}}\n```\n\n```chart file=charts/missing.json\n```\n"
        .to_string();
    (dir, markdown)
}

/// 同 [`ready`]，但按 Markdown 文件解析外部引用，返回登记的依赖。
fn ready_with_origin(
    blocks: &mut ChartBlocks,
    markdown: &str,
    origin: &termchart::source::Origin,
) -> Vec<(u64, Vec<termchart::source::Dep>)> {
    blocks.sync(markdown);
    let mut deps = Vec::new();
    for request in blocks.take_build_requests() {
        let (result, meta) = request.build(Some(origin), "#0b1016");
        blocks.apply_built_meta(request.id, result, &meta);
        deps.push((request.id, meta.deps));
    }
    for entry in blocks.blocks.entries.values_mut() {
        entry.enter_pending = false;
    }
    deps
}

#[test]
fn file_and_fetch_references_render_with_spec_size_and_inline_errors() {
    let (dir, markdown) = file_reference_fixture("render");
    let origin = termchart::source::Origin {
        file: dir.join("doc.md"),
        workspace: None,
    };
    let mut blocks = ChartBlocks::default();
    ready_with_origin(&mut blocks, &markdown, &origin);
    let ids = blocks.blocks.order.clone();
    assert_eq!(ids.len(), 3);
    assert!(blocks.blocks.entries[&ids[0]].chart().is_some());
    assert!(blocks.blocks.entries[&ids[1]].chart().is_some());
    // 文件里的 height（128px = 8 行）决定块高度，块内容是空的。
    let renderer = TuiChartRenderer {
        workbench: "directory",
        charts: &mut blocks,
        viewport_rows: 40,
        focused: None,
        hovered: None,
        hit_regions: &mut Vec::new(),
        now: Instant::now(),
    };
    assert_eq!(renderer.content_rows(ids[0], "", 60), 8);
    let mut cache = termframe::markdown::MarkdownCache::default();
    let mut scroll = 0;
    let (lines, _) = draw_preview(
        &mut blocks,
        &mut cache,
        &markdown,
        TuiRect {
            x: 0,
            y: 0,
            width: 60,
            height: 80,
        },
        &mut scroll,
    );
    let text: Vec<String> = lines.iter().map(plain).collect();
    let joined = text.join("\n");
    assert!(!joined.contains("charts/bar.json"), "no header: {joined}");
    assert!(
        joined.contains("chart error · charts/missing.json"),
        "{joined}"
    );
    assert!(joined.contains("From file"), "{joined}");
    assert!(joined.contains("Inline fetch"), "{joined}");
    assert!(
        joined.contains("charts/missing.json: file not found"),
        "{joined}"
    );
}

#[test]
fn changed_data_file_rebuilds_block_with_update_animation() {
    let (dir, markdown) = file_reference_fixture("reload");
    let origin = termchart::source::Origin {
        file: dir.join("doc.md"),
        workspace: None,
    };
    let mut blocks = ChartBlocks::default();
    let deps = ready_with_origin(&mut blocks, &markdown, &origin);
    let (id, file_deps) = deps[0].clone();
    assert_eq!(file_deps.len(), 2, "spec file + data file");
    assert!(!termchart::source::deps_changed(&file_deps));
    let now = Instant::now() + Duration::from_secs(5);
    if let ChartBody::Ready(chart) = &mut blocks.blocks.entries.get_mut(&id).unwrap().body {
        chart.render(40, 10, &ChartState::default(), now);
    }
    std::fs::write(dir.join("data/v.csv"), "g,v\na,9\nb,1\n").unwrap();
    assert!(termchart::source::deps_changed(&file_deps));
    assert!(blocks.files_changed(id));
    assert!(
        blocks.blocks.entries[&id].updating,
        "old chart stays until rebuilt"
    );
    let requests = blocks.take_build_requests();
    assert_eq!(requests.len(), 1);
    let (result, meta) = requests[0].build(Some(&origin), "#0b1016");
    blocks.apply_built_meta(id, result, &meta);
    let ChartBody::Ready(chart) = &mut blocks.blocks.entries.get_mut(&id).unwrap().body else {
        panic!("chart ready");
    };
    chart.render(40, 10, &ChartState::default(), now);
    assert!(
        chart.next_frame(now).is_some(),
        "file change morphs like an edit"
    );
    assert!(!blocks.files_changed(12345), "unknown block");
}
