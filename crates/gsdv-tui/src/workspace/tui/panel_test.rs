use super::*;
use crate::workspace::panel::model::WorkspacePanels;
use crate::workspace::panel::protocol::parse_event;
use crossterm::event::{KeyEventKind, KeyEventState, KeyModifiers};
use serde_json::json;
use std::path::Path;

fn panels_with(events: &[serde_json::Value]) -> WorkspacePanels {
    let mut panels = WorkspacePanels::default();
    for event in events {
        panels.apply(
            parse_event(event).unwrap(),
            "p",
            Some(Path::new("/")),
            Instant::now(),
        );
    }
    panels
}

/// 帧里一行的可见文字（overlay 去掉 ANSI，按列合成）。
fn row_text(lines: &[RenderLine], y: usize) -> String {
    let line = &lines[y];
    let mut cells = line.base_text().chars().collect::<Vec<_>>();
    for overlay in &line.overlays {
        let plain = termframe::text::ansi_plain_columns(overlay.text.as_ref());
        // ansi_plain_columns 给宽字符的第二列补了空格：按显示宽度跳过。
        let mut x = usize::from(overlay.x);
        let mut chars = plain.chars();
        while let Some(ch) = chars.next() {
            let width = UnicodeWidthChar::width(ch).unwrap_or(1).max(1);
            if cells.len() < x + width {
                cells.resize(x + width, ' ');
            }
            cells[x] = ch;
            if width == 2 {
                cells[x + 1] = '\0';
                chars.next();
            }
            x += width;
        }
    }
    cells.into_iter().filter(|ch| *ch != '\0').collect()
}

fn render(panels: &WorkspacePanels, view: &mut PanelView, size: (u16, u16)) -> Vec<String> {
    let mut frame = termframe::Frame::new(size);
    let area = TuiRect::new(0, 0, size.0, size.1);
    let place = placement(panels.visible().unwrap(), area, size, REST_MIN);
    let mut hits = Vec::new();
    let images = local_image::LocalImageStore::default();
    let mut lines = frame.lines().to_vec();
    draw_panel(
        view,
        &mut lines,
        panels,
        "/ws",
        place,
        false,
        &images,
        &mut hits,
        AppLanguage::English,
        Instant::now(),
    );
    let _ = &mut frame;
    (0..usize::from(size.1))
        .map(|y| row_text(&lines, y))
        .collect()
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent {
        code,
        modifiers: KeyModifiers::NONE,
        kind: KeyEventKind::Press,
        state: KeyEventState::NONE,
    }
}

#[test]
fn placement_splits_right_bottom_and_centers_modal() {
    let area = TuiRect::new(10, 0, 150, 40);
    let mut panels = panels_with(&[json!({"op": "layout", "layout": "right"})]);
    let right = placement(panels.visible().unwrap(), area, (160, 41), REST_MIN);
    assert_eq!(right.kind, PlacementKind::Right);
    assert_eq!(right.rest.width + 1 + right.rect.width, area.width);
    assert_eq!(right.splitter.unwrap().x, right.rect.x - 1);
    panels.set_user_layout("p", PanelLayout::Bottom);
    let bottom = placement(panels.visible().unwrap(), area, (160, 41), REST_MIN);
    assert_eq!(bottom.rest.height + 1 + bottom.rect.height, area.height);
    panels.set_user_layout("p", PanelLayout::Modal);
    let modal = placement(panels.visible().unwrap(), area, (160, 41), REST_MIN);
    assert_eq!(modal.rest, area, "modal leaves panes untouched");
    assert!(modal.rect.x > 0 && modal.rect.y > 0);
}

#[test]
fn auto_layout_picks_right_on_wide_and_bottom_on_narrow() {
    assert_eq!(
        resolve_kind(PanelLayout::Auto, TuiRect::new(0, 0, 160, 40)),
        PlacementKind::Right
    );
    assert_eq!(
        resolve_kind(PanelLayout::Auto, TuiRect::new(0, 0, 80, 40)),
        PlacementKind::Bottom
    );
}

#[test]
fn user_split_fraction_sizes_the_panel() {
    let mut panels = panels_with(&[json!({"op": "layout", "layout": "right"})]);
    panels.set_user_split("p", 0.25);
    let place = placement(
        panels.visible().unwrap(),
        TuiRect::new(0, 0, 200, 40),
        (200, 41),
        REST_MIN,
    );
    assert_eq!(place.rect.width, 50);
}

