use crate::Chart;
use crate::interaction::Input;
use crate::state::{Action, ChartState};
use std::time::Instant;

const W: u16 = 60;
const H: u16 = 20;

fn chart(json: &str) -> Chart {
    let mut c = Chart::from_json(json).expect("spec");
    c.render(W, H, &ChartState::default(), Instant::now());
    c
}

/// 输入序列 → 动作 → 状态（每步之前用当前状态重新渲染，命中表随之更新）。
fn run(c: &mut Chart, state: &mut ChartState, inputs: &[Input]) -> Vec<Action> {
    let mut all = Vec::new();
    for &input in inputs {
        c.render(W, H, state, Instant::now());
        for a in c.handle(state, input) {
            all.push(a.clone());
            state.apply(a);
        }
    }
    all
}

/// 某个图元包围盒中心所在格。
fn center_of(c: &Chart, index: usize) -> (u16, u16) {
    let e = &c.plan().expect("plan").elements[index];
    (
        ((e.bbox.0 + e.bbox.2) / 2.0) as u16,
        ((e.bbox.1 + e.bbox.3) / 2.0) as u16,
    )
}

const COLUMNS: &str = r#"{
  "type": "interval",
  "data": [{"m": "a", "v": 10}, {"m": "b", "v": 30}, {"m": "c", "v": 20}],
  "encode": {"x": "m", "y": "v"},
  "interaction": {"elementPointMove": {"precision": 1}, "elementHoverScale": true}
}"#;

#[test]
fn element_point_move_drag_emits_new_value_and_previews() {
    let mut c = chart(COLUMNS);
    let mut state = ChartState::default();
    let (x, y) = center_of(&c, 0);
    let actions = run(&mut c, &mut state, &[Input::DragStart(x, y)]);
    let started = actions
        .iter()
        .find_map(|a| match a {
            Action::PointMove(Some(m)) => Some(m.clone()),
            _ => None,
        })
        .expect("拖动开始");
    assert_eq!(started.from, 10.0);
    assert_eq!(started.value, 10.0);
    assert_eq!(&*started.field, "v");
    let before = c.render(W, H, &state, Instant::now()).to_plain();
    // 往上拖：值变大，拖动中画出预览（柱子变高、数值标签）。
    run(&mut c, &mut state, &[Input::Drag(x, 3)]);
    let moving = state.point_move.clone().expect("拖动中");
    assert!(moving.value > 10.0, "{moving:?}");
    let preview = c.render(W, H, &state, Instant::now()).to_plain();
    assert_ne!(before, preview);
    assert!(preview.contains('◆'));
    let done = run(&mut c, &mut state, &[Input::DragEnd(x, 3)]);
    assert!(state.point_move.is_none());
    let moved = done
        .iter()
        .find_map(|a| match a {
            Action::PointMoved(m) => Some(m.clone()),
            _ => None,
        })
        .expect("完成事件");
    assert_eq!(moved.row, started.row);
    assert_eq!(moved.value, moving.value);
    // PointMoved 只是事件，不改状态。
    assert!(!state.clone().apply(Action::PointMoved(moved)));
}

#[test]
fn element_point_move_is_off_by_default() {
    let mut c = chart(
        r#"{"type": "interval", "data": [{"m": "a", "v": 10}], "encode": {"x": "m", "y": "v"}}"#,
    );
    let mut state = ChartState::default();
    let (x, y) = center_of(&c, 0);
    let actions = run(&mut c, &mut state, &[Input::DragStart(x, y)]);
    assert!(!actions.iter().any(|a| matches!(a, Action::PointMove(_))));
}

#[test]
fn element_hover_scale_emphasizes_without_fading_others() {
    let pie = r#"{
      "type": "interval",
      "data": [{"k": "a", "v": 3}, {"k": "b", "v": 1}],
      "encode": {"y": "v", "color": "k"},
      "transform": [{"type": "stackY"}],
      "coordinate": {"type": "theta", "outerRadius": 0.8},
      "legend": false,
      "tooltip": false,
      "interaction": {"elementHoverScale": true}
    }"#;
    let mut c = chart(pie);
    let mut state = ChartState::default();
    let (x, y) = center_of(&c, 0);
    let plain = c.render(W, H, &state, Instant::now()).to_plain();
    run(&mut c, &mut state, &[Input::Move(x, y)]);
    assert_eq!(state.hover.len(), 1);
    assert!(state.active.is_empty(), "悬停放大不让其他图元变暗");
    let key = state.hover.iter().next().cloned().expect("key");
    assert_eq!(key, c.pick(x, y).expect("命中").key);
    let hovered = c.render(W, H, &state, Instant::now()).to_plain();
    assert_ne!(plain, hovered, "扇形向外放大");
    run(&mut c, &mut state, &[Input::Leave]);
    assert!(state.hover.is_empty());
}

