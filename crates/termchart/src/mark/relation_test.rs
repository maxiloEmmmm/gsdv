use super::*;
use crate::{Chart, ChartState};
use std::time::Instant;

fn render(spec: &str, w: u16, h: u16) -> (String, Chart) {
    let mut chart = Chart::from_json(spec).expect("spec 合法");
    let text = chart
        .render(w, h, &ChartState::default(), Instant::now())
        .to_plain();
    (text, chart)
}

const LINKS: &str = r#"[
  {"source": "Coal", "target": "Power", "value": 10},
  {"source": "Gas", "target": "Power", "value": 6},
  {"source": "Power", "target": "Homes", "value": 9},
  {"source": "Power", "target": "Industry", "value": 7}
]"#;

#[test]
fn sankey_from_link_array_labels_nodes_on_the_outer_side() {
    let spec = format!(r#"{{"type": "sankey", "data": {LINKS}}}"#);
    let (text, chart) = render(&spec, 70, 20);
    let plan = chart.plan().unwrap();
    let links = plan.elements.iter().filter(|e| e.mark == 0).count();
    let nodes = plan.elements.iter().filter(|e| e.mark == 1).count();
    assert_eq!((nodes, links), (5, 4));
    for name in ["Coal", "Gas", "Power", "Homes", "Industry"] {
        assert!(text.contains(name), "缺少 {name}：\n{text}");
    }
    // 左列节点标签在节点右侧，右列在左侧。
    // 按字符（列）计数：块字符是多字节的，不能用字节下标。
    let col = |name: &str| -> usize {
        let row = text.lines().find(|l| l.contains(name)).unwrap();
        row[..row.find(name).unwrap()].chars().count()
    };
    assert!(col("Homes") > 40, "{text}");
    assert!(col("Coal") < 10, "{text}");
}

#[test]
fn chord_puts_node_arcs_on_a_circle() {
    let spec = format!(r#"{{"type": "chord", "data": {{"value": {{"links": {LINKS}}}}}}}"#);
    let (text, chart) = render(&spec, 60, 24);
    let plan = chart.plan().unwrap();
    assert!(plan.views[0].kind.polar);
    assert_eq!(plan.elements.iter().filter(|e| e.mark == 1).count(), 5);
    assert!(text.contains("Power") && text.contains("Coal"), "{text}");
}

#[test]
fn force_graph_renders_nodes_and_links() {
    let spec = r#"{"type": "forceGraph", "data": {"value": {
        "nodes": [{"id": "a", "group": 1}, {"id": "b", "group": 1}, {"id": "c", "group": 2}],
        "links": [{"source": "a", "target": "b"}, {"source": "b", "target": "c"}]}}}"#;
    let (text, chart) = render(spec, 40, 12);
    let plan = chart.plan().unwrap();
    assert_eq!(plan.elements.iter().filter(|e| e.mark == 1).count(), 3);
    assert_eq!(text.matches('●').count(), 3, "{text}");
}

#[test]
fn smooth_path_has_horizontal_tangents() {
    let p = smooth_path((0.0, 0.0), (10.0, 5.0));
    assert_eq!(p[0], (0.0, 0.0));
    assert_eq!(*p.last().unwrap(), (10.0, 5.0));
    // 起点附近基本水平。
    assert!(p[1].1.abs() < 0.2 && p[1].0 > 0.0);
}

#[test]
fn ribbon_polygon_spans_both_ends() {
    let coord = crate::coord::Coordinate::cartesian(0.0, 0.0, 20.0, 10.0);
    let poly = ribbon_polygon(
        &[(0.0, 0.1), (0.0, 0.0), (1.0, 0.9), (1.0, 0.8)],
        &coord,
        false,
    );
    let xs: Vec<f64> = poly.iter().map(|p| p.0).collect();
    assert!(xs.iter().any(|&x| x < 0.01) && xs.iter().any(|&x| x > 19.99));
}

#[test]
fn force_positions_are_deterministic_and_keep_links_short() {
    let links = [(0, 1), (1, 2), (2, 0), (3, 4)];
    let layout = crate::opt! {};
    let a = force_positions(6, &links, &layout);
    assert_eq!(a, force_positions(6, &links, &layout));
    let d = |i: usize, j: usize| ((a[i].0 - a[j].0).powi(2) + (a[i].1 - a[j].1).powi(2)).sqrt();
    assert!(d(0, 1) < d(0, 5), "相连的节点比孤立节点更近");
    let disjoint = force_positions(6, &links, &crate::opt! {"joint" => false});
    assert!(disjoint.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
}
