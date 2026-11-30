use diagram::diag::{Limits, WarningKind};
use diagram::flowchart::*;
use diagram::geom::{Geometry, Prim, Rect, Role};
use diagram::metrics::{CellLayout, PixelMetrics};
use diagram::term::TermDiagram;
use diagram::{Diagram, LayoutOptions, Parsed, check};
use termdiagram::CellMetrics;

fn parse_ok(src: &str) -> (Flowchart, Vec<diagram::diag::Diagnostic>) {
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
    use diagram::geom::Symbol::*;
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
    use diagram::geom::Symbol::*;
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
    use diagram::geom::{LineKind as L, Marker as M};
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
    use diagram::style::Rgb;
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
    use diagram::style::Rgb;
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
    let r = diagram::layout(&parsed, &CellLayout::comfortable(&CellMetrics), &opts);
    assert!(r.is_err());
    assert!(t.elapsed().as_millis() < 2_000);
}

// ---- 布局不变量 ----

fn lay(src: &str) -> (Flowchart, Geometry) {
    let parsed: Parsed = crate::parse(src).unwrap();
    let g = diagram::layout(
        &parsed,
        &CellLayout::comfortable(&CellMetrics),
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
            diagram::layout(
                &parsed,
                &CellLayout::comfortable(&CellMetrics),
                &LayoutOptions::default(),
            )
            .unwrap(),
        ),
        (
            "compact",
            diagram::layout(
                &parsed,
                &CellLayout::compact(&CellMetrics),
                &LayoutOptions::default(),
            )
            .unwrap(),
        ),
        (
            "pixels",
            diagram::layout(&parsed, &PixelMetrics::new(14.0), &LayoutOptions::default()).unwrap(),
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
    let mut d = crate::parse(&SAMPLE.replace("DIR", "LR"))
        .map(TermDiagram::new)
        .unwrap();
    let wide = d.render(200).unwrap().needed_width;
    let narrow = d.render(30).unwrap();
    assert!(narrow.needed_width <= wide);
    // 放不下时画正常间距的第一档（宿主横向浏览），画布不比最窄的一档窄。
    assert!(narrow.grid.width() >= narrow.needed_width);
    assert!(narrow.fits || narrow.attempt == 0);
    assert!(!narrow.fits || narrow.needed_width <= 30);
}

#[test]
fn cjk_labels_size_boxes_by_display_width() {
    let (f, g) = lay("flowchart LR\nA[中文标签] --> B[ab]");
    let r = node_rects(&g);
    let a = f.nodes.iter().position(|n| n.id == "A").unwrap();
    // 4 个汉字 = 8 列，加左右边框与留白。
    assert!(r[&a].w >= 12.0);
    let text = crate::parse("flowchart LR\nA[中文标签] --> B[ab]")
        .map(TermDiagram::new)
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

/// 比 `check` 更严的子图不变量：不属于子图的节点不碰子图框；没有祖先关系的两个子图框不相交。
fn cluster_membership_issues(f: &Flowchart, g: &Geometry) -> Vec<String> {
    let mut node_rect = vec![None; f.nodes.len()];
    let mut cluster_rect = vec![None; f.clusters.len()];
    for p in &g.prims {
        if let Prim::Shape { rect, role, .. } = p {
            match role {
                Role::Node(n) => node_rect[*n] = Some(*rect),
                Role::Cluster(c) => cluster_rect[*c] = Some(*rect),
                _ => {}
            }
        }
    }
    let ancestors = |mut cur: Option<usize>| {
        let mut out = Vec::new();
        while let Some(c) = cur {
            out.push(c);
            cur = f.clusters[c].parent;
        }
        out
    };
    let mut out = Vec::new();
    for (c, cr) in cluster_rect.iter().enumerate() {
        let Some(cr) = cr else { continue };
        for (n, nr) in node_rect.iter().enumerate() {
            let Some(nr) = nr else { continue };
            if !ancestors(f.node_cluster[n]).contains(&c) && cr.overlaps(nr) {
                out.push(format!(
                    "node `{}` is inside subgraph `{}`",
                    f.nodes[n].id, f.clusters[c].id
                ));
            }
        }
        for (d, dr) in cluster_rect.iter().enumerate().skip(c + 1) {
            let Some(dr) = dr else { continue };
            let related = ancestors(Some(d)).contains(&c) || ancestors(Some(c)).contains(&d);
            if !related && cr.overlaps(dr) {
                out.push(format!(
                    "subgraphs `{}` and `{}` overlap",
                    f.clusters[c].id, f.clusters[d].id
                ));
            }
        }
    }
    out
}

/// 语料全量检查（需要 `crates/mermaid/tools/corpus.sh` 生成的语料，手动跑）。
#[test]
#[ignore]
fn corpus_cluster_membership() {
    let mut bad = 0;
    let home = std::env::var("HOME").unwrap_or_default();
    let mut files: Vec<_> =
        std::fs::read_dir(format!("{home}/.cache/gsdv-work/mermaid/corpus/flowchart"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
    files.sort();
    for p in files {
        let src = std::fs::read_to_string(&p).unwrap();
        let Ok(parsed) = crate::parse(&src) else {
            continue;
        };
        let Diagram::Flowchart(f) = &parsed.diagram else {
            continue;
        };
        let cells = CellLayout::comfortable(&CellMetrics);
        let pixels = PixelMetrics::new(14.0);
        for (name, m) in [
            ("cells", &cells as &dyn diagram::metrics::LayoutMetrics),
            ("pixels", &pixels),
        ] {
            let Ok(g) = diagram::layout(&parsed, m, &LayoutOptions::default()) else {
                continue;
            };
            let mut issues = cluster_membership_issues(f, &g);
            issues.extend(check::flowchart_issues(f, &g));
            if !issues.is_empty() {
                bad += 1;
                println!(
                    "{} {name}: {:?}",
                    p.display(),
                    &issues[..issues.len().min(3)]
                );
            }
        }
    }
    assert_eq!(bad, 0);
}

// ---- 复合子图（有边跨过边框的子图）----

/// 三种度量下布局，检查所有不变量，返回字符格（comfortable）的结果。
fn lay_all_metrics(src: &str) -> (Flowchart, Geometry) {
    let parsed = crate::parse(src).unwrap();
    let Diagram::Flowchart(f) = &parsed.diagram else {
        unreachable!()
    };
    let cells = CellLayout::comfortable(&CellMetrics);
    let compact = CellLayout::compact(&CellMetrics);
    let pixels = PixelMetrics::new(14.0);
    let mut first = None;
    for (name, m) in [
        ("cells", &cells as &dyn diagram::metrics::LayoutMetrics),
        ("compact", &compact),
        ("pixels", &pixels),
    ] {
        let g = diagram::layout(&parsed, m, &LayoutOptions::default()).unwrap();
        let mut issues = check::flowchart_issues(f, &g);
        issues.extend(cluster_membership_issues(f, &g));
        if m.spacing().grid {
            issues.extend(check::grid_issues(&g));
        }
        assert!(issues.is_empty(), "{name}: {issues:?}\n{src}");
        first.get_or_insert(g);
    }
    (f.clone(), first.unwrap())
}

fn cluster_rects(f: &Flowchart, g: &Geometry) -> std::collections::HashMap<String, Rect> {
    g.prims
        .iter()
        .filter_map(|p| match p {
            Prim::Shape {
                rect,
                role: Role::Cluster(c),
                ..
            } => Some((f.clusters[*c].id.clone(), *rect)),
            _ => None,
        })
        .collect()
}

const CORPUS_098: &str = "flowchart DIR\n c1-->a2\n subgraph one\n a1-->a2\n end\n subgraph two\n b1-->b2\n end\n subgraph three\n c1-->c2\n end";

#[test]
fn sibling_subgraphs_with_a_cross_edge_sit_side_by_side() {
    // mermaid 语料 flowchart/098：c1 ∈ three → a2 ∈ one。两个子图并排，c1 与 a1 在同一层，
    // 边从侧面进 one，而不是把 one 整个压到 three 下面。
    let (f, g) = lay_all_metrics(&CORPUS_098.replace("DIR", "TB"));
    let r = node_rects(&g);
    let n = |id: &str| r[&f.nodes.iter().position(|n| n.id == id).unwrap()];
    let c = cluster_rects(&f, &g);
    let (one, three) = (c["one"], c["three"]);
    assert!(one.right() <= three.x || three.right() <= one.x, "并排");
    assert!(
        one.y < three.bottom() && three.y < one.bottom(),
        "上下有重叠"
    );
    assert_eq!(n("c1").y + n("c1").h / 2.0, n("a1").y + n("a1").h / 2.0);
    assert!(n("a1").bottom() <= n("a2").y && n("c1").bottom() <= n("c2").y);
    // 先出现的 c1 所在的 three 在左边（mermaid 同样）。
    assert!(three.right() <= one.x);
}

#[test]
fn compound_subgraphs_follow_left_right_direction() {
    for dir in ["LR", "RL"] {
        let (f, g) = lay_all_metrics(&CORPUS_098.replace("DIR", dir));
        let r = node_rects(&g);
        let n = |id: &str| r[&f.nodes.iter().position(|n| n.id == id).unwrap()];
        let c = cluster_rects(&f, &g);
        let (one, three) = (c["one"], c["three"]);
        assert!(
            one.bottom() <= three.y || three.bottom() <= one.y,
            "{dir}: 上下并排"
        );
        assert_eq!(
            n("c1").x + n("c1").w / 2.0,
            n("a1").x + n("a1").w / 2.0,
            "{dir}"
        );
        if dir == "LR" {
            assert!(n("a1").right() <= n("a2").x, "{dir}");
        } else {
            assert!(n("a2").right() <= n("a1").x, "{dir}");
        }
    }
}

#[test]
fn cross_subgraph_cycles_keep_clusters_apart() {
    // a1 → a2 → b1 → b2 → a1：环跨两个子图，只反向一条边，子图互不相交。
    for dir in ["TB", "BT", "LR", "RL"] {
        let src = format!(
            "flowchart {dir}\n subgraph A\n a1-->a2\n end\n subgraph B\n b1-->b2\n end\n a2-->b1\n b2-->a1\n three-->b2\n subgraph C\n c1\n end\n c1-->a1\n b1-->c1"
        );
        lay_all_metrics(&src);
    }
}

#[test]
fn nested_compound_subgraphs_contain_their_members() {
    let src = "flowchart TB
      subgraph outer [Outer title that is fairly long]
        subgraph left
          a1 --> a2
        end
        subgraph right
          b1 -->|label| b2
        end
        a2 --> b1
        m
      end
      x --> a1
      b2 --> y
      x --> outer
      outer --> y
      right --> z
      y -.-> x
      a1 & a2 --> z((z))";
    for dir in ["TB", "BT", "LR", "RL"] {
        let (f, g) = lay_all_metrics(&src.replace("TB", dir));
        let c = cluster_rects(&f, &g);
        for inner in ["left", "right"] {
            assert!(c["outer"].contains_rect(&c[inner]), "{dir} {inner}");
        }
    }
}

#[test]
fn edges_to_compound_subgraphs_end_on_their_border() {
    // `three` 有边跨过边框，是复合子图；接在 three 本身的边画到它的边框为止（flowchart/100）。
    let src = format!(
        "{}\n one --> two\n three --> two\n two --> c2",
        CORPUS_098.replace("DIR", "TB")
    );
    let (f, g) = lay_all_metrics(&src);
    // `two` 只有接在它本身的边，是原子子图，方向与父图交替（mermaid 同样）。
    let r = node_rects(&g);
    let n = |id: &str| r[&f.nodes.iter().position(|n| n.id == id).unwrap()];
    assert!(n("b1").right() <= n("b2").x);
}

#[test]
fn random_compound_graphs_keep_all_invariants() {
    // 确定性的随机图：嵌套子图、跨子图的边、环、标签。
    let mut seed = 12345u64;
    let mut next = |n: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    for case in 0..40 {
        let dir = ["TB", "LR", "BT", "RL"][case % 4];
        let nodes = 6 + next(10);
        let mut src = format!("flowchart {dir}\n");
        let mut open = 0;
        for i in 0..nodes {
            if next(3) == 0 && open < 3 {
                src.push_str(&format!(" subgraph g{case}_{i}\n"));
                open += 1;
            }
            src.push_str(&format!("  n{i}\n"));
            if open > 0 && next(3) == 0 {
                src.push_str(" end\n");
                open -= 1;
            }
        }
        for _ in 0..open {
            src.push_str(" end\n");
        }
        for _ in 0..nodes + next(nodes) {
            let (a, b) = (next(nodes), next(nodes));
            if next(5) == 0 {
                src.push_str(&format!(" n{a} -->|e{b}| n{b}\n"));
            } else {
                src.push_str(&format!(" n{a} --> n{b}\n"));
            }
        }
        lay_all_metrics(&src);
    }
}

#[test]
fn subgraph_referenced_inside_another_subgraph_becomes_its_child() {
    // mermaid：顶层子图的 id 出现在另一个子图里时，成为那个子图的子图。
    let f =
        chart("flowchart TB\nsubgraph beta\nc-->d\nend\nsubgraph alpha\na-->b\nb-->|x|beta\nend");
    let id = |c: usize| f.clusters[c].id.as_str();
    let beta = (0..f.clusters.len()).find(|&c| id(c) == "beta").unwrap();
    let alpha = (0..f.clusters.len()).find(|&c| id(c) == "alpha").unwrap();
    assert_eq!(f.clusters[beta].parent, Some(alpha));
    assert_eq!(f.clusters[alpha].parent, None);
}
