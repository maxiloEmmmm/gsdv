use crate::{Chart, ChartState};
use std::time::Instant;

fn render(spec: &str, w: u16, h: u16) -> (String, Chart) {
    let mut chart = Chart::from_json(spec).expect("spec 合法");
    let text = chart
        .render(w, h, &ChartState::default(), Instant::now())
        .to_plain();
    (text, chart)
}

const FLARE: &str = r#"{"name": "flare", "children": [
  {"name": "analytics", "children": [
    {"name": "cluster", "value": 300}, {"name": "graph", "value": 200}]},
  {"name": "animate", "children": [
    {"name": "Easing", "value": 400}, {"name": "Tween", "value": 100}]},
  {"name": "data", "value": 150}
]}"#;

#[test]
fn treemap_draws_leaves_with_labels_inside() {
    let spec = format!(
        r#"{{"type": "treemap", "data": {{"value": {FLARE}}}, "encode": {{"value": "value"}}}}"#
    );
    let (text, chart) = render(&spec, 60, 20);
    let plan = chart.plan().unwrap();
    assert_eq!(plan.elements.len(), 5, "默认只画叶子");
    assert!(
        text.contains("Easing") && text.contains("cluster"),
        "{text}"
    );
    // 图例按第一层祖先着色。
    assert!(text.contains("analytics") && text.contains("animate"));
}

#[test]
fn treemap_drill_down_shows_first_layer_only() {
    let spec = format!(
        r#"{{"type": "treemap", "data": {{"value": {FLARE}}}, "encode": {{"value": "value"}},
            "interaction": {{"treemapDrillDown": true}}}}"#
    );
    let (_, chart) = render(&spec, 60, 20);
    assert_eq!(chart.plan().unwrap().elements.len(), 3);
}

#[test]
fn treemap_accepts_flat_rows_with_dotted_names() {
    let spec = r#"{"type": "treemap", "data": [
        {"name": "f"}, {"name": "f.a"}, {"name": "f.a.x", "size": 5},
        {"name": "f.a.y", "size": 3}, {"name": "f.b", "size": 4}],
      "encode": {"value": "size"}}"#;
    let (_, chart) = render(spec, 40, 12);
    assert_eq!(chart.plan().unwrap().elements.len(), 3);
}

#[test]
fn pack_draws_round_circles_in_the_middle() {
    let spec = format!(
        r#"{{"type": "pack", "data": {{"value": {FLARE}}}, "encode": {{"value": "value"}}}}"#
    );
    let (_, chart) = render(&spec, 80, 20);
    let plan = chart.plan().unwrap();
    assert_eq!(plan.elements.len(), 8, "所有层级的节点");
    let root = &plan.elements[0];
    let (x0, y0, x1, y1) = root.bbox;
    // 等比：宽（格）约为高（行）的两倍；水平居中。
    assert!(
        ((x1 - x0) / (y1 - y0) - 2.0).abs() < 0.05,
        "{:?}",
        root.bbox
    );
    assert!(((x0 + x1) / 2.0 - 40.0).abs() < 1.0);
}

#[test]
fn partition_stacks_children_on_top_of_parents() {
    let spec = format!(
        r#"{{"type": "partition", "data": {{"value": [{FLARE}]}}, "encode": {{"value": "value"}},
            "labels": [{{"text": "name", "position": "left"}}]}}"#
    );
    let (text, chart) = render(&spec, 60, 16);
    let plan = chart.plan().unwrap();
    assert_eq!(plan.elements.len(), 8);
    let root = &plan.elements[0];
    let child = &plan.elements[1];
    assert!(
        child.bbox.3 <= root.bbox.1 + 0.5,
        "子节点在父节点上方（火焰图）"
    );
    assert!(
        text.contains("flare") && text.contains("analytics"),
        "{text}"
    );
    assert!(text.contains("Time/Order"));
}

