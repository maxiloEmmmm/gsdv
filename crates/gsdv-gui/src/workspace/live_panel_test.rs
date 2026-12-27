use super::*;
use crate::workspace::local_image::{LocalImageStore, LocalImageTextures};
use crate::workspace::panel::protocol::parse_event;
use serde_json::{Value, json};
use std::path::Path;

fn rect(width: f32, height: f32) -> Rect {
    Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(width, height))
}

fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))
}

fn apply(panels: &mut WorkspacePanels, value: Value) {
    let event = parse_event(&value).expect("valid event");
    let _ = panels.apply(event, "p", Some(Path::new("/base")), Instant::now());
}

fn key_input(key: egui::Key, modifiers: egui::Modifiers) -> egui::InputState {
    let mut input = egui::InputState::default();
    input.modifiers = modifiers;
    input.events.push(egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    });
    input
}

fn context(kind: PlacementKind, hidden: bool) -> LivePanelKeyContext {
    LivePanelKeyContext {
        id: "p".into(),
        hidden,
        kind,
        diagram_focused: false,
    }
}

#[test]
fn right_placement_splits_area_with_default_fraction_and_splitter() {
    let area = rect(1200.0, 800.0);
    let placed = placement(PanelLayout::Right, None, area, screen(), REST_MIN);
    assert_eq!(placed.kind, PlacementKind::Right);
    assert_eq!(placed.rect.width(), (1200.0 * DEFAULT_SPLIT).round());
    let splitter = placed.splitter.unwrap();
    assert_eq!(splitter.width(), SPLITTER);
    assert_eq!(placed.rest.right(), splitter.left());
    assert_eq!(splitter.right(), placed.rect.left());
    assert_eq!(placed.rect.right(), area.right());
    assert_eq!(placed.rest.height(), area.height());
}

#[test]
fn bottom_placement_uses_user_split_and_clamps_extremes() {
    let area = rect(800.0, 900.0);
    let placed = placement(PanelLayout::Bottom, Some(0.5), area, screen(), REST_MIN);
    assert_eq!(placed.kind, PlacementKind::Bottom);
    assert_eq!(placed.rect.height(), 450.0);
    assert_eq!(placed.rect.bottom(), area.bottom());
    // 比例超出范围被夹住，工作区至少留 REST_MIN.y。
    let placed = placement(PanelLayout::Bottom, Some(5.0), area, screen(), REST_MIN);
    assert!(placed.rest.height() >= REST_MIN.y);
}

#[test]
fn auto_layout_is_right_on_wide_and_bottom_on_narrow_areas() {
    assert_eq!(
        placement(
            PanelLayout::Auto,
            None,
            rect(1200.0, 800.0),
            screen(),
            REST_MIN
        )
        .kind,
        PlacementKind::Right
    );
    assert_eq!(
        placement(
            PanelLayout::Auto,
            None,
            rect(700.0, 800.0),
            screen(),
            REST_MIN
        )
        .kind,
        PlacementKind::Bottom
    );
}

#[test]
fn split_placements_degrade_when_area_is_too_small() {
    assert_eq!(
        placement(
            PanelLayout::Right,
            None,
            rect(400.0, 800.0),
            screen(),
            REST_MIN
        )
        .kind,
        PlacementKind::Bottom
    );
    assert_eq!(
        placement(
            PanelLayout::Bottom,
            None,
            rect(800.0, 200.0),
            screen(),
            REST_MIN
        )
        .kind,
        PlacementKind::Modal
    );
}

#[test]
fn modal_placement_is_centered_on_screen_and_keeps_full_area() {
    let area = rect(1200.0, 800.0);
    let placed = placement(PanelLayout::Modal, Some(0.3), area, screen(), REST_MIN);
    assert_eq!(placed.kind, PlacementKind::Modal);
    assert_eq!(placed.rect.center(), screen().center());
    assert_eq!(placed.rest, area);
    assert!(placed.splitter.is_none());
}

#[test]
fn splitter_drag_maps_pointer_to_clamped_fraction() {
    let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0));
    let fraction = split_fraction(
        PlacementKind::Right,
        area,
        Pos2::new(600.0 - SPLITTER * 0.5, 10.0),
    )
    .unwrap();
    assert!((fraction - 0.4).abs() < 1e-4);
    assert_eq!(
        split_fraction(PlacementKind::Right, area, Pos2::new(0.0, 10.0)),
        Some(0.85)
    );
    assert_eq!(
        split_fraction(PlacementKind::Bottom, area, Pos2::new(0.0, 600.0)),
        Some(0.15)
    );
    assert_eq!(split_fraction(PlacementKind::Modal, area, Pos2::ZERO), None);
    // 拖动结果再摆放：面板宽度跟随指针。
    let placed = placement(PanelLayout::Right, Some(fraction), area, area, REST_MIN);
    assert!((placed.rect.left() - 600.0).abs() <= 1.0);
}

