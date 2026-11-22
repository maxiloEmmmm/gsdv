use crate::Chart;
use crate::state::ChartState;
use std::time::Instant;

fn render(json: &str, w: u16, h: u16) -> (Chart, String) {
    let mut c = Chart::from_json(json).expect("spec");
    let text = c
        .render(w, h, &ChartState::default(), Instant::now())
        .to_plain();
    (c, text)
}

const CARS: &str = r#"[
  {"a": 10, "b": 4, "c": 100}, {"a": 20, "b": 6, "c": 300}, {"a": 30, "b": 8, "c": 200}
]"#;

#[test]
fn parallel_coordinate_draws_one_axis_per_dimension_and_line_per_row() {
    let spec = format!(
        r#"{{"type": "line", "data": {CARS}, "coordinate": {{"type": "parallel"}},
             "encode": {{"position": ["a", "b", "c"]}}}}"#
    );
    let (c, text) = render(&spec, 60, 16);
    let plan = c.plan().expect("plan");
    let axes: Vec<_> = plan.views[0]
        .axes
        .iter()
        .filter(|a| a.position == "parallel")
        .collect();
    assert_eq!(axes.len(), 3);
    assert!(
        axes.windows(2).all(|w| w[0].rect.0 < w[1].rect.0),
        "从左到右"
    );
    assert_eq!(axes[2].title.as_deref(), Some("c"));
    assert_eq!(plan.elements.len(), 3);
    assert!(plan.elements.iter().all(|e| e.norm.len() == 3));
    // 每个维度独立的比例尺：c 的最大值 300 在顶部，b 的最大值 8 也在顶部。
    let top = plan.elements[1].norm[2].1.min(plan.elements[2].norm[1].1);
    assert!(top < 0.05, "{top}");
    assert!(text.contains('├') && text.contains("300"), "{text}");
}

#[test]
fn transposed_parallel_coordinate_stacks_axes_vertically() {
    let spec = format!(
        r#"{{"type": "line", "data": {CARS},
             "coordinate": {{"type": "parallel", "transform": [{{"type": "transpose"}}]}},
             "encode": {{"position": ["a", "b", "c"]}}}}"#
    );
    let (c, _) = render(&spec, 60, 16);
    let axes: Vec<_> = c.plan().expect("plan").views[0]
        .axes
        .iter()
        .filter(|a| a.position == "parallelH")
        .collect();
    assert_eq!(axes.len(), 3);
    assert!(
        axes.windows(2).all(|w| w[0].rect.1 < w[1].rect.1),
        "从上到下"
    );
}

#[test]
fn standalone_axis_x_renders_ticks_from_scale_domain() {
    let (_, text) = render(
        r#"{"type": "axisX", "scale": {"x": {"type": "linear", "domain": [5, 10]}},
            "tickCount": 5, "title": "AxisX"}"#,
        60,
        8,
    );
    assert!(text.contains("5.0") || text.contains('5'), "{text}");
    assert!(text.contains("10"), "{text}");
    // 标题属于坐标轴（在轴下方），不是视图标题。
    assert!(
        !text.lines().next().unwrap_or("").contains("AxisX"),
        "{text}"
    );
    assert!(text.contains("AxisX"));
}

#[test]
fn independent_axis_y_component_goes_to_the_right() {
    let (c, text) = render(
        r#"{"type": "view", "children": [
             {"type": "interval", "data": [{"x": "a", "y": 0.2}, {"x": "b", "y": 0.5}],
              "encode": {"x": "x", "y": "y"}},
             {"type": "axisY", "position": "right",
              "scale": {"y": {"type": "linear", "independent": true, "domain": [0, 10]}}}]}"#,
        60,
        14,
    );
    let view = &c.plan().expect("plan").views[0];
    let right = view
        .axes
        .iter()
        .find(|a| a.position == "right")
        .expect("右侧坐标轴");
    assert!(right.ticks.iter().any(|t| t.label == "10"), "{text}");
    assert!(
        view.axes.iter().any(|a| a.position == "left"),
        "主坐标轴仍在左侧"
    );
}