#[test]
fn hidden_panel_gives_panes_the_whole_area() {
    let mut panels = panels_with(&[json!({"op": "layout", "layout": "right"})]);
    let area = TuiRect::new(0, 0, 150, 40);
    assert_ne!(split_area(Some(&panels), area, (150, 41), REST_MIN), area);
    panels.set_hidden("p", true);
    assert_eq!(split_area(Some(&panels), area, (150, 41), REST_MIN), area);
}

#[test]
fn panel_renders_tabs_status_and_blocks() {
    let panels = panels_with(&[
        json!({"op": "layout", "panel": "other", "title": "Other"}),
        json!({"op": "layout", "title": "Bench", "layout": "right", "blocks": [
            {"id": "s", "type": "stat", "label": "吞吐", "value": "940 MB/s", "tone": "good"},
            {"id": "p", "type": "progress", "value": 0.5, "label": "50 / 100"},
            {"id": "plan", "type": "steps", "items": [
                {"text": "build", "state": "done"}, {"text": "bench", "state": "doing"}]},
            {"id": "t", "type": "table", "columns": ["name", "ms"], "rows": [["a", 3]]},
            {"id": "log", "type": "log", "text": "line one\n\u{1b}[31mred\u{1b}[0m"}
        ]}),
        json!({"op": "status", "state": "ok", "text": "exit 0"}),
    ]);
    let mut view = PanelView::default();
    let screen = render(&panels, &mut view, (100, 40)).join("\n");
    for needle in [
        "Bench",
        "Other",
        "[×]",
        "done · exit 0",
        "吞吐",
        "940 MB/s",
        "50 / 100",
        "50%",
        "✓ build",
        "◐ bench",
        "name",
        "line one",
        "red",
    ] {
        assert!(screen.contains(needle), "missing {needle:?} in\n{screen}");
    }
    assert!(!screen.contains("[31m"), "ANSI is rendered, not printed");
    assert!(
        view.hits
            .iter()
            .any(|(_, hit)| *hit == PanelHit::Tab("other".into()))
    );
}

#[test]
fn long_content_is_clipped_to_the_panel_and_scrolls() {
    let lines = (0..60).map(|i| format!("row-{i:02}")).collect::<Vec<_>>();
    let panels = panels_with(&[json!({"op": "layout", "layout": "modal", "blocks": [
        {"id": "plan", "type": "steps", "items": lines.iter().map(|t| json!({"text": t})).collect::<Vec<_>>()}
    ]})]);
    let mut view = PanelView::default();
    let screen = render(&panels, &mut view, (80, 24));
    let joined = screen.join("\n");
    assert!(joined.contains("row-00"));
    assert!(
        !joined.contains("row-59"),
        "content beyond the modal is clipped"
    );
    let (place, _) = view.drawn.clone().unwrap();
    for (y, line) in screen.iter().enumerate() {
        if line.contains("row-") {
            assert!(y as u16 > place.rect.y && (y as u16) < place.rect.y + place.rect.height - 1);
        }
    }
    assert!(view.scroll_by("p", 1000));
    let joined = render(&panels, &mut view, (80, 24)).join("\n");
    assert!(joined.contains("row-59") && !joined.contains("row-00"));
}

#[test]
fn modal_keys_hide_cycle_close_and_scroll() {
    let panels = panels_with(&[json!({"op": "layout", "layout": "modal"})]);
    let panel = panels.visible();
    let modal = Some(PlacementKind::Modal);
    assert!(matches!(
        panel_key(&key(KeyCode::Esc), panel, modal, 10),
        Some(PanelKey::Ui(PanelUiCommand::Hide(ref id))) if id == "p"
    ));
    assert!(matches!(
        panel_key(&key(KeyCode::Char('x')), panel, modal, 10),
        Some(PanelKey::Ui(PanelUiCommand::Close(_)))
    ));
    assert!(matches!(
        panel_key(&key(KeyCode::PageDown), panel, modal, 10),
        Some(PanelKey::Scroll(9))
    ));
    assert!(matches!(
        panel_key(&key(KeyCode::Char('a')), panel, modal, 10),
        Some(PanelKey::Consumed)
    ));
}