#[test]
fn layout_cycle_goes_right_bottom_modal() {
    assert_eq!(next_layout(PlacementKind::Right), PanelLayout::Bottom);
    assert_eq!(next_layout(PlacementKind::Bottom), PanelLayout::Modal);
    assert_eq!(next_layout(PlacementKind::Modal), PanelLayout::Right);
}

#[test]
fn function_keys_hide_show_cycle_layout_and_tabs() {
    let none = egui::Modifiers::NONE;
    let panel = context(PlacementKind::Right, false);
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::F3, none), &panel),
        Some(LivePanelKey::Command(PanelUiCommand::Hide("p".into())))
    );
    assert_eq!(
        read_live_panel_key(
            &key_input(egui::Key::F3, none),
            &context(PlacementKind::Right, true)
        ),
        Some(LivePanelKey::Command(PanelUiCommand::Show))
    );
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::F4, none), &panel),
        Some(LivePanelKey::Command(PanelUiCommand::SetLayout {
            id: "p".into(),
            layout: PanelLayout::Bottom
        }))
    );
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::F6, none), &panel),
        Some(LivePanelKey::Command(PanelUiCommand::Cycle {
            forward: true
        }))
    );
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::F6, egui::Modifiers::SHIFT), &panel),
        Some(LivePanelKey::Command(PanelUiCommand::Cycle {
            forward: false
        }))
    );
    // 带 Cmd / Ctrl 的组合键不归面板。
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::F3, egui::Modifiers::COMMAND), &panel),
        None
    );
}

#[test]
fn split_panel_leaves_escape_and_typing_to_the_workspace() {
    let none = egui::Modifiers::NONE;
    let panel = context(PlacementKind::Bottom, false);
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::Escape, none), &panel),
        None
    );
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::A, none), &panel),
        None
    );
}

#[test]
fn modal_panel_escape_hides_and_swallows_typing() {
    let none = egui::Modifiers::NONE;
    let modal = context(PlacementKind::Modal, false);
    assert!(modal.modal_visible());
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::Escape, none), &modal),
        Some(LivePanelKey::Command(PanelUiCommand::Hide("p".into())))
    );
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::Tab, egui::Modifiers::SHIFT), &modal),
        Some(LivePanelKey::Command(PanelUiCommand::Cycle {
            forward: false
        }))
    );
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::A, none), &modal),
        Some(LivePanelKey::Consumed)
    );
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::X, none), &modal),
        Some(LivePanelKey::Command(PanelUiCommand::Close("p".into())))
    );
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::L, none), &modal),
        Some(LivePanelKey::Command(PanelUiCommand::SetLayout {
            id: "p".into(),
            layout: PanelLayout::Right
        }))
    );
    // 收起后的 modal 不再接管 Esc。
    let hidden = context(PlacementKind::Modal, true);
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::Escape, none), &hidden),
        None
    );
}

#[test]
fn row_children_split_width_by_weights() {
    use crate::workspace::panel::protocol::{ContainerBlock, MdBlock};
    let leaf = |width: Option<u32>| PanelBlock {
        id: None,
        kind: BlockKind::Md(MdBlock::default()),
        children: Vec::new(),
        buffer: BlockBuffer::None,
        file_text: None,
        image_path: None,
        rev: 0,
        width,
        fit: false,
        measure: Default::default(),
    };
    let row = |weights: Vec<f32>, children: Vec<PanelBlock>| PanelBlock {
        kind: BlockKind::Row(ContainerBlock { weights }),
        children,
        ..leaf(None)
    };
    let widths = CANVAS.row_widths(&row(vec![2.0, 1.0], vec![leaf(None), leaf(None)]), 308.0);
    assert_eq!(widths, vec![200.0, 100.0]);
    // 缺省 / 非法权重按 1。
    let three = row(vec![0.0], vec![leaf(None), leaf(None), leaf(None)]);
    assert_eq!(CANVAS.row_widths(&three, 316.0), vec![100.0, 100.0, 100.0]);
    assert!(CANVAS.row_widths(&row(vec![], vec![]), 100.0).is_empty());
    // 声明宽度原样保留，超出视口时画布横向延伸。
    let wide = row(vec![], vec![leaf(Some(480)), leaf(Some(480))]);
    assert_eq!(CANVAS.row_widths(&wide, 300.0), vec![480.0, 480.0]);
    assert_eq!(
        CANVAS.canvas_width(std::slice::from_ref(&wide), 300.0),
        968.0
    );
}

#[test]
fn declared_heights_accept_rows_or_pixels() {
    assert_eq!(block_height_px(Some(10), 220.0), 200.0);
    assert_eq!(block_height_px(Some(1), 220.0), 60.0);
    assert_eq!(block_height_px(Some(160), 220.0), 160.0);
    assert_eq!(block_height_px(None, 220.0), 220.0);
    // chart 块与 TUI 面板同一比例：16px 一行，一行 24pt。
    assert_eq!(chart_block_height(Some(192)), 288.0);
    assert_eq!(chart_block_height(Some(10)), 240.0);
    assert_eq!(chart_block_height(None), 288.0);
}