#[test]
fn legends_component_draws_continuous_size_legend_with_title() {
    let (_, text) = render(
        r#"{"type": "legends", "title": "图例标题",
            "scale": {"size": {"type": "linear", "domain": [0, 10], "range": [0, 100]}}}"#,
        60,
        6,
    );
    let first = text.lines().next().unwrap_or("");
    assert!(
        first.contains("图例标题") && first.contains('▁') && first.contains("10"),
        "{text}"
    );
}

#[test]
fn facet_circle_places_one_view_per_value_around_a_circle() {
    let (c, text) = render(
        r#"{"type": "facetCircle",
            "data": [{"m": "Jan", "n": "A", "v": 1}, {"m": "Jan", "n": "B", "v": 2},
                     {"m": "Feb", "n": "A", "v": 3}, {"m": "Feb", "n": "B", "v": 1},
                     {"m": "Mar", "n": "A", "v": 2}, {"m": "Mar", "n": "B", "v": 2},
                     {"m": "Apr", "n": "A", "v": 1}, {"m": "Apr", "n": "B", "v": 3}],
            "encode": {"position": "m"},
            "children": [{"type": "interval", "encode": {"x": "n", "y": "v", "color": "n"}}]}"#,
        80,
        30,
    );
    let plan = c.plan().expect("plan");
    assert_eq!(plan.views.len(), 5, "外圈 + 4 个分面");
    let frame = plan.views[0].rect;
    let cells: Vec<_> = plan.views[1..].iter().map(|v| v.rect).collect();
    for r in &cells {
        assert!(r.2 > 0 && r.3 > 0);
        assert!(
            r.0 >= frame.0 && r.0 + r.2 <= frame.0 + frame.2,
            "{r:?} 在 {frame:?} 内"
        );
    }
    // 四个分面在不同位置（上、右、下、左）。
    let mut corners: Vec<(i32, i32)> = cells.iter().map(|r| (r.0, r.1)).collect();
    corners.dedup();
    assert_eq!(corners.len(), 4);
    assert!(cells[0].1 < cells[2].1, "Jan 在上，Mar 在下");
    assert!(text.contains("Jan") && text.contains("Apr"));
    assert!(plan.elements.len() >= 8);
}

const DUAL: &str = r#"[
  {"t": "a", "w": 2, "p": 300}, {"t": "b", "w": 6, "p": 100}, {"t": "c", "w": 4, "p": 200}
]"#;

#[test]
fn independent_y_scale_gets_own_domain_and_right_axis() {
    let spec = format!(
        r#"{{"type": "view", "data": {DUAL}, "children": [
            {{"type": "interval", "encode": {{"x": "t", "y": "w"}}, "axis": {{"y": {{"title": "Waiting"}}}}}},
            {{"type": "line", "encode": {{"x": "t", "y": "p"}}, "scale": {{"y": {{"independent": true}}}},
              "axis": {{"y": {{"position": "right", "title": "People"}}}}}}]}}"#
    );
    let (c, text) = render(&spec, 60, 16);
    let view = &c.plan().expect("plan").views[0];
    let left = view
        .axes
        .iter()
        .find(|a| a.position == "left")
        .expect("left");
    let right = view
        .axes
        .iter()
        .find(|a| a.position == "right")
        .expect("right");
    assert_ne!(left.scale, right.scale);
    assert_eq!(left.title.as_deref(), Some("Waiting"));
    assert_eq!(right.title.as_deref(), Some("People"));
    assert!(
        right.rect.0 >= (view.plot.0 + view.plot.2) as i32,
        "右侧轴在绘图区右边"
    );
    // 各自的定义域：左轴到 6，右轴到 300。
    assert!(view.scales[left.scale].d1 < 10.0);
    assert!(view.scales[right.scale].d1 >= 300.0);
    assert!(text.contains("300") && text.contains("People"), "{text}");
}

