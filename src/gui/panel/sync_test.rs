use super::*;
use serde_json::json;

#[test]
fn object_form_data_keeps_transform_and_replaces_only_value() {
    let spec = json!({"type": "line",
        "data": {"type": "inline", "value": [], "transform": [{"type": "fold", "fields": ["a"]}]}});
    let out = spec_with_rows(&spec, [json!({"a": 1})].into_iter());
    assert_eq!(out["data"]["value"], json!([{"a": 1}]));
    assert_eq!(out["data"]["transform"][0]["type"], "fold");
    assert_eq!(out["data"]["type"], "inline");
}

#[test]
fn array_or_missing_data_becomes_the_row_array() {
    let out = spec_with_rows(&json!({"type": "line"}), [json!({"a": 1})].into_iter());
    assert_eq!(out["data"], json!([{"a": 1}]));
    let out = spec_with_rows(&json!({"data": [{"x": 0}]}), std::iter::empty());
    assert_eq!(out["data"], json!([]));
}

/// 层级 / 图数据（`value` 是对象）不是行：面板图表 tree / treemap / forceGraph / chord
/// 原样保留它，而不是被空行数组覆盖成空图。
#[test]
fn hierarchy_and_graph_values_are_kept_as_is() {
    for value in [
        json!({"name": "app", "children": [{"name": "ui", "value": 1}]}),
        json!({"nodes": [{"id": "a"}], "links": [{"source": "a", "target": "a"}]}),
    ] {
        let spec = json!({"type": "forceGraph", "data": {"value": value.clone()}});
        let out = spec_with_rows(&spec, std::iter::empty());
        assert_eq!(out["data"]["value"], value);
    }
}

#[test]
fn walk_blocks_yields_tree_paths_in_document_order() {
    let mut panels = super::super::model::WorkspacePanels::default();
    let event = super::super::protocol::parse_event(&json!({"op": "layout", "blocks": [
        {"type": "row", "children": [{"type": "md", "text": "a"}, {"id": "x", "type": "log"}]},
        {"type": "md", "text": "b"}]}))
    .unwrap();
    panels.apply(event, "p", None, std::time::Instant::now());
    let panel = panels.panel("p").unwrap();
    let paths = walk_blocks(&panel.blocks)
        .into_iter()
        .map(|(path, _)| path)
        .collect::<Vec<_>>();
    assert_eq!(paths, ["0", "0.0", "0.1", "1"]);
}

#[test]
fn panel_chart_build_enables_stable_colors_and_adopts_in_place() {
    let rows = super::super::model::ChartRows {
        rows: Arc::new([json!({"k": "a", "v": 1})].into_iter().collect()),
        generation: 1,
        total: 1,
    };
    let spec = json!({"type": "interval", "encode": {"x": "k", "y": "v", "color": "k"}});
    let input = PanelChartInput::new(&spec, &rows, Some(10));
    let mut first = build_panel_chart(&input, None).expect("build");
    assert_eq!(first.window(), Some(10));
    let second = build_panel_chart(&input, None).expect("build");
    assert!(adopt_or_new(Some(&mut first), second, 10).is_none());
    let third = build_panel_chart(&input, None).expect("build");
    assert!(adopt_or_new(None, third, 10).is_some());
}

/// 面板里的 tree / forceGraph / chord：构建后的图表真的画出图元（以前数据被转成空表）。
#[test]
fn panel_chart_build_keeps_hierarchy_and_graph_data() {
    let rows = super::super::model::ChartRows {
        rows: Arc::new(VecDeque::new()),
        generation: 1,
        total: 0,
    };
    for spec in [
        json!({"type": "tree", "data": {"value": {"name": "app", "children": [
            {"name": "ui"}, {"name": "core"}]}}}),
        json!({"type": "forceGraph", "data": {"value": {
            "nodes": [{"id": "a"}, {"id": "b"}], "links": [{"source": "a", "target": "b"}]}}}),
        json!({"type": "chord", "data": {"value": {"links": [
            {"source": "a", "target": "b", "value": 2}, {"source": "b", "target": "c", "value": 1}]}}}),
    ] {
        let input = PanelChartInput::new(&spec, &rows, None);
        let mut chart = build_panel_chart(&input, None).expect("build");
        chart.render(
            50,
            12,
            &termchart::ChartState::default(),
            std::time::Instant::now(),
        );
        let marks = chart.plan().map_or(0, |plan| plan.elements.len());
        assert!(marks > 0, "{}: no marks", spec["type"]);
    }
}

#[test]
fn hash_value_distinguishes_structure() {
    assert_ne!(hash_value(&json!({"a": 1})), hash_value(&json!({"a": 2})));
    assert_ne!(hash_value(&json!(["ab"])), hash_value(&json!(["a", "b"])));
    assert_eq!(
        hash_value(&json!({"a": [1]})),
        hash_value(&json!({"a": [1]}))
    );
}