/// 流式追加：图表显示过一次后，后台任务在 prepare 之后接着构建场景，换入后 UI 线程不再布局。
#[test]
fn streaming_append_builds_the_scene_in_the_background_task() {
    let ctx = egui::Context::default();
    let screen = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, 600.0),
        )),
        ..Default::default()
    };
    ctx.run_ui(screen.clone(), |_| {}).textures_delta.clear();
    let mut panels = chart_panels();
    let mut view = LivePanelView::default();
    let mut requests = Vec::new();
    view.sync(1, SCOPE, panels.visible(), &mut requests);
    build(&mut view, requests);
    let key = format!("{SCOPE}\u{1f}p\u{1f}tput");
    let state = termchart::ChartState::default();
    let show = |view: &mut LivePanelView| {
        let mut build = None;
        let mut out = ctx.run_ui(screen.clone(), |ui| {
            let chart = view.chart_mut(&key).unwrap();
            chart.set_sync_budget(std::time::Duration::MAX);
            build = chart.show_scene(ui, egui::vec2(400.0, 240.0), &state).build;
        });
        out.textures_delta.clear();
        build
    };
    assert!(
        show(&mut view).is_none(),
        "small chart builds in the same frame"
    );
    let before = view.chart_mut(&key).unwrap().scene().unwrap().generation;

    apply(
        &mut panels,
        json!({"op": "append", "id": "tput", "rows": [{"t": 2, "v": 3}]}),
    );
    let (_, requests) = sync_requests(&mut view, 2, &panels);
    assert!(is_append(&requests));
    for request in requests {
        assert!(view.apply(request.run_with_fonts("#ffffff", Some(&ctx))));
    }
    let after = view.chart_mut(&key).unwrap().scene().unwrap().generation;
    assert!(after > before, "the append carried a ready scene");
    assert!(show(&mut view).is_none());
    assert_eq!(
        view.chart_mut(&key).unwrap().scene().unwrap().generation,
        after,
        "no UI-thread relayout after the append"
    );
    assert_eq!(
        view.chart_mut(&key).unwrap().plan().unwrap().elements.len(),
        1
    );
}

#[test]
fn ansi_log_keeps_colors_and_drops_other_escapes() {
    let job = ansi_layout_job(
        ["\u{1b}[32mok\u{1b}[0m done", "\u{1b}[2Kplain\r"].into_iter(),
        FontId::monospace(12.0),
        false,
    );
    assert_eq!(job.text, "ok done\nplain");
    let green = Color32::from_rgb(0x16, 0xA3, 0x4A);
    assert_eq!(job.sections[0].format.color, green);
    assert_ne!(job.sections[1].format.color, green);
    let job = ansi_layout_job(
        ["\u{1b}[38;2;1;2;3mrgb"].into_iter(),
        FontId::monospace(12.0),
        true,
    );
    assert_eq!(job.sections[0].format.color, Color32::from_rgb(1, 2, 3));
}

fn chart_panels() -> WorkspacePanels {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "title": "bench", "layout": "right", "blocks": [
            {"id": "tput", "type": "chart", "window": 50,
             "spec": {"type": "line", "encode": {"x": "t", "y": "v"}},
             "data": [{"t": 0, "v": 1}, {"t": 1, "v": 2}]},
        ]}),
    );
    panels
}

/// 模拟后台：执行图表请求（构建 / 追加）并把结果交回视图。返回是否有可见变化。
fn build(view: &mut LivePanelView, requests: Vec<LivePanelRequest>) -> bool {
    let mut changed = false;
    for request in requests {
        if matches!(
            request,
            LivePanelRequest::BuildChart { .. } | LivePanelRequest::AppendChart { .. }
        ) {
            changed |= view.apply(request.run("#ffffff"));
        }
    }
    changed
}

fn append_rows(panels: &mut WorkspacePanels, rows: Value) {
    apply(panels, json!({"op": "append", "id": "tput", "rows": rows}));
}

fn sync_requests(
    view: &mut LivePanelView,
    rev: u64,
    panels: &WorkspacePanels,
) -> (bool, Vec<LivePanelRequest>) {
    let mut requests = Vec::new();
    let changed = view.sync(rev, SCOPE, panels.visible(), &mut requests);
    (changed, requests)
}

fn is_append(requests: &[LivePanelRequest]) -> bool {
    matches!(requests, [LivePanelRequest::AppendChart { .. }])
}

const SCOPE: &str = "/ws";