#[test]
fn tree_links_every_child_to_its_parent() {
    let spec = format!(
        r#"{{"type": "tree", "data": {{"value": {FLARE}}}, "coordinate": {{"transform": [{{"type": "transpose"}}]}},
            "style": {{"labelText": {{"expr": "d.data.name"}}, "labelPosition": "right"}}}}"#
    );
    let (text, chart) = render(&spec, 60, 16);
    let plan = chart.plan().unwrap();
    let links = plan.elements.iter().filter(|e| e.mark == 0).count();
    let nodes = plan.elements.iter().filter(|e| e.mark == 1).count();
    assert_eq!((links, nodes), (7, 8));
    assert!(text.contains("Tween"), "{text}");
}

#[test]
fn hsl_colors_parse_for_scale_ranges() {
    assert_eq!(
        crate::color::Rgb::parse("hsl(0, 100%, 50%)"),
        Some(crate::color::Rgb(255, 0, 0))
    );
    assert_eq!(
        crate::color::Rgb::parse("hsl(120,100%,25%)"),
        Some(crate::color::Rgb(0, 128, 0))
    );
}

#[test]
fn sunburst_drops_the_root_and_colours_by_first_level_ancestor() {
    let spec = format!(r#"{{"type": "sunburst", "data": {{"value": {FLARE}}}}}"#);
    let (_, chart) = render(&spec, 60, 24);
    let plan = chart.plan().unwrap();
    // 7 个非根节点：analytics、animate、data 与 4 个叶子。
    assert_eq!(plan.elements.len(), 7);
    assert!(plan.views[0].kind.polar);
    let color_of = |path: &str| {
        plan.elements
            .iter()
            .find(|e| e.key.ends_with(path))
            .map(|e| e.color)
            .unwrap_or_else(|| panic!("缺 {path}"))
    };
    assert_eq!(
        color_of("analytics / cluster"),
        color_of("analytics / graph")
    );
    assert_ne!(
        color_of("analytics / cluster"),
        color_of("animate / Easing")
    );
    // 深一层更透明（0.85^depth）。
    let opacity = |path: &str| {
        plan.elements
            .iter()
            .find(|e| e.key.ends_with(path))
            .unwrap()
            .opacity
    };
    assert!(opacity("analytics / cluster") < opacity("/analytics"));
}

#[test]
fn sunburst_fill_opacity_callback_is_encoded_per_node() {
    // G2 sunburst-style：`fillOpacity: (d) => d.fillOpacity` 逐节点取透明度。
    let spec = format!(
        r#"{{"type": "sunburst", "data": {{"value": {FLARE}}}, "encode": {{"value": "value"}},
            "style": {{"fillOpacity": {{"expr": "d[\"fillOpacity\"]"}}}}}}"#
    );
    let (_, chart) = render(&spec, 60, 24);
    let plan = chart.plan().unwrap();
    let opacity = |path: &str| {
        plan.elements
            .iter()
            .find(|e| e.key.ends_with(path))
            .unwrap()
            .opacity
    };
    assert!(opacity("analytics / cluster") < opacity("/analytics"));
}

#[test]
fn sunburst_pattern_fill_object_survives_expansion() {
    let spec = format!(
        r#"{{"type": "sunburst", "data": {{"value": {FLARE}}}, "encode": {{"value": "value"}},
            "style": {{"fill": {{"__object": {{"image": {{"__object": {{"type": {{"expr": "'lines'"}},
              "backgroundColor": {{"expr": "['#e8c1a0', '#f47560'][i % 2]"}}, "stroke": {{"expr": "'#61cdbb'"}}}}}},
              "repetition": {{"expr": "'repeat'"}}}}, "spread": false}}}}}}"#
    );
    let (_, chart) = render(&spec, 60, 24);
    let plan = chart.plan().unwrap();
    assert!(!plan.elements.is_empty());
    assert!(plan.elements.iter().all(|e| e.texture.is_some()));
}

#[test]
fn hierarchy_sort_reads_converted_comparator_params() {
    use super::sort_desc;
    use crate::opts::Opt;
    // 转换工具把 `(a, b) => b.value - a.value` 写成 `i.value - d.value`。
    assert_eq!(sort_desc(&Opt::from("i.value - d.value")), Some(true));
    assert_eq!(sort_desc(&Opt::from("d.value - i.value")), Some(false));
    assert_eq!(
        sort_desc(&Opt::from("(a, b) => b.value - a.value")),
        Some(true)
    );
    assert_eq!(sort_desc(&Opt::from("a.value - b.value")), Some(false));
}