#[test]
fn all_independent_y_scales_use_first_as_left_and_stack_others_right() {
    let spec = format!(
        r#"{{"type": "view", "data": {DUAL}, "children": [
            {{"type": "line", "encode": {{"x": "t", "y": "w"}}, "scale": {{"y": {{"independent": true}}}}}},
            {{"type": "line", "encode": {{"x": "t", "y": "p"}}, "scale": {{"y": {{"independent": true}}}}}},
            {{"type": "line", "encode": {{"x": "t", "y": {{"expr": "d.p * 10"}}}}, "scale": {{"y": {{"independent": true}}}}}}]}}"#
    );
    let (c, _) = render(&spec, 70, 16);
    let view = &c.plan().expect("plan").views[0];
    assert_eq!(view.axes.iter().filter(|a| a.position == "left").count(), 1);
    let rights: Vec<_> = view.axes.iter().filter(|a| a.position == "right").collect();
    assert_eq!(rights.len(), 2);
    assert!(rights[0].rect.0 < rights[1].rect.0, "右侧轴并排不重叠");
}

#[test]
fn main_axis_position_and_axis_arrays_move_axes_to_other_side() {
    let spec = format!(
        r#"{{"type": "interval", "data": {DUAL}, "encode": {{"x": "t", "y": "w"}},
            "axis": {{"x": {{"position": "top"}}, "y": [{{"title": false}}, {{"position": "right"}}]}}}}"#
    );
    let (c, _) = render(&spec, 60, 16);
    let positions: Vec<&str> = c.plan().expect("plan").views[0]
        .axes
        .iter()
        .map(|a| a.position)
        .collect();
    assert!(positions.contains(&"top"), "{positions:?}");
    assert!(!positions.contains(&"bottom"), "{positions:?}");
    assert!(
        positions.contains(&"left") && positions.contains(&"right"),
        "{positions:?}"
    );
}

#[test]
fn mark_axis_false_only_hides_channels_of_that_mark() {
    // 文字 mark 没有 x / y 通道，它的 axis: false 不影响视图的坐标轴（G2 按通道合并）。
    let spec = format!(
        r#"{{"type": "view", "data": {DUAL}, "children": [
            {{"type": "interval", "encode": {{"x": "t", "y": "w"}}}},
            {{"type": "text", "data": [{{"s": "hi"}}], "encode": {{"text": "s"}},
              "style": {{"x": "50%", "y": "50%"}}, "axis": false}}]}}"#
    );
    let (c, _) = render(&spec, 60, 16);
    let view = &c.plan().expect("plan").views[0];
    assert!(view.axes.iter().any(|a| a.position == "left"));
    assert!(view.axes.iter().any(|a| a.position == "bottom"));
}

#[test]
fn null_legend_and_null_axis_title_hide_them() {
    let spec = format!(
        r#"{{"type": "interval", "data": {DUAL}, "encode": {{"x": "t", "y": "w", "color": "t"}},
            "legend": null, "axis": {{"y": {{"title": null}}, "x": null}}}}"#
    );
    let (c, text) = render(&spec, 60, 16);
    let view = &c.plan().expect("plan").views[0];
    assert!(view.legends.is_empty(), "{text}");
    assert!(!view.axes.iter().any(|a| a.position == "bottom"), "{text}");
    let left = view
        .axes
        .iter()
        .find(|a| a.position == "left")
        .expect("left");
    assert_eq!(left.title, None);
}

#[test]
fn point_at_domain_maximum_stays_inside_plot() {
    let spec = r#"{"type": "point", "data": [{"x": 0, "y": 0}, {"x": 10, "y": 5}],
                   "encode": {"x": "x", "y": "y"}, "scale": {"x": {"nice": false}}}"#;
    let (c, text) = render(spec, 40, 12);
    assert_eq!(text.matches('●').count(), 2, "{text}");
    let _ = c;
}