#[test]
fn streaming_chart_appends_incrementally_without_rebuilding() {
    let mut panels = chart_panels();
    let mut rev = 1;
    let mut view = LivePanelView::default();
    let mut requests = Vec::new();
    view.sync(rev, SCOPE, panels.visible(), &mut requests);
    assert_eq!(requests.len(), 1, "first sight builds in the background");
    build(&mut view, requests);
    let key = format!("{SCOPE}\u{1f}p\u{1f}tput");
    assert!(view.chart_ready(&key));
    assert_eq!(view.chart_pushes(&key), Some(0));

    apply(
        &mut panels,
        json!({"op": "append", "id": "tput", "rows": [{"t": 2, "v": 3}]}),
    );
    rev += 1;
    // 追加不在 UI 线程 push / prepare：只派发后台追加，绘制用的图表保持不变。
    let (changed, requests) = sync_requests(&mut view, rev, &panels);
    assert!(!changed);
    assert!(
        is_append(&requests),
        "append must not rebuild: {requests:?}"
    );
    assert_eq!(view.chart_pushes(&key), Some(0));
    assert_eq!(view.chart_rows(&key), Some(2));
    assert!(build(&mut view, requests), "prepared append is merged");
    assert_eq!(view.chart_pushes(&key), Some(1));
    assert_eq!(view.chart_rows(&key), Some(3));
    // 同一版本再次同步（egui 多 pass / 多次 update）不重复追加。
    let (changed, requests) = sync_requests(&mut view, rev, &panels);
    assert!(!changed && requests.is_empty());
    let (changed, requests) = sync_requests(&mut view, rev, &panels);
    assert!(!changed && requests.is_empty());
    assert_eq!(view.chart_pushes(&key), Some(1));

    // 整体替换（set data）走后台重建。
    apply(
        &mut panels,
        json!({"op": "set", "id": "tput", "data": [{"t": 9, "v": 9}]}),
    );
    rev += 1;
    let (_, requests) = sync_requests(&mut view, rev, &panels);
    assert!(matches!(
        requests.as_slice(),
        [LivePanelRequest::BuildChart { .. }]
    ));
}

#[test]
fn rows_arriving_during_a_background_append_follow_after_it() {
    let mut panels = chart_panels();
    let mut view = LivePanelView::default();
    let (_, requests) = sync_requests(&mut view, 1, &panels);
    build(&mut view, requests);
    let key = format!("{SCOPE}\u{1f}p\u{1f}tput");

    append_rows(&mut panels, json!([{"t": 2, "v": 3}]));
    let (_, first) = sync_requests(&mut view, 2, &panels);
    assert!(is_append(&first));
    // 第一次追加还在后台：新行先等着，不并发派发第二个。
    append_rows(&mut panels, json!([{"t": 3, "v": 4}, {"t": 4, "v": 5}]));
    let (_, waiting) = sync_requests(&mut view, 3, &panels);
    assert!(waiting.is_empty());
    assert!(build(&mut view, first));
    assert_eq!(view.chart_rows(&key), Some(3));
    // 结果合并后，即使面板版本没再变，下一次同步也补上期间到达的行。
    let (_, second) = sync_requests(&mut view, 3, &panels);
    assert!(is_append(&second));
    assert!(build(&mut view, second));
    assert_eq!(view.chart_rows(&key), Some(5));
    assert_eq!(view.chart_pushes(&key), Some(2));
    let (_, none) = sync_requests(&mut view, 3, &panels);
    assert!(none.is_empty());
}

#[test]
fn stale_chart_append_results_are_dropped() {
    let mut panels = chart_panels();
    let mut view = LivePanelView::default();
    let (_, requests) = sync_requests(&mut view, 1, &panels);
    build(&mut view, requests);
    let key = format!("{SCOPE}\u{1f}p\u{1f}tput");

    append_rows(&mut panels, json!([{"t": 2, "v": 3}]));
    let (_, append) = sync_requests(&mut view, 2, &panels);
    assert!(is_append(&append));
    // 追加还在后台时数据被整体替换：重建先回来，旧的追加结果必须丢弃。
    apply(
        &mut panels,
        json!({"op": "set", "id": "tput", "data": [{"t": 9, "v": 9}]}),
    );
    let (_, rebuild) = sync_requests(&mut view, 3, &panels);
    assert!(build(&mut view, rebuild));
    assert_eq!(view.chart_rows(&key), Some(1));
    assert!(!build(&mut view, append), "stale append must be dropped");
    assert_eq!(view.chart_rows(&key), Some(1));
    assert_eq!(view.chart_pushes(&key), Some(0));
}

