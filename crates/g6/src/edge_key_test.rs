use super::edge_keys;
use diagram::geom::{Geometry, Prim, Role};
use diagram::metrics::PixelMetrics;
use diagram::network::Network;
use diagram::term::TermDiagram;
use diagram::{Diagram, LayoutOptions, Parsed};
use serde_json::{Value, json};
use std::collections::HashMap;
use vizshape::motion::{Flow, Pulse};

/// 解析（带折叠覆盖）。
fn parse_state(options: &Value, collapsed: &[(&str, bool)]) -> Parsed {
    let overrides = crate::Overrides {
        collapsed: collapsed
            .iter()
            .map(|(k, v)| (k.to_string(), *v))
            .collect::<HashMap<_, _>>(),
        default_dark: false,
    };
    crate::parse_state(&options.to_string(), &crate::Limits::default(), &overrides).expect("parses")
}

/// 模型。
fn network(p: &Parsed) -> &Network {
    let Diagram::Network(n) = &p.diagram else {
        panic!("不是节点-边图")
    };
    n
}

/// GUI 几何（像素）。
fn gui(p: &Parsed) -> Geometry {
    diagram::layout(p, &PixelMetrics::new(14.0), &LayoutOptions::default()).expect("layout")
}

/// 字符串表。
fn strs(v: &[std::sync::Arc<str>]) -> Vec<&str> {
    v.iter().map(|s| &**s).collect()
}

/// 每个 Role 下标都有 id，图元的 Role 与 keys 对得上。
fn assert_roles_have_keys(g: &Geometry) {
    for p in &g.prims {
        let role = p.role();
        if matches!(
            role,
            Role::Node(_) | Role::Edge(_) | Role::EdgeLabel(_) | Role::Cluster(_)
        ) {
            assert!(g.keys.of(role).is_some(), "{role:?} 没有 id：{:?}", g.keys);
        }
    }
}

#[test]
fn missing_edge_ids_follow_g6_and_duplicates_get_a_suffix() {
    let edges = json!([
        {"source": "a", "target": "b"},
        {"source": "a", "target": "b"},
        {"id": "a-b", "source": "x", "target": "y"},
        {"id": "e", "source": 1, "target": 2},
        {"source": 1, "target": 2},
        {"target": "b"}
    ]);
    assert_eq!(
        edge_keys(edges.as_array().unwrap()),
        ["a-b", "a-b#2", "a-b#3", "e", "1-2", "#5"]
    );
}

#[test]
fn keys_flows_and_pulses_line_up_with_roles_after_hidden_elements_are_dropped() {
    let options = json!({
        "data": {
            "nodes": [
                {"id": "a", "style": {"x": 0, "y": 0}},
                {"id": "hidden", "style": {"x": 50, "y": 50, "visibility": "hidden"}},
                {"id": "b", "type": "ripple-circle", "style": {"x": 120, "y": 0}},
                {"id": "c", "style": {"x": 60, "y": 90, "breathe": true}}
            ],
            "edges": [
                {"source": "a", "target": "hidden"},
                {"source": "a", "target": "nowhere"},
                {"source": "a", "target": "b", "type": "ant-line"},
                {"id": "bc", "source": "b", "target": "c", "style": {"flow": -20}}
            ]
        }
    });
    let p = parse_state(&options, &[]);
    let g = gui(&p);
    assert_eq!(strs(&g.keys.nodes), ["a", "b", "c"]);
    assert_eq!(strs(&g.keys.edges), ["a-b", "bc"]);
    assert_eq!(
        g.flows,
        vec![
            (
                0,
                Flow {
                    dash: [10.0, 10.0],
                    speed: 40.0
                }
            ),
            (
                1,
                Flow {
                    dash: [10.0, 10.0],
                    speed: -20.0
                }
            )
        ]
    );
    assert!(matches!(
        g.pulses[..],
        [(1, Pulse::Ripple { .. }), (2, Pulse::Breathe { .. })]
    ));
    assert_eq!(g.motion.as_deref(), network(&p).motion.as_deref());
    assert!(g.motion.is_some());
    assert_roles_have_keys(&g);
    // 流动的边与 Role 的边是同一条：边 0 的折线从 a 连到 b。
    let edge0 = g
        .prims
        .iter()
        .find_map(|p| match p {
            Prim::Path {
                points,
                role: Role::Edge(0),
                ..
            } => Some(points.clone()),
            _ => None,
        })
        .expect("边 0");
    assert!(edge0[0].x < edge0[edge0.len() - 1].x, "a 在左、b 在右");
}

