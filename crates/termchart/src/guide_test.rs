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