#[test]
fn background_append_plays_the_streaming_update_animation() {
    let mut panels = chart_panels();
    let mut view = LivePanelView::default();
    let (_, requests) = sync_requests(&mut view, 1, &panels);
    build(&mut view, requests);
    let key = format!("{SCOPE}\u{1f}p\u{1f}tput");
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
    output.textures_delta.clear();
    let state = eguichart::ChartState::default();
    let size = egui::vec2(400.0, 200.0);
    let start = Instant::now();
    let chart = view.chart_mut(&key).unwrap();
    chart.layout(size, &state, &ctx, start);
    // 首次显示的进场动画结束之后再追加。
    let later = start + Duration::from_secs(10);
    chart.layout(size, &state, &ctx, later);
    assert!(!chart.animating(later));

    append_rows(&mut panels, json!([{"t": 2, "v": 3}]));
    let (_, append) = sync_requests(&mut view, 2, &panels);
    assert!(build(&mut view, append));
    let chart = view.chart_mut(&key).unwrap();
    chart.layout(size, &state, &ctx, later);
    assert!(chart.animating(later), "append morphs instead of jumping");
}

#[test]
fn set_chart_data_morphs_the_existing_chart_instead_of_jumping() {
    let mut panels = chart_panels();
    let mut view = LivePanelView::default();
    let (_, requests) = sync_requests(&mut view, 1, &panels);
    build(&mut view, requests);
    let key = format!("{SCOPE}\u{1f}p\u{1f}tput");
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
    output.textures_delta.clear();
    let state = eguichart::ChartState::default();
    let size = egui::vec2(400.0, 200.0);
    let start = Instant::now();
    let chart = view.chart_mut(&key).unwrap();
    chart.layout(size, &state, &ctx, start);
    let later = start + Duration::from_secs(10);
    chart.layout(size, &state, &ctx, later);
    assert!(!chart.animating(later));

    apply(
        &mut panels,
        json!({"op": "set", "id": "tput", "data": [{"t": 0, "v": 5}, {"t": 1, "v": 1}]}),
    );
    let (_, rebuilt) = sync_requests(&mut view, 2, &panels);
    assert!(build(&mut view, rebuilt));
    let chart = view.chart_mut(&key).unwrap();
    chart.layout(size, &state, &ctx, later);
    assert!(
        chart.animating(later),
        "set data morphs (label tweens, paint blends) instead of jumping"
    );
}

#[test]
fn stale_chart_build_results_are_dropped() {
    let panels = chart_panels();
    let mut view = LivePanelView::default();
    let mut requests = Vec::new();
    view.sync(1, SCOPE, panels.visible(), &mut requests);
    let key = format!("{SCOPE}\u{1f}p\u{1f}tput");
    let applied = view.apply(LivePanelViewEvent::ChartBuilt {
        key: key.clone(),
        generation: 999,
        total: 0,
        result: Err("old".into()),
    });
    assert!(!applied);
    assert!(!view.chart_ready(&key));
}

#[test]
fn markdown_blocks_parse_in_background_and_reparse_only_on_change() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [{"id": "plan", "type": "md", "text": "# Plan"}]}),
    );
    let mut view = LivePanelView::default();
    let mut requests = Vec::new();
    view.sync(1, SCOPE, panels.visible(), &mut requests);
    let [
        LivePanelRequest::ParseMarkdown {
            key, hash, text, ..
        },
    ] = requests.as_slice()
    else {
        panic!("expected one parse request: {requests:?}");
    };
    assert_eq!(text, "# Plan");
    let (key, hash) = (key.clone(), *hash);
    view.apply(LivePanelViewEvent::MarkdownParsed {
        key: key.clone(),
        hash,
        blocks: markdown_preview::parse("# Plan"),
    });
    assert!(view.markdown_ready(&key));
    // 其他块变化（版本变了但文本没变）不重新解析。
    let mut requests = Vec::new();
    view.sync(2, SCOPE, panels.visible(), &mut requests);
    assert!(requests.is_empty());
    apply(
        &mut panels,
        json!({"op": "set", "id": "plan", "text": "# Plan v2"}),
    );
    view.sync(3, SCOPE, panels.visible(), &mut requests);
    assert_eq!(requests.len(), 1);
}

fn all_blocks_panels() -> WorkspacePanels {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "title": "all", "blocks": [
            {"type": "row", "weights": [2, 1], "children": [
                {"id": "s1", "type": "stat", "label": "Throughput", "value": "940 MB/s",
                 "delta": "+3%", "tone": "good"},
                {"id": "s2", "type": "stat", "label": "Errors", "value": 2, "tone": "bad"},
            ]},
            {"id": "prog", "type": "progress", "value": 0.4, "label": "40 / 100"},
            {"id": "spin", "type": "progress", "value": null, "label": "waiting"},
            {"id": "steps", "type": "steps", "items": [
                {"text": "a", "state": "done"}, {"text": "b", "state": "doing"},
                {"text": "c", "state": "failed"}, {"text": "d", "state": "skipped"},
                {"text": "e"}
            ]},
            {"id": "log", "type": "log", "lines": 4},
            {"id": "tbl", "type": "table", "columns": ["name", "ms"],
             "rows": [["x", 1], ["y", 2]]},
            {"type": "col", "children": [
                {"id": "md", "type": "md", "text": "**hi**"},
                {"id": "img", "type": "image", "path": "/nope.png"},
            ]},
            {"id": "tput", "type": "chart",
             "spec": {"type": "interval", "encode": {"x": "k", "y": "v"}},
             "data": [{"k": "a", "v": 1}, {"k": "b", "v": 2}]},
        ]}),
    );
    apply(
        &mut panels,
        json!({"op": "append", "id": "log", "lines": ["\u{1b}[31mred\u{1b}[0m", "plain"]}),
    );
    panels
}

