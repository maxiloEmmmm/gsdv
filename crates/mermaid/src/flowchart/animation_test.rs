use diagram::diag::Diagnostic;
use diagram::flowchart::Flowchart;
use diagram::geom::{Geometry, Role};
use diagram::metrics::PixelMetrics;
use diagram::term::TermDiagram;
use diagram::{Diagram, LayoutOptions, Parsed};
use vizshape::motion::{Flow, Motion};

/// 解析 flowchart，返回模型与警告。
fn chart(src: &str) -> (Flowchart, Vec<Diagnostic>) {
    let p = crate::parse(src).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let Diagram::Flowchart(f) = p.diagram else {
        panic!("不是 flowchart")
    };
    (f, p.warnings)
}

/// GUI 几何（像素）。
fn gui(p: &Parsed) -> Geometry {
    diagram::layout(p, &PixelMetrics::new(16.0), &LayoutOptions::default()).expect("layout")
}

/// 字符串表。
fn strs(v: &[std::sync::Arc<str>]) -> Vec<&str> {
    v.iter().map(|s| &**s).collect()
}

/// mermaid `animation: fast`。
const FAST: Flow = Flow {
    dash: [9.0, 5.0],
    speed: 45.0,
};

/// mermaid `animation: slow`。
const SLOW: Flow = Flow {
    dash: [9.0, 5.0],
    speed: 18.0,
};

#[test]
fn animate_and_animation_become_edge_flows() {
    let (f, w) = chart(
        "flowchart LR\n  A e1@--> B\n  B e2@--> C\n  C e3@--> D\n  D e4@--> A\n  e1@{ animate: true }\n  e2@{ animation: slow }\n  e3@{ animate: true, animation: slow }\n  e4@{ animate: false }",
    );
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(f.flows, vec![(0, FAST), (1, SLOW), (2, SLOW)]);
    // 后写的覆盖：先开再关。
    let (f, _) =
        chart("flowchart LR\n  A e1@--> B\n  e1@{ animate: true }\n  e1@{ animate: false }");
    assert!(f.flows.is_empty());
    // `animation: fast` 与引号写法。
    let (f, _) = chart("flowchart LR\n  A e1@--> B\n  e1@{ animation: \"fast\", curve: linear }");
    assert_eq!(f.flows, vec![(0, FAST)]);
}

#[test]
fn bad_animation_values_warn_on_their_line() {
    let (f, w) = chart(
        "flowchart LR\n  A e1@--> B\n  e1@{ animation: medium }\n  e1@{ animate: yes, wiggle: 1 }",
    );
    assert!(f.flows.is_empty());
    let line = |needle: &str| {
        w.iter()
            .find(|d| d.message.contains(needle))
            .unwrap_or_else(|| panic!("没有 `{needle}`：{w:?}"))
            .line
    };
    assert_eq!(line("edge animation `medium`"), 3);
    assert_eq!(line("`animate: yes`"), 4);
    assert_eq!(line("ignored: wiggle"), 4);
    assert!(
        !w.iter().any(|d| d.message.contains("ignored: animat")),
        "{w:?}"
    );
}

#[test]
fn node_animate_properties_stay_quietly_ignored() {
    let (f, w) = chart("flowchart LR\n  A@{ shape: rect, animate: true, animation: fast } --> B");
    assert!(w.is_empty(), "{w:?}");
    assert!(f.flows.is_empty());
}

#[test]
fn edge_ids_follow_mermaid_defaults_and_stay_unique() {
    let (f, _) = chart(
        "flowchart LR\n  A --> B\n  A --> B\n  A --> B\n  A e1@--> C\n  A e1@--> D\n  subgraph S\n    X\n  end\n  X --> S\n  A L_A_E_0@--> B\n  A --> E",
    );
    let ids: Vec<&str> = f.edges.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "L_A_B_0",
            "L_A_B_2",
            "L_A_B_3",
            "e1",
            "L_A_D_0",
            "L_X_S_0",
            "L_A_E_0",
            "L_A_E_0_2"
        ]
    );
}

#[test]
fn a_shared_edge_id_belongs_to_the_first_edge() {
    let (f, _) = chart("flowchart LR\n  A & B e1@--> C\n  e1@{ animate: true }");
    let ids: Vec<&str> = f.edges.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["e1", "L_B_C_0"]);
    assert_eq!(f.flows, vec![(0, FAST)]);
}

#[test]
fn geometry_carries_keys_flows_and_the_mermaid_motion() {
    let src = "flowchart LR\n  subgraph G\n    A e1@--> B\n  end\n  B --> C\n  C ~~~ A\n  C e9@--> D\n  e1@{ animate: true }\n  e9@{ animation: slow }";
    let p = crate::parse(src).unwrap();
    let g = gui(&p);
    assert_eq!(strs(&g.keys.nodes), ["A", "B", "C", "D"]);
    assert_eq!(strs(&g.keys.edges), ["e1", "L_B_C_0", "L_C_A_0", "e9"]);
    assert_eq!(strs(&g.keys.clusters), ["G"]);
    assert_eq!(g.flows, vec![(0, FAST), (3, SLOW)]);
    assert_eq!(g.motion.as_deref(), Some(&Motion::mermaid_default()));
    for prim in &g.prims {
        let role = prim.role();
        if matches!(
            role,
            Role::Node(_) | Role::Edge(_) | Role::EdgeLabel(_) | Role::Cluster(_)
        ) {
            assert!(g.keys.of(role).is_some(), "{role:?}");
        }
    }
    // 字符格：每列 8px，虚线至少 1 格。
    let mut t = TermDiagram::new(p);
    let cells = t.geometry(0).unwrap().clone();
    assert_eq!(cells.keys, g.keys);
    assert_eq!(
        cells.flows,
        vec![
            (
                0,
                Flow {
                    dash: [1.0, 1.0],
                    speed: 45.0 / 8.0
                }
            ),
            (
                3,
                Flow {
                    dash: [1.0, 1.0],
                    speed: 18.0 / 8.0
                }
            )
        ]
    );
    assert!(cells.motion.is_some());
}

#[test]
fn invisible_edges_do_not_flow() {
    let p = crate::parse("flowchart LR\n  A e1@~~~ B\n  e1@{ animate: true }").unwrap();
    let Diagram::Flowchart(f) = &p.diagram else {
        unreachable!()
    };
    assert_eq!(f.flows, vec![(0, FAST)]);
    assert!(gui(&p).flows.is_empty());
}

#[test]
fn sequence_diagrams_get_the_mermaid_motion() {
    let p = crate::parse("sequenceDiagram\n  A->>B: hi").unwrap();
    let g = gui(&p);
    let m = g.motion.as_deref().expect("有过渡");
    assert_eq!(m, &Motion::mermaid_default());
    assert!(!m.initial_enter);
}