#[test]
fn split_panels_leave_typing_to_the_agent_but_take_function_keys() {
    let panels = panels_with(&[json!({"op": "layout", "layout": "right"})]);
    let panel = panels.visible();
    let right = Some(PlacementKind::Right);
    assert!(panel_key(&key(KeyCode::Char('a')), panel, right, 10).is_none());
    assert!(panel_key(&key(KeyCode::Esc), panel, right, 10).is_none());
    assert!(matches!(
        panel_key(&key(KeyCode::F(4)), panel, right, 10),
        Some(PanelKey::Ui(PanelUiCommand::SetLayout {
            layout: PanelLayout::Bottom,
            ..
        }))
    ));
    assert!(matches!(
        panel_key(&key(KeyCode::F(3)), panel, right, 10),
        Some(PanelKey::Ui(PanelUiCommand::Hide(_)))
    ));
    assert!(panel_key(&key(KeyCode::F(3)), None, None, 10).is_none());
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

#[test]
fn mouse_routes_tabs_close_layout_and_splitter_drag() {
    let panels = panels_with(&[
        json!({"op": "layout", "panel": "a", "title": "A", "layout": "right"}),
        json!({"op": "layout", "panel": "b", "title": "B", "layout": "right"}),
    ]);
    let mut view = PanelView::default();
    render(&panels, &mut view, (120, 30));
    let find = |view: &PanelView, wanted: &PanelHit| {
        view.hits
            .iter()
            .find(|(_, hit)| hit == wanted)
            .map(|(rect, _)| *rect)
            .unwrap()
    };
    let tab = find(&view, &PanelHit::Tab("a".into()));
    let mut commands = Vec::new();
    let (consumed, _) = view.handle_mouse(
        &mouse(MouseEventKind::Down(MouseButton::Left), tab.x, tab.y),
        &mut commands,
    );
    assert!(consumed);
    assert_eq!(commands, vec![PanelUiCommand::Select("a".into())]);
    commands.clear();
    let close = find(&view, &PanelHit::Close("b".into()));
    view.handle_mouse(
        &mouse(MouseEventKind::Down(MouseButton::Left), close.x, close.y),
        &mut commands,
    );
    assert_eq!(commands, vec![PanelUiCommand::Close("b".into())]);
    commands.clear();
    let splitter = find(&view, &PanelHit::Splitter);
    view.handle_mouse(
        &mouse(MouseEventKind::Down(MouseButton::Left), splitter.x, 5),
        &mut commands,
    );
    view.handle_mouse(
        &mouse(MouseEventKind::Drag(MouseButton::Left), 60, 5),
        &mut commands,
    );
    assert!(matches!(
        commands.as_slice(),
        [PanelUiCommand::SetSplit { fraction, .. }] if (*fraction - 59.0 / 120.0).abs() < 0.01
    ));
    // 面板外的点击不消费。
    let (consumed, _) = view.handle_mouse(
        &mouse(MouseEventKind::Down(MouseButton::Left), 1, 1),
        &mut Vec::new(),
    );
    assert!(!consumed);
}

#[test]
fn sanitize_ansi_keeps_sgr_drops_other_sequences_and_clips_width() {
    let out = sanitize_ansi("\u{1b}[31mred\u{1b}]0;title\u{7}\u{1b}[2Kabcdef", 5, "");
    assert_eq!(termframe::text::ansi_plain_columns(&out), "redab");
    assert!(out.contains("\u{1b}[31m"));
    assert!(!out.contains("2K"));
}

fn sync_view(
    view: &mut PanelView,
    rev: u64,
    panels: &WorkspacePanels,
) -> (bool, Vec<PanelChartRequest>) {
    let mut requests = Vec::new();
    let mut builds = Vec::new();
    let dirty = view.sync(
        rev,
        "/ws",
        panels.visible(),
        Instant::now(),
        &mut requests,
        &mut builds,
    );
    (dirty, builds)
}

fn apply_event(panels: &mut WorkspacePanels, event: serde_json::Value) {
    panels.apply(parse_event(&event).unwrap(), "p", None, Instant::now());
}

#[test]
fn streaming_chart_requests_one_build_then_pushes_rows() {
    let mut panels = panels_with(&[json!({"op": "layout", "blocks": [
        {"id": "c", "type": "chart", "window": 50,
         "spec": {"type": "line", "encode": {"x": "t", "y": "v"}}, "data": [{"t": 0, "v": 1}]}
    ]})]);
    let mut view = PanelView::default();
    let (_, mut builds) = sync_view(&mut view, 1, &panels);
    assert_eq!(builds.len(), 1);
    let (key, id, input) = builds.pop().unwrap();
    assert!(input.source().contains("\"data\""));
    let chart = crate::workspace::panel::sync::build_panel_chart(&input, None);
    view.apply_built(&key, id, chart, Instant::now());
    apply_event(
        &mut panels,
        json!({"op": "append", "id": "c", "rows": [{"t": 1, "v": 2}, {"t": 2, "v": 3}]}),
    );
    let (dirty, builds) = sync_view(&mut view, 2, &panels);
    assert!(dirty);
    assert!(builds.is_empty(), "appends stream without a rebuild");
    let entry = view.charts.get(&key).unwrap();
    assert_eq!(entry.seen_total, 3);
}

#[test]
fn unchanged_rev_skips_block_sync() {
    let panels = panels_with(&[json!({"op": "layout", "blocks": [
        {"id": "c", "type": "chart", "spec": {"type": "line", "encode": {"x": "t", "y": "v"}}},
        {"id": "m", "type": "md", "text": "# hi"}
    ]})]);
    let mut view = PanelView::default();
    let (dirty, builds) = sync_view(&mut view, 7, &panels);
    assert!(dirty);
    assert_eq!(builds.len(), 1);
    // 同一 (workspace, rev)：不重新遍历（图表条目被标记为死也不会被删）。
    view.charts
        .values_mut()
        .for_each(|chart| chart.alive = false);
    let (_, builds) = sync_view(&mut view, 7, &panels);
    assert!(builds.is_empty());
    assert!(!view.charts.is_empty());
}

#[test]
fn set_data_morphs_the_existing_chart_with_stable_colors() {
    let mut panels = panels_with(&[json!({"op": "layout", "blocks": [
        {"id": "c", "type": "chart",
         "spec": {"type": "interval", "encode": {"x": "k", "y": "v", "color": "k"}},
         "data": [{"k": "a", "v": 1}, {"k": "b", "v": 2}]}
    ]})]);
    let mut view = PanelView::default();
    let (_, mut builds) = sync_view(&mut view, 1, &panels);
    let (key, id, input) = builds.pop().unwrap();
    view.apply_built(
        &key,
        id,
        crate::workspace::panel::sync::build_panel_chart(&input, None),
        Instant::now(),
    );
    let first = view.charts[&key]
        .chart
        .as_deref()
        .map(|chart| chart as *const termchart::Chart)
        .unwrap();
    apply_event(
        &mut panels,
        json!({"op": "set", "id": "c", "data": [{"k": "b", "v": 5}, {"k": "a", "v": 1}]}),
    );
    let (_, mut builds) = sync_view(&mut view, 2, &panels);
    let (key, id, input) = builds.pop().expect("set data rebuilds");
    view.apply_built(
        &key,
        id,
        crate::workspace::panel::sync::build_panel_chart(&input, None),
        Instant::now(),
    );
    let entry = &view.charts[&key];
    let chart = entry.chart.as_deref().unwrap();
    // 同一个图表对象：换入（update 动画），不是替换。
    assert_eq!(chart as *const termchart::Chart, first);
    assert!(entry.error.is_none());
}

#[test]
fn chart_update_animation_keeps_requesting_frames_while_drawn() {
    let mut panels = panels_with(&[json!({"op": "layout", "blocks": [
        {"id": "c", "type": "chart",
         "spec": {"type": "interval", "encode": {"x": "k", "y": "v"}},
         "data": [{"k": "a", "v": 1}, {"k": "b", "v": 0}]},
        {"id": "m", "type": "md", "text": "```chart\n{\"type\":\"interval\",\"data\":[{\"k\":\"a\",\"v\":1}],\"encode\":{\"x\":\"k\",\"y\":\"v\"}}\n```\n"}
    ]})]);
    let mut view = PanelView::default();
    let build_all = |view: &mut PanelView, rev: u64, panels: &WorkspacePanels| {
        let mut requests = Vec::new();
        let mut builds = Vec::new();
        view.sync(
            rev,
            "/ws",
            panels.visible(),
            Instant::now(),
            &mut requests,
            &mut builds,
        );
        for (key, id, input) in builds {
            let chart = crate::workspace::panel::sync::build_panel_chart(&input, None);
            view.apply_built(&key, id, chart, Instant::now());
        }
        for (key, request) in requests {
            let chart = crate::workspace::chart_block::build_chart(&request.source, None);
            view.apply_built(&key, request.id, chart, Instant::now());
        }
    };
    build_all(&mut view, 1, &panels);
    apply_event(
        &mut panels,
        json!({"op": "set", "id": "c", "data": [{"k": "a", "v": 1}, {"k": "b", "v": 5}]}),
    );
    build_all(&mut view, 2, &panels);
    view.begin_frame();
    assert!(!view.animating(), "nothing drawn yet");
    render(&panels, &mut view, (80, 40));
    assert!(
        view.animating(),
        "a drawn chart in the middle of its update animation needs the next frame"
    );
    view.begin_frame();
    assert!(!view.animating(), "hidden charts do not keep the loop busy");
}

#[test]
fn idless_blocks_use_tree_path_keys() {
    let panels = panels_with(&[json!({"op": "layout", "blocks": [
        {"type": "row", "children": [
            {"type": "chart", "spec": {"type": "line", "encode": {"x": "t", "y": "v"}}}]}
    ]})]);
    let mut view = PanelView::default();
    let (_, builds) = sync_view(&mut view, 1, &panels);
    let (key, _, _) = &builds[0];
    assert!(key.ends_with("\u{1f}p\u{1f}#0.0"), "{key:?}");
    // 与 GUI 的 key 一致。
    let panel = panels.visible().unwrap();
    let child = &panel.blocks[0].children[0];
    assert_eq!(
        *key,
        gsdv_core::panel::sync::block_key(&format!("{PANEL_CHART_PREFIX}/ws"), "p", child, "0.0")
    );
}

#[test]
fn stat_delta_is_coloured_by_tone_not_sign() {
    assert_eq!(stat_delta_color(Tone::Good, (1, 1, 1)), GOOD);
    assert_eq!(stat_delta_color(Tone::Bad, (1, 1, 1)), BAD);
    assert_eq!(stat_delta_color(Tone::Neutral, (1, 1, 1)), (1, 1, 1));
}

#[test]
fn indeterminate_progress_clock_advances() {
    let start = Instant::now();
    let later = start + Duration::from_millis(500);
    assert!(progress_clock(later) > progress_clock(start));
}

#[test]
fn md_blocks_render_mermaid_diagrams_through_the_shared_renderer() {
    let md = "```mermaid\nsequenceDiagram\n  participant C as Client\n  participant S as Server\n  C->>S: hello\n  S-->>C: welcome\n```\n\n| step | ms |\n|---|---|\n| hello | 3 |\n";
    let panels = panels_with(&[json!({"op": "layout", "blocks": [
        {"id": "m", "type": "md", "text": md}
    ]})]);
    let mut view = PanelView::default();
    sync_view(&mut view, 1, &panels);
    let requests = std::mem::take(&mut view.diagram_requests);
    assert_eq!(requests.len(), 1, "one background build for the diagram");
    let (key, request, _) = &requests[0];
    assert!(view.apply_diagram_built(
        key,
        request.id,
        super::super::diagram::build_lang(
            crate::workspace::diagram::DiagramLang::Mermaid,
            &request.source,
            &g6::Overrides::default(),
        )
    ));
    let screen = render(&panels, &mut view, (120, 40)).join("\n");
    for needle in ["Client", "Server", "hello", "welcome", "step"] {
        assert!(screen.contains(needle), "{needle} missing:\n{screen}");
    }
    assert!(
        !screen.contains("sequenceDiagram"),
        "rendered, not shown as code"
    );
}

/// 测试辅助：在当前线程完成面板 md 块图的后台构建（含过渡）。示例：`set` 改了块文本后 -> 过渡开始。
fn finish_diagrams(view: &mut PanelView) {
    for (key, request, _) in std::mem::take(&mut view.diagram_requests) {
        let id = request.id;
        let (result, _) = super::super::diagram::build_diagram_resolved(request, None);
        view.apply_diagram_built(&key, id, result);
    }
}

#[test]
fn md_block_diagram_updates_transition_and_hidden_panels_stay_idle() {
    let before = "```mermaid\nflowchart LR\n  a[Client] --> b[API]\n```\n";
    let after = "```mermaid\nflowchart LR\n  a[Client] --> b[API] --> c[Cache]\n```\n";
    let mut panels = panels_with(&[json!({"op": "layout", "blocks": [
        {"id": "m", "type": "md", "text": before}
    ]})]);
    let mut view = PanelView::default();
    sync_view(&mut view, 1, &panels);
    finish_diagrams(&mut view);
    view.begin_frame();
    render(&panels, &mut view, (120, 40));
    assert!(!view.animating(), "static mermaid: no extra frames");
    assert_eq!(view.next_frame(Instant::now()), None);
    // 面板内容被更新：同一块（第 1 个 mermaid 块）从当前画面过渡到新图。
    apply_event(&mut panels, json!({"op": "set", "id": "m", "text": after}));
    sync_view(&mut view, 2, &panels);
    assert!(
        view.diagram_requests
            .iter()
            .all(|(_, request, _)| request.morph.is_some()),
        "the drawn block sends its current frame"
    );
    finish_diagrams(&mut view);
    view.begin_frame();
    render(&panels, &mut view, (120, 40));
    assert!(
        view.animating(),
        "a drawn diagram mid-transition needs frames"
    );
    assert!(view.next_frame(Instant::now()).is_some());
    // 面板收起（下一帧没画）：不唤醒。
    view.begin_frame();
    assert!(!view.animating());
    assert_eq!(view.next_frame(Instant::now()), None);
}