fn render_frame(
    ctx: &egui::Context,
    view: &mut LivePanelView,
    panels: &WorkspacePanels,
    images: LocalImages<'_>,
) -> PanelRenderOutput {
    let mut out = PanelRenderOutput::default();
    let panel = panels.visible().unwrap();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let render_ctx = PanelRenderCtx {
            language: AppLanguage::English,
            scope: SCOPE,
            kind: PlacementKind::Right,
            images,
            now: Instant::now(),
            mode: theme::ThemeMode::Light,
            math_rasters: &crate::workspace::math_raster::MathRasters::default(),
            typst_notice: None,
            full: false,
        };
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(520.0, 900.0));
        render_panel(ui, rect, view, panels, panel, &render_ctx, &mut out);
    });
    output.textures_delta.clear();
    out
}

#[test]
fn every_block_type_renders_headless() {
    let panels = all_blocks_panels();
    let mut view = LivePanelView::default();
    let mut requests = Vec::new();
    view.sync(1, SCOPE, panels.visible(), &mut requests);
    // 后台工作在测试里同步完成。
    for request in std::mem::take(&mut requests) {
        match request {
            LivePanelRequest::ParseMarkdown {
                key, hash, text, ..
            } => {
                view.apply(LivePanelViewEvent::MarkdownParsed {
                    key,
                    hash,
                    blocks: markdown_preview::parse(&text),
                });
            }
            other => {
                build(&mut view, vec![other]);
            }
        }
    }
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    let store = LocalImageStore::default();
    let textures = LocalImageTextures::default();
    let images = LocalImages {
        store: &store,
        textures: &textures,
    };
    // 两帧：第二帧命中缓存（log 排版不重建）。
    render_frame(&ctx, &mut view, &panels, images);
    let out = render_frame(&ctx, &mut view, &panels, images);
    assert!(out.commands.is_empty());
    assert_eq!(view.logs.len(), 1);
    assert!(view.chart_ready(&format!("{SCOPE}\u{1f}p\u{1f}tput")));
}

#[test]
fn tab_strip_lists_every_panel_and_selection_is_a_command() {
    let mut panels = all_blocks_panels();
    let event = parse_event(&json!({"op": "layout", "title": "second", "blocks": []})).unwrap();
    let _ = panels.apply(event, "q", None, Instant::now());
    assert_eq!(panels.panels().len(), 2);
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    let mut view = LivePanelView::default();
    let store = LocalImageStore::default();
    let textures = LocalImageTextures::default();
    let images = LocalImages {
        store: &store,
        textures: &textures,
    };
    let out = render_frame(&ctx, &mut view, &panels, images);
    assert!(out.commands.is_empty(), "rendering alone sends no commands");
}

#[test]
fn modal_panel_arrow_and_page_keys_scroll_the_content() {
    let none = egui::Modifiers::NONE;
    let modal = context(PlacementKind::Modal, false);
    let scroll = |key: egui::Key, modifiers: egui::Modifiers| match read_live_panel_key(
        &key_input(key, modifiers),
        &modal,
    ) {
        Some(LivePanelKey::Scroll { panel, scroll }) => {
            assert_eq!(panel, "p");
            Some(scroll)
        }
        _ => None,
    };
    assert_eq!(
        scroll(egui::Key::ArrowDown, none),
        Some(PanelScroll::Lines(1))
    );
    assert_eq!(scroll(egui::Key::K, none), Some(PanelScroll::Lines(-1)));
    assert_eq!(
        scroll(egui::Key::PageDown, none),
        Some(PanelScroll::Pages(1))
    );
    assert_eq!(
        scroll(egui::Key::Space, egui::Modifiers::SHIFT),
        Some(PanelScroll::Pages(-1))
    );
    assert_eq!(scroll(egui::Key::Home, none), Some(PanelScroll::Top));
    assert_eq!(scroll(egui::Key::End, none), Some(PanelScroll::Bottom));
    // 停靠在旁边的面板不抢方向键（Agent 终端要用）。
    let docked = context(PlacementKind::Right, false);
    assert_eq!(
        read_live_panel_key(&key_input(egui::Key::ArrowDown, none), &docked),
        None
    );
}