#[test]
fn slider_values_set_initial_viewport_and_draw_one_row_widget() {
    let spec = r#"{"type": "point", "data": [{"x": 0, "y": 1}, {"x": 50, "y": 2}, {"x": 100, "y": 3}],
        "encode": {"x": "x", "y": "y"}, "slider": {"x": {"values": [0.25, 0.75]}}}"#;
    let (c, text) = render(spec, 60, 16);
    let view = &c.plan().unwrap().views[0];
    let x = view.scales.iter().find(|s| &*s.key == "x").unwrap();
    assert_eq!((x.d0, x.d1), (25.0, 75.0));
    assert_eq!(view.widgets.len(), 1);
    let w = &view.widgets[0];
    assert!(w.slider && !w.vertical);
    assert_eq!(w.window, (0.25, 0.75));
    assert_eq!(w.rect.3, 1, "一行");
    assert!(w.rect.1 > (view.plot.1 + view.plot.3) as i32, "在 x 轴下面");
    assert_eq!(
        w.labels.as_ref().map(|l| (l.0.as_str(), l.1.as_str())),
        Some(("25", "75"))
    );
    // 视口外的点不画（只剩 x = 50）。
    assert_eq!(text.matches('●').count(), 1, "{text}");
}

#[test]
fn scrollbar_ratio_and_value_window_band_categories() {
    let rows: Vec<String> = (0..10)
        .map(|i| format!(r#"{{"k": "c{i}", "v": {}}}"#, i + 1))
        .collect();
    let spec = format!(
        r#"{{"type": "interval", "data": [{}], "encode": {{"x": "k", "y": "v"}},
            "scrollbar": {{"x": {{"ratio": 0.3, "value": 1}}, "y": {{}}}}}}"#,
        rows.join(",")
    );
    let (c, _) = render(&spec, 60, 16);
    let view = &c.plan().unwrap().views[0];
    let x = view.scales.iter().find(|s| &*s.key == "x").unwrap();
    assert_eq!(x.cats.len(), 3);
    assert_eq!(x.cats[0].to_string(), "c7", "滚到最后");
    let kinds: Vec<(bool, bool)> = view
        .widgets
        .iter()
        .map(|w| (w.slider, w.vertical))
        .collect();
    assert_eq!(kinds, vec![(false, false), (false, true)]);
}

#[test]
fn clicking_slider_track_moves_the_window() {
    let spec = r#"{"type": "line", "data": [{"x": 0, "y": 1}, {"x": 100, "y": 3}],
        "encode": {"x": "x", "y": "y"}, "slider": {"x": {"values": [0, 0.2]}}}"#;
    let (c, _) = render(spec, 60, 16);
    let w = c.plan().unwrap().views[0].widgets[0].clone();
    let (x, y) = (w.rect.0 + w.rect.2 * 3 / 4, w.rect.1);
    let actions = c.handle(
        &ChartState::default(),
        crate::interaction::Input::Click(x as u16, y as u16),
    );
    let window = actions.iter().find_map(|a| match a {
        crate::state::Action::ViewportX(0, Some(r)) => Some(*r),
        _ => None,
    });
    let (a, b) = window.expect("ViewportX");
    assert!((b - a - 0.2).abs() < 1e-9, "宽度不变");
    assert!(a > 0.5, "窗口移到点击处 {a}");
}

#[test]
fn top_axis_applies_tick_filter() {
    // cell-heatmap：x 轴在上方，只留整十年。
    let rows: Vec<String> = (1928..1940)
        .map(|y| format!(r#"{{"year": {y}, "v": 1}}"#))
        .collect();
    let spec = format!(
        r#"{{"type": "cell", "data": [{}], "encode": {{"x": "year", "y": "v"}},
             "axis": {{"x": {{"position": "top", "tickFilter": "d % 10 === 0"}}}}, "legend": false}}"#,
        rows.join(",")
    );
    let (c, _) = render(&spec, 60, 12);
    let top = c.plan().unwrap().views[0]
        .axes
        .iter()
        .find(|a| a.position == "top")
        .expect("上方坐标轴");
    let labels: Vec<&str> = top.ticks.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["1930"]);
}