#[test]
fn element_hover_scale_create_group_scales_same_color() {
    let grouped = r#"{
      "type": "interval",
      "data": [{"x": "1", "t": "A", "v": 1}, {"x": "1", "t": "B", "v": 2},
               {"x": "2", "t": "A", "v": 3}, {"x": "2", "t": "B", "v": 4}],
      "encode": {"x": "x", "y": "v", "color": "t"},
      "transform": [{"type": "dodgeX"}],
      "interaction": {"elementHoverScale": {"createGroup": {"__unsupported_fn": "(view) => (d) => d.t"}}}
    }"#;
    let mut c = chart(grouped);
    let mut state = ChartState::default();
    let (x, y) = center_of(&c, 2);
    run(&mut c, &mut state, &[Input::Move(x, y)]);
    assert_eq!(state.hover.len(), 2, "{:?}", state.hover);
}

const SERIES: &str = r#"{
  "type": "line",
  "data": [
    {"t": 0, "s": "a", "v": 1}, {"t": 1, "s": "a", "v": 2}, {"t": 2, "s": "a", "v": 4},
    {"t": 0, "s": "b", "v": 10}, {"t": 1, "s": "b", "v": 5}, {"t": 2, "s": "b", "v": 20}
  ],
  "encode": {"x": "t", "y": "v", "color": "s", "key": "s"},
  "scale": {"y": {"type": "log"}},
  "interaction": {"chartIndex": true, "tooltip": false}
}"#;

#[test]
fn chart_index_snaps_to_data_and_rebases_series() {
    let mut c = chart(SERIES);
    let mut state = ChartState::default();
    let plot = c.plan().expect("plan").views[0].plot;
    let mid = (plot.0 + plot.2 / 2.0) as u16;
    let row = (plot.1 + plot.3 / 2.0) as u16;
    let key_before = state.layout_key();
    run(&mut c, &mut state, &[Input::Move(mid, row)]);
    assert_eq!(state.chart_index, Some((0, 1.0)), "吸附到最近的 x");
    assert_ne!(state.layout_key(), key_before, "chartIndex 影响布局");
    c.render(W, H, &state, Instant::now());
    let view = &c.plan().expect("plan").views[0];
    let y = &view.scales[view.scale_by_name["y"]];
    // 各系列最大/最小之比的最大者：b 为 20/5 = 4。
    assert!(
        (y.d0 - 0.25).abs() < 1e-9 && (y.d1 - 4.0).abs() < 1e-9,
        "{} {}",
        y.d0,
        y.d1
    );
    // 两条线在 t = 1 处都等于 1：同一行。
    let rows: Vec<f64> = c
        .plan()
        .expect("plan")
        .elements
        .iter()
        .map(|e| e.points[1].1)
        .collect();
    assert!((rows[0] - rows[1]).abs() < 1e-9, "{rows:?}");
    let raster = c.render(W, H, &state, Instant::now()).to_plain();
    assert!(raster.contains('│'), "索引竖线");
    run(&mut c, &mut state, &[Input::Leave]);
    assert_eq!(state.chart_index, None);
}

#[test]
fn fisheye_focus_follows_pointer_and_distorts_layout() {
    let scatter = r#"{
      "type": "point",
      "data": [{"x": 1, "y": 1}, {"x": 5, "y": 5}, {"x": 9, "y": 9}],
      "encode": {"x": "x", "y": "y"},
      "interaction": {"fisheye": true}
    }"#;
    let mut c = chart(scatter);
    let mut state = ChartState::default();
    let before: Vec<(f64, f64)> = c
        .plan()
        .expect("plan")
        .elements
        .iter()
        .map(|e| e.points[0])
        .collect();
    let plot = c.plan().expect("plan").views[0].plot;
    let (fx, fy) = (
        (plot.0 + plot.2 * 0.25) as u16,
        (plot.1 + plot.3 * 0.5) as u16,
    );
    run(&mut c, &mut state, &[Input::Move(fx, fy)]);
    let (vi, x, y) = state.fisheye.expect("焦点");
    assert_eq!(vi, 0);
    assert!(
        (0.2..0.32).contains(&x) && (0.4..0.6).contains(&y),
        "{x} {y}"
    );
    c.render(W, H, &state, Instant::now());
    let after: Vec<(f64, f64)> = c
        .plan()
        .expect("plan")
        .elements
        .iter()
        .map(|e| e.points[0])
        .collect();
    assert_ne!(before, after, "鱼眼放大焦点附近");
    run(&mut c, &mut state, &[Input::Leave]);
    assert_eq!(state.fisheye, None);
}