#[test]
fn panel_scroll_events_accumulate_until_the_panel_draws() {
    let mut view = LivePanelView::default();
    let event = |scroll| LivePanelViewEvent::Scroll {
        panel: "p".into(),
        scroll,
    };
    assert!(view.apply(event(PanelScroll::Lines(1))));
    assert!(view.apply(event(PanelScroll::Lines(2))));
    assert_eq!(view.take_scroll("other"), None);
    assert_eq!(view.take_scroll("p"), Some(PanelScroll::Lines(3)));
    assert_eq!(view.take_scroll("p"), None);
    view.apply(event(PanelScroll::Pages(1)));
    view.apply(event(PanelScroll::Bottom));
    assert_eq!(view.take_scroll("p"), Some(PanelScroll::Bottom));
}

#[test]
fn markdown_block_images_resolve_against_the_workspace_for_background_loading() {
    // md 块里的 `![..](img/a.png)` 交给与文档预览相同的后台图片加载（相对 workspace 根目录）。
    let text = "# Plan\n\n![diagram](img/a.png)\n";
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [{"id": "plan", "type": "md", "text": text}]}),
    );
    let mut view = LivePanelView::default();
    let mut requests = Vec::new();
    view.sync(1, SCOPE, panels.visible(), &mut requests);
    assert!(view.markdown_image_paths().is_empty(), "还没解析");
    let [LivePanelRequest::ParseMarkdown { key, hash, .. }] = requests.as_slice() else {
        panic!("expected one parse request: {requests:?}");
    };
    view.apply(LivePanelViewEvent::MarkdownParsed {
        key: key.clone(),
        hash: *hash,
        blocks: markdown_preview::parse(text),
    });
    let paths: Vec<_> = view.markdown_image_paths().into_iter().collect();
    assert_eq!(paths, [Path::new(SCOPE).join("img/a.png")]);
}

#[test]
fn streaming_chart_images_resolve_against_the_workspace_and_load_once() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "title": "img", "layout": "right", "blocks": [
            {"id": "pics", "type": "chart",
             "spec": {"type": "image", "encode": {"x": "x", "y": "y", "src": "src"}},
             "data": [{"x": 1, "y": 1, "src": "pic.png"}]},
        ]}),
    );
    let mut view = LivePanelView::default();
    let mut requests = Vec::new();
    view.sync(1, SCOPE, panels.visible(), &mut requests);
    build(&mut view, requests);
    let key = format!("{SCOPE}\u{1f}p\u{1f}pics");
    let (fresh, base) = view.request_chart_images(&key, None, vec!["pic.png".into()]);
    assert_eq!(fresh, vec!["pic.png"]);
    assert_eq!(
        crate::workspace::chart_image::resolve(base.as_deref(), "pic.png"),
        Some(std::path::PathBuf::from("/ws/pic.png"))
    );
    let (again, _) = view.request_chart_images(&key, None, vec!["pic.png".into()]);
    assert!(again.is_empty(), "loading sources are not re-requested");
    let image = termchart::image::LoadedImage::from_rgba(1, 1, vec![0, 0, 0, 255]).unwrap();
    assert!(view.apply(LivePanelViewEvent::ChartImageLoaded {
        key,
        markdown: false,
        src: "pic.png".into(),
        result: Ok(image),
    }));
}

/// 流式图表每帧的 UI 线程耗时（事件阶段 sync + 合并、绘制阶段 layout + paint）与后台耗时。
/// `cargo test --release --bin gsdv streaming_chart_frame_cost -- --ignored --nocapture`
#[test]
#[ignore]
fn streaming_chart_frame_cost() {
    let row = |t: u32, s: u32| json!({"t": t, "v": (t * 7 + s * 13) % 50, "s": format!("s{s}")});
    let prefill: Vec<Value> = (0..120)
        .flat_map(|t| (0..5).map(move |s| (t, s)))
        .map(|(t, s)| row(t, s))
        .collect();
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "title": "bench", "layout": "right", "blocks": [
            {"id": "tput", "type": "chart", "window": 600,
             "spec": {"type": "line", "encode": {"x": "t", "y": "v", "color": "s"}},
             "data": prefill},
        ]}),
    );
    let mut view = LivePanelView::default();
    let (_, requests) = sync_requests(&mut view, 1, &panels);
    build(&mut view, requests);
    let key = format!("{SCOPE}\u{1f}p\u{1f}tput");
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
    output.textures_delta.clear();
    let state = eguichart::ChartState::default();
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 220.0));
    let start = Instant::now();
    view.chart_mut(&key)
        .unwrap()
        .paint(&ctx, rect, &state, start, 1.0);
    let (mut ui, mut render, mut background) = (Vec::new(), Vec::new(), Vec::new());
    for frame in 0..300u32 {
        append_rows(
            &mut panels,
            Value::Array((0..5).map(|s| row(120 + frame, s)).collect()),
        );
        let now = start + Duration::from_millis(u64::from(frame) * 16);
        let t = Instant::now();
        let (_, requests) = sync_requests(&mut view, 2 + u64::from(frame), &panels);
        let event_phase = t.elapsed();
        let t = Instant::now();
        let events: Vec<_> = requests.into_iter().map(|r| r.run("#ffffff")).collect();
        background.push(t.elapsed());
        let t = Instant::now();
        for event in events {
            view.apply(event);
        }
        ui.push(event_phase + t.elapsed());
        let t = Instant::now();
        view.chart_mut(&key)
            .unwrap()
            .paint(&ctx, rect, &state, now, 1.0);
        render.push(t.elapsed());
    }
    let stats = |mut v: Vec<Duration>| {
        v.sort();
        (v[v.len() / 2], v[v.len() * 99 / 100])
    };
    println!("event phase (sync + merge): {:?}", stats(ui));
    println!("render (layout + paint):    {:?}", stats(render));
    println!("background (push + prepare): {:?}", stats(background));
}