#[test]
fn terminal_geometry_carries_the_same_animation_in_cells() {
    let options = json!({
        "data": {
            "nodes": [
                {"id": "a", "style": {"x": 0, "y": 0}},
                {"id": "b", "type": "breathing-circle", "style": {"x": 200, "y": 0}}
            ],
            "edges": [{"source": "a", "target": "b", "type": "ant-line"}]
        }
    });
    let mut t = TermDiagram::new(parse_state(&options, &[]));
    for (attempt, px_per_col) in [(0, 8.0f32), (4, 16.0)] {
        let g = t.geometry(attempt).expect("layout").clone();
        assert_eq!(strs(&g.keys.nodes), ["a", "b"]);
        assert_eq!(strs(&g.keys.edges), ["a-b"]);
        let [(0, f)] = g.flows[..] else {
            panic!("{:?}", g.flows)
        };
        assert_eq!(f.dash, [(10.0 / px_per_col).round().max(1.0); 2]);
        assert_eq!(f.speed, 40.0 / px_per_col);
        let [(1, Pulse::Breathe { width, period, .. })] = g.pulses[..] else {
            panic!("{:?}", g.pulses)
        };
        assert_eq!((width, period), (20.0 / px_per_col, 1000.0));
        assert!(g.motion.is_some());
        assert_roles_have_keys(&g);
    }
}

#[test]
fn ids_stay_the_same_after_collapsing_a_combo_or_a_tree_node() {
    let options = json!({
        "data": {
            "nodes": [
                {"id": "a", "style": {"x": 0, "y": 0}},
                {"id": "b", "combo": "g", "style": {"x": 100, "y": 0}},
                {"id": "c", "combo": "g", "style": {"x": 100, "y": 60}},
                {"id": "d", "style": {"x": 200, "y": 0}},
                {"id": "e", "style": {"x": 300, "y": 0}}
            ],
            "edges": [
                {"source": "a", "target": "b"},
                {"source": "b", "target": "c"},
                {"source": "a", "target": "d"},
                {"source": "d", "target": "e"}
            ],
            "combos": [{"id": "g"}]
        }
    });
    let open = gui(&parse_state(&options, &[]));
    assert_eq!(strs(&open.keys.nodes), ["a", "b", "c", "d", "e"]);
    assert_eq!(strs(&open.keys.edges), ["a-b", "b-c", "a-d", "d-e"]);
    assert_eq!(strs(&open.keys.clusters), ["g"]);
    // 折叠 combo：b、c 收进 g（画成节点），a-b 改连到 g，b-c 不画；留下的边 id 不变。
    let folded = gui(&parse_state(&options, &[("g", true)]));
    assert_eq!(strs(&folded.keys.nodes), ["a", "d", "e", "g"]);
    assert_eq!(strs(&folded.keys.edges), ["a-b", "a-d", "d-e"]);
    assert_roles_have_keys(&folded);
    // 折叠树节点 d：后代 e 与 d-e 不画，id 表跟着过滤、其余不变。
    let tree = gui(&parse_state(&options, &[("d", true)]));
    assert_eq!(strs(&tree.keys.nodes), ["a", "b", "c", "d"]);
    assert_eq!(strs(&tree.keys.edges), ["a-b", "b-c", "a-d"]);
    assert_roles_have_keys(&tree);
}

#[test]
fn ids_survive_dragging_and_tree_data() {
    let tree = json!({"data": {"id": "r", "children": [{"id": "x"}, {"id": "y", "children": [{"id": "z"}]}]},
                      "layout": {"type": "compact-box"}});
    let p = parse_state(&tree, &[]);
    let g = gui(&p);
    assert_eq!(strs(&g.keys.nodes), ["r", "x", "y", "z"]);
    assert_eq!(strs(&g.keys.edges), ["r-x", "r-y", "y-z"]);
    // 拖动：with_centers 保留 id 与动画。
    let moved = network(&p).with_centers(&[Some((5.0, 5.0))], false);
    let mp = Parsed {
        diagram: Diagram::Network(moved),
        title: None,
        warnings: Vec::new(),
        config: Default::default(),
    };
    let mg = gui(&mp);
    assert_eq!(mg.keys, g.keys);
    assert_eq!(mg.motion, g.motion);
}
