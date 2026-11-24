use super::*;
use crate::diag::{Limits, WarningKind};
use crate::geom::{Geometry, Prim, Rect, Role};
use crate::metrics::{CellMetrics, PixelMetrics};
use crate::{Diagram, LayoutOptions, Parsed, TermDiagram, check};

fn parse_ok(src: &str) -> (Flowchart, Vec<crate::diag::Diagnostic>) {
    let p = crate::parse(src).unwrap_or_else(|e| panic!("{e}\n{src}"));
    match p.diagram {
        Diagram::Flowchart(f) => (f, p.warnings),
        _ => panic!("不是 flowchart"),
    }
}

fn chart(src: &str) -> Flowchart {
    parse_ok(src).0
}

fn id_of(f: &Flowchart, e: EndRef) -> String {
    match e {
        EndRef::Node(n) => f.nodes[n].id.clone(),
        EndRef::Cluster(c) => format!("[{}]", f.clusters[c].id),
    }
}

fn edges(f: &Flowchart) -> Vec<(String, String)> {
    f.edges
        .iter()
        .map(|e| (id_of(f, e.from), id_of(f, e.to)))
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

// ---- 解析 ----

#[test]
fn directions_and_graph_alias() {
    for (src, d) in [
        ("flowchart TB\nA", Direction::TB),
        ("flowchart TD\nA", Direction::TB),
        ("graph BT\nA", Direction::BT),
        ("graph LR;A", Direction::LR),
        ("flowchart RL\nA", Direction::RL),
        ("flowchart\nA", Direction::TB),
    ] {
        assert_eq!(chart(src).direction, d, "{src}");
    }
}

#[test]
fn classic_node_shapes() {
    use crate::geom::NodeShape::*;
    let f = chart(
        "flowchart TD\na[r]\nb(round)\nc([stadium])\nd[[sub]]\ne[(cyl)]\nf((circle))\ng(((dbl)))\nh>asym]\ni{rhombus}\nj{{hex}}\nk[/lean r/]\nl[\\lean l\\]\nm[/trap\\]\nn[\\trap alt/]",
    );
    let shapes: Vec<_> = f.nodes.iter().map(|n| n.shape).collect();
    assert_eq!(
        shapes,
        vec![
            Rect,
            Round,
            Stadium,
            Subroutine,
            Cylinder,
            Circle,
            DoubleCircle,
            Asymmetric,
            Diamond,
            Hexagon,
            LeanRight,
            LeanLeft,
            Trapezoid,
            TrapezoidTop
        ]
    );
    assert_eq!(f.node("i").unwrap().label.text(), "rhombus");
}

#[test]
fn new_shape_syntax_with_label_and_alias() {
    use crate::geom::NodeShape::*;
    let (f, w) = parse_ok(
        "flowchart LR\nA@{ shape: diam, label: \"Decide\" }\nB@{ shape: db }\nC[Hi]@{ shape: circle }\nD@{ shape: nope }",
    );
    assert_eq!(f.node("A").unwrap().shape, Diamond);
    assert_eq!(f.node("A").unwrap().label.text(), "Decide");
    assert_eq!(f.node("B").unwrap().shape, Cylinder);
    assert_eq!(f.node("C").unwrap().shape, Circle);
    assert_eq!(f.node("C").unwrap().label.text(), "Hi");
    assert_eq!(f.node("D").unwrap().shape, Rect);
    assert!(
        w.iter()
            .any(|d| d.kind == WarningKind::Degraded && d.message.contains("nope"))
    );
}

#[test]
fn edge_kinds_markers_and_lengths() {
    use crate::geom::{LineKind as L, Marker as M};
    let f = chart(
        "flowchart LR\nA-->B\nA---C\nA-.->D\nA==>E\nA--oF\nA--xG\nA<-->H\nA--->I\nA-...->J\nA====>K\nA~~~L\nA o--o M\nA x--x N",
    );
    let got: Vec<_> = f
        .edges
        .iter()
        .map(|e| (e.kind, e.start, e.end, e.length))
        .collect();
    assert_eq!(
        got,
        vec![
            (L::Solid, M::None, M::Arrow, 1),
            (L::Solid, M::None, M::None, 1),
            (L::Dotted, M::None, M::Arrow, 1),
            (L::Thick, M::None, M::Arrow, 1),
            (L::Solid, M::None, M::Circle, 1),
            (L::Solid, M::None, M::Cross, 1),
            (L::Solid, M::Arrow, M::Arrow, 1),
            (L::Solid, M::None, M::Arrow, 2),
            (L::Dotted, M::None, M::Arrow, 3),
            (L::Thick, M::None, M::Arrow, 3),
            (L::Invisible, M::None, M::None, 1),
            (L::Solid, M::Circle, M::Circle, 1),
            (L::Solid, M::Cross, M::Cross, 1),
        ]
    );
}

#[test]
fn edge_labels_in_both_forms() {
    let f = chart(
        "flowchart TD\nA-- text -->B\nB-->|pipe text|C\nC-. dotted .->D\nD== thick ==>E\nE-->|\"quoted\"|F",
    );
    let labels: Vec<String> = f
        .edges
        .iter()
        .map(|e| e.label.as_ref().map(|l| l.text()).unwrap_or_default())
        .collect();
    assert_eq!(
        labels,
        vec!["text", "pipe text", "dotted", "thick", "quoted"]
    );
    assert_eq!(
        edges(&f),
        pairs(&[("A", "B"), ("B", "C"), ("C", "D"), ("D", "E"), ("E", "F")])
    );
}

#[test]
fn chaining_and_ampersand_expand_to_all_pairs() {
    let f = chart("flowchart TD\nA --> B --> C\na & b --> c & d");
    assert_eq!(
        edges(&f),
        pairs(&[
            ("A", "B"),
            ("B", "C"),
            ("a", "c"),
            ("a", "d"),
            ("b", "c"),
            ("b", "d")
        ])
    );
}

#[test]
fn subgraphs_nest_with_titles_and_directions() {
    let f = chart(
        "flowchart TB\nc1-->a2\nsubgraph one [First one]\n  a1-->a2\n  subgraph inner\n    direction LR\n    x-->y\n  end\nend\nsubgraph \"Quoted title\"\n  q\nend\nsubgraph three words here\n  z\nend",
    );
    let one = f.clusters.iter().position(|c| c.id == "one").unwrap();
    let inner = f.clusters.iter().position(|c| c.id == "inner").unwrap();
    assert_eq!(f.clusters[one].title.text(), "First one");
    assert_eq!(f.clusters[inner].parent, Some(one));
    assert_eq!(f.clusters[inner].direction, Some(Direction::LR));
    let n = |id: &str| f.nodes.iter().position(|n| n.id == id).unwrap();
    // a2 先在外面出现，后来在 one 里被提到：归 one。
    assert_eq!(f.node_cluster[n("a2")], Some(one));
    assert_eq!(f.node_cluster[n("c1")], None);
    assert_eq!(f.node_cluster[n("x")], Some(inner));
    assert!(f.clusters.iter().any(|c| c.title.text() == "Quoted title"));
    assert!(f.clusters.iter().any(|c| c.id == "three words here"));
}

#[test]
fn edges_to_subgraph_ids_attach_to_the_cluster() {
    let f = chart("flowchart LR\nsubgraph S\n a\nend\nb --> S\nS --> c");
    assert_eq!(edges(&f), pairs(&[("b", "[S]"), ("[S]", "c")]));
    assert!(f.node("S").is_none());
}

#[test]
fn comments_semicolons_and_keywords_inside_ids() {
    let f = chart("graph TD;\n%% a comment\nA-->B; B-->C %% trailing\nendpoint-->styled");
    assert_eq!(
        edges(&f),
        pairs(&[("A", "B"), ("B", "C"), ("endpoint", "styled")])
    );
}

#[test]
fn class_def_class_triple_colon_and_style() {
    use crate::style::Rgb;
    let f = chart(
        "flowchart LR\nclassDef green fill:#9f6,stroke:#333,stroke-width:2px\nclassDef default color:#111\nA:::green --> B\nclass B green\nstyle A fill:#f9f,stroke-dasharray: 5 5",
    );
    let a = f.node("A").unwrap();
    assert_eq!(a.style.fill, Some(Rgb(0xff, 0x99, 0xff)));
    assert_eq!(a.style.stroke, Some(Rgb(0x33, 0x33, 0x33)));
    assert_eq!(a.style.color, Some(Rgb(0x11, 0x11, 0x11)));
    assert!(a.style.dash.is_some());
    assert_eq!(f.node("B").unwrap().style.fill, Some(Rgb(0x99, 0xff, 0x66)));
}

#[test]
fn link_style_by_index_and_default() {
    use crate::style::Rgb;
    let (f, w) = parse_ok(
        "flowchart LR\nA-->B\nB-->C\nlinkStyle default stroke:#00f\nlinkStyle 1 stroke:#f00,color:red\nlinkStyle 9 stroke:#0f0",
    );
    assert_eq!(f.edges[0].style.stroke, Some(Rgb(0, 0, 255)));
    assert_eq!(f.edges[1].style.stroke, Some(Rgb(255, 0, 0)));
    assert_eq!(f.edges[1].style.color, Some(Rgb(255, 0, 0)));
    assert!(w.iter().any(|d| d.message.contains("linkStyle 9")));
}

#[test]
fn markdown_strings_and_cjk_labels() {
    let f = chart(
        "flowchart LR\nA[\"`**粗体** 和 _斜体_\n第二行`\"] --> B[中文节点]\nB -->|\"`标签`\"| C",
    );
    let a = f.node("A").unwrap();
    assert_eq!(a.label.line_texts(), vec!["粗体 和 斜体", "第二行"]);
    assert!(a.label.lines[0][0].bold);
    assert_eq!(f.node("B").unwrap().label.text(), "中文节点");
    assert_eq!(f.edges[1].label.as_ref().unwrap().text(), "标签");
}

#[test]
fn click_is_ignored_with_a_warning() {
    let (f, w) =
        parse_ok("flowchart LR\nA-->B\nclick A callback \"Tooltip\"\nclick B \"https://x\" _blank");
    assert_eq!(f.edges.len(), 1);
    assert_eq!(
        w.iter()
            .filter(|d| d.kind == WarningKind::Ignored && d.message.contains("click"))
            .count(),
        2
    );
}

#[test]
fn unknown_lines_warn_and_continue() {
    let (f, w) = parse_ok("flowchart LR\nA-->B\n??? what\nB-->C");
    assert_eq!(f.edges.len(), 2);
    let d = w.iter().find(|d| d.kind == WarningKind::Unknown).unwrap();
    assert_eq!((d.line, d.col), (3, 1));
}

#[test]
fn unclosed_bracket_is_an_error_with_position_and_hint() {
    let e = crate::parse("flowchart LR\n  A[oops --> B").unwrap_err();
    let d = e.diagnostic();
    assert_eq!((d.line, d.col), (2, 4));
    assert!(d.message.contains("never closes"));
    assert!(d.hint.as_deref().unwrap().contains("]"));
}

#[test]
fn end_without_subgraph_and_unclosed_subgraph_warn() {
    let (_, w) = parse_ok("flowchart LR\nA\nend\nsubgraph S\nB");
    assert!(
        w.iter()
            .any(|d| d.message.contains("without an open subgraph"))
    );
    assert!(w.iter().any(|d| d.message.contains("not closed")));
}

// ---- 上限 ----

#[test]
fn huge_input_fails_fast_with_an_error() {
    let mut src = String::from("flowchart LR\n");
    for i in 0..3000 {
        src.push_str(&format!("n{i} --> n{}\n", i + 1));
    }
    let t = std::time::Instant::now();
    let e = crate::parse(&src).unwrap_err();
    assert!(e.to_string().contains("nodes"), "{e}");
    assert!(t.elapsed().as_millis() < 500);
    let big = "flowchart LR\n".to_string() + &"A-->B\n".repeat(60_000);
    assert!(
        crate::parse(&big)
            .unwrap_err()
            .to_string()
            .contains("byte limit")
    );
}

#[test]
fn deep_nesting_fails_fast_with_an_error() {
    let mut src = String::from("flowchart LR\n");
    for i in 0..10_000 {
        src.push_str(&format!("subgraph s{i}\n"));
    }
    let t = std::time::Instant::now();
    let e = crate::parse(&src).unwrap_err();
    assert!(e.to_string().contains("nested deeper"), "{e}");
    assert!(t.elapsed().as_millis() < 500);
}

#[test]
fn edge_count_limit() {
    let limits = Limits {
        max_edges: 10,
        ..Limits::default()
    };
    let src = "flowchart LR\na & b & c & d --> e & f & g";
    let e = crate::parse_with(src, &limits).unwrap_err();
    assert!(e.to_string().contains("edges"));
}

#[test]
fn long_edge_chains_hit_the_layout_budget_not_the_clock() {
    let mut src = String::from("flowchart TD\n");
    for i in 0..400 {
        src.push_str(&format!("n{i} ----------> n{}\n", i + 1));
        src.push_str(&format!("n0 ----------> n{}\n", i + 1));
    }
    let parsed = crate::parse(&src).unwrap();
    let opts = LayoutOptions {
        limits: Limits {
            max_layout_nodes: 5_000,
            ..Limits::default()
        },
        ..LayoutOptions::default()
    };
    let t = std::time::Instant::now();
    let r = crate::layout(&parsed, &CellMetrics::comfortable(), &opts);
    assert!(r.is_err());
    assert!(t.elapsed().as_millis() < 2_000);
}

// ---- 布局不变量 ----

fn lay(src: &str) -> (Flowchart, Geometry) {
    let parsed: Parsed = crate::parse(src).unwrap();
    let g = crate::layout(
        &parsed,
        &CellMetrics::comfortable(),
        &LayoutOptions::default(),
    )
    .unwrap();
    let Diagram::Flowchart(f) = parsed.diagram else {
        unreachable!()
    };
    (f, g)
}

fn node_rects(g: &Geometry) -> std::collections::HashMap<usize, Rect> {
    g.prims
        .iter()
        .filter_map(|p| match p {
            Prim::Shape {
                rect,
                role: Role::Node(n),
                ..
            } => Some((*n, *rect)),
            _ => None,
        })
        .collect()
}

const SAMPLE: &str = "flowchart DIR
    A[Start] --> B{Is it?}
    B -->|Yes| C[OK]
    C --> D[Rethink]
    D --> B
    B ---->|No| E[End]
    subgraph S [Group]
      C
      D
    end
    E --> E";

#[test]
fn layers_follow_the_direction() {
    for dir in ["TB", "BT", "LR", "RL"] {
        let (f, g) = lay(&SAMPLE.replace("DIR", dir));
        let r = node_rects(&g);
        let n = |id: &str| f.nodes.iter().position(|n| n.id == id).unwrap();
        let (a, b) = (r[&n("A")], r[&n("B")]);
        match dir {
            "TB" => assert!(a.bottom() <= b.y, "{dir}"),
            "BT" => assert!(b.bottom() <= a.y, "{dir}"),
            "LR" => assert!(a.right() <= b.x, "{dir}"),
            _ => assert!(b.right() <= a.x, "{dir}"),
        }
        let issues = check::flowchart_issues(&f, &g);
        assert!(issues.is_empty(), "{dir}: {issues:?}");
    }
}

#[test]
fn invariants_hold_in_cells_and_pixels() {
    let src = "flowchart TB
      subgraph outer
        subgraph left
          a1 --> a2
        end
        subgraph right
          direction LR
          b1 --> b2
        end
        a2 --> b1
      end
      x --> a1
      b2 --> y
      x --> outer
      y -.-> x
      a1 & a2 --> z((z))";
    let parsed = crate::parse(src).unwrap();
    let Diagram::Flowchart(f) = &parsed.diagram else {
        unreachable!()
    };
    for (name, g) in [
        (
            "cells",
            crate::layout(
                &parsed,
                &CellMetrics::comfortable(),
                &LayoutOptions::default(),
            )
            .unwrap(),
        ),
        (
            "compact",
            crate::layout(&parsed, &CellMetrics::compact(), &LayoutOptions::default()).unwrap(),
        ),
        (
            "pixels",
            crate::layout(&parsed, &PixelMetrics::new(14.0), &LayoutOptions::default()).unwrap(),
        ),
    ] {
        let issues = check::flowchart_issues(f, &g);
        assert!(issues.is_empty(), "{name}: {issues:?}");
    }
}

#[test]
fn edges_attach_to_node_borders_and_cells_are_on_the_grid() {
    let (f, g) = lay("flowchart LR\nA-->B & C & D\nB-->E\nC-->E\nD-->E");
    assert!(check::flowchart_issues(&f, &g).is_empty());
    for p in &g.prims {
        match p {
            Prim::Shape { rect, .. } => {
                for v in [rect.x, rect.y, rect.w, rect.h] {
                    assert_eq!(v, v.round(), "{rect:?}");
                }
            }
            Prim::Path { points, .. } => {
                for w in points.windows(2) {
                    // 线段中间的格子坐标在格子中心（端点可以在边框上）。
                    let horizontal = w[0].y == w[1].y;
                    let v = if horizontal { w[0].y } else { w[0].x };
                    assert_eq!(v.fract().abs(), 0.5, "{points:?}");
                }
            }
            _ => {}
        }
    }
}

#[test]
fn parallel_tracks_do_not_share_a_row() {
    // A 的三个子节点在下一层散开：横线不能叠在同一行同一段上。
    let (_, g) = lay("flowchart TD\nA-->X\nA-->Y\nA-->Z\nB-->X\nB-->Z\nC-->Y");
    let mut segs: Vec<(f64, f64, f64)> = Vec::new();
    for p in &g.prims {
        if let Prim::Path { points, .. } = p {
            for w in points.windows(2) {
                if w[0].y == w[1].y && w[0].x != w[1].x {
                    segs.push((w[0].y, w[0].x.min(w[1].x), w[0].x.max(w[1].x)));
                }
            }
        }
    }
    for i in 0..segs.len() {
        for j in i + 1..segs.len() {
            let (a, b) = (segs[i], segs[j]);
            if a.0 == b.0 {
                assert!(a.2 < b.1 || b.2 < a.1, "{a:?} {b:?}");
            }
        }
    }
}

#[test]
fn renders_without_garbling_at_narrow_widths() {
    let mut d = TermDiagram::new(&SAMPLE.replace("DIR", "LR")).unwrap();
    let wide = d.render(200).unwrap().needed_width;
    let narrow = d.render(30).unwrap();
    assert!(narrow.needed_width <= wide);
    assert_eq!(narrow.grid.width(), narrow.needed_width);
    assert!(!narrow.fits || narrow.needed_width <= 30);
}

#[test]
fn cjk_labels_size_boxes_by_display_width() {
    let (f, g) = lay("flowchart LR\nA[中文标签] --> B[ab]");
    let r = node_rects(&g);
    let a = f.nodes.iter().position(|n| n.id == "A").unwrap();
    // 4 个汉字 = 8 列，加左右边框与留白。
    assert!(r[&a].w >= 12.0);
    let text = TermDiagram::new("flowchart LR\nA[中文标签] --> B[ab]")
        .unwrap()
        .render(100)
        .unwrap()
        .grid
        .to_plain();
    assert!(text.contains("│ 中文标签 ├─"), "{text}");
}

#[test]
fn layout_is_deterministic() {
    let src = SAMPLE.replace("DIR", "TB");
    let a = lay(&src).1;
    let b = lay(&src).1;
    assert_eq!(a, b);
}

#[test]
fn isolated_subgraphs_alternate_direction_like_mermaid() {
    // mermaid 语料 flowchart/098：`two` 与外面没有边，方向与父图交替（TB → LR）；
    // `one` / `three` 有边进出，沿用父图方向。
    let src = "flowchart TB\n c1-->a2\n subgraph one\n a1-->a2\n end\n subgraph two\n b1-->b2\n end\n subgraph three\n c1-->c2\n end";
    let (f, g) = lay(src);
    let r = node_rects(&g);
    let n = |id: &str| r[&f.nodes.iter().position(|n| n.id == id).unwrap()];
    assert!(n("b1").right() <= n("b2").x, "two 横排");
    assert!(n("a1").bottom() <= n("a2").y, "one 竖排");
    assert!(n("c1").bottom() <= n("c2").y, "three 竖排");
    // 显式 direction 优先；父图是 LR 时交替成 TB。
    let (f, g) =
        lay("flowchart LR\n subgraph s\n x-->y\n end\n subgraph t\n direction LR\n p-->q\n end");
    let r = node_rects(&g);
    let n = |id: &str| r[&f.nodes.iter().position(|n| n.id == id).unwrap()];
    assert!(n("x").bottom() <= n("y").y, "s 交替成 TB");
    assert!(n("p").right() <= n("q").x, "t 用自己的 LR");
}