#[test]
fn log_galley_is_laid_out_once_and_reused_across_frames() {
    let mut panels = WorkspacePanels::default();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [{"id": "log", "type": "log", "lines": 50}]}),
    );
    apply(
        &mut panels,
        json!({"op": "append", "id": "log", "lines": ["a", "b", "c"]}),
    );
    let mut view = LivePanelView::default();
    let mut requests = Vec::new();
    view.sync(1, SCOPE, panels.visible(), &mut requests);
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    let store = LocalImageStore::default();
    let textures = LocalImageTextures::default();
    let images = LocalImages {
        store: &store,
        textures: &textures,
    };
    render_frame(&ctx, &mut view, &panels, images);
    let first = view.logs.values().next().unwrap().3.clone();
    render_frame(&ctx, &mut view, &panels, images);
    let second = view.logs.values().next().unwrap().3.clone();
    assert!(
        Arc::ptr_eq(&first, &second),
        "no per-frame relayout / clone"
    );
}

#[test]
fn large_table_renders_only_visible_rows() {
    let mut panels = WorkspacePanels::default();
    let rows = (0..1000)
        .map(|index| json!({"n": format!("row-{index}")}))
        .collect::<Vec<_>>();
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [
            {"id": "t", "type": "table", "columns": ["n"], "max_rows": 1000, "rows": rows}]}),
    );
    let mut view = LivePanelView::default();
    let mut requests = Vec::new();
    view.sync(1, SCOPE, panels.visible(), &mut requests);
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    let store = LocalImageStore::default();
    let textures = LocalImageTextures::default();
    let images = LocalImages {
        store: &store,
        textures: &textures,
    };
    let mut texts = String::new();
    for _ in 0..2 {
        let panel = panels.visible().unwrap();
        let mut out = PanelRenderOutput::default();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let render_ctx = PanelRenderCtx {
                language: AppLanguage::English,
                scope: SCOPE,
                kind: PlacementKind::Right,
                images,
                now: Instant::now(),
                mode: theme::ThemeMode::Light,
                math_rasters: &crate::workspace::math_raster::MathRasters::default(),
                typst_notice: None,
                full: false,
            };
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(520.0, 900.0));
            render_panel(ui, rect, &mut view, &panels, panel, &render_ctx, &mut out);
        });
        output.textures_delta.clear();
        texts = format!("{:?}", output.shapes);
    }
    let painted = texts.matches("row-").count();
    assert!(painted > 0 && painted < 100, "painted {painted} rows");
}

#[test]
fn panel_md_parse_lays_out_mermaid_blocks_in_the_background() {
    let mut panels = WorkspacePanels::default();
    let text = "```mermaid\nsequenceDiagram\n  C->>S: hello\n  S-->>C: ok\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
    apply(
        &mut panels,
        json!({"op": "layout", "blocks": [{"id": "explain", "type": "md", "text": text}]}),
    );
    let mut view = LivePanelView::default();
    let mut requests = Vec::new();
    view.sync(1, SCOPE, panels.visible(), &mut requests);
    assert_eq!(requests.len(), 1, "{requests:?}");
    let request = requests.pop().unwrap();
    // 后台任务：解析 + mermaid 布局（没有 egui 上下文时按估算字宽）。
    let LivePanelViewEvent::MarkdownParsed { blocks, .. } = request.run("#ffffff") else {
        panic!("expected parsed markdown");
    };
    let diagram = blocks
        .iter()
        .find_map(|block| match block {
            markdown_preview::MarkdownBlock::Diagram(d) => Some(d),
            _ => None,
        })
        .expect("mermaid block");
    assert!(matches!(diagram.layout, Some(Ok(_))));
    assert!(
        blocks
            .iter()
            .any(|block| matches!(block, markdown_preview::MarkdownBlock::Table(_)))
    );
}
