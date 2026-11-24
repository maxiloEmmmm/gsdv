use super::*;
use termdiagram::outline::{distance_to_outline, node_outline};

/// 跑一帧（丢掉纹理增量）。
fn run(ctx: &egui::Context, f: impl FnMut(&mut egui::Ui)) {
    let mut output = ctx.run_ui(Default::default(), f);
    output.textures_delta.clear();
}

/// 带默认字体的 egui 上下文（跑过一帧，字体已加载）。
fn ctx_with_fonts() -> egui::Context {
    let ctx = egui::Context::default();
    run(&ctx, |_| {});
    ctx
}

const FLOW: &str = "flowchart TD\n  A([Start]) --> B{Valid?}\n  B -->|yes| C[(Store)]\n  B -->|no| D{{Retry}}\n  D -.-> A\n  C ==> E((Done))\n  subgraph S [Storage]\n    C\n  end";

fn node_shapes(geom: &Geometry) -> Vec<(g::Rect, g::NodeShape)> {
    geom.prims
        .iter()
        .filter_map(|prim| match prim {
            Prim::Shape {
                rect,
                kind: ShapeKind::Node(shape),
                role: Role::Node(_),
                ..
            } => Some((*rect, *shape)),
            _ => None,
        })
        .collect()
}

#[test]
fn gui_layout_clips_edge_endpoints_to_true_outlines() {
    let ctx = ctx_with_fonts();
    let layout = layout_source(FLOW, Some(&ctx)).expect("lays out");
    let nodes = node_shapes(&layout.geom);
    assert_eq!(nodes.len(), 5);
    let mut ends = 0;
    for prim in &layout.geom.prims {
        let Prim::Path {
            points,
            role: Role::Edge(_),
            ..
        } = prim
        else {
            continue;
        };
        for q in [points[0], points[points.len() - 1]] {
            let on_outline = nodes
                .iter()
                .any(|(r, s)| distance_to_outline(&node_outline(*s, *r).polys[0], q) < 0.6);
            assert!(on_outline, "{q:?} not on any node outline");
            ends += 1;
        }
        // 正交折线：每段只横或竖。
        for w in points.windows(2) {
            assert!(
                (w[0].x - w[1].x).abs() < 1e-6 || (w[0].y - w[1].y).abs() < 1e-6,
                "diagonal segment {w:?}"
            );
        }
    }
    assert_eq!(ends, 10);
    // 节点互不重叠。
    for (i, (a, _)) in nodes.iter().enumerate() {
        for (b, _) in nodes.iter().skip(i + 1) {
            assert!(!a.overlaps(b), "{a:?} overlaps {b:?}");
        }
    }
}

#[test]
fn gui_metrics_measure_real_glyphs() {
    let ctx = ctx_with_fonts();
    let m = EguiMetrics::new(Some(&ctx));
    let narrow = m.text_width("iiii", g::Font::default());
    let wide = m.text_width("WWWW", g::Font::default());
    assert!(wide > narrow * 1.5, "{narrow} vs {wide}");
    assert!(!m.spacing().grid);
}

#[test]
fn parse_errors_carry_line_column_and_hint() {
    let error = layout_source("flowchart LR\n  A[unclosed --> B\n", None).unwrap_err();
    assert_eq!(error.line, 2);
    assert!(error.col > 0);
    assert!(error.text().starts_with("line 2:"), "{}", error.text());
    let unknown = layout_source("pie\n  \"a\": 1\n", None).unwrap_err();
    assert!(unknown.text().contains("flowchart"), "{}", unknown.text());
}

#[test]
fn layout_is_cached_per_source() {
    let src = "flowchart LR\n  cache_probe_a --> cache_probe_b\n";
    assert!(!is_cached(src, None));
    let first = layout_source(src, None).unwrap();
    assert!(is_cached(src, None));
    let second = layout_source(src, None).unwrap();
    assert!(Arc::ptr_eq(&first, &second));
}

#[test]
fn painted_shapes_include_arrowheads_outlines_and_text() {
    let ctx = ctx_with_fonts();
    let layout = layout_source(FLOW, Some(&ctx)).unwrap();
    let mut shapes_out = Vec::new();
    run(&ctx, |ui| {
        let painter = ui.painter_at(Rect::from_min_size(Pos2::ZERO, vec2(4000.0, 4000.0)));
        shapes_out = shapes(
            &painter,
            &layout,
            Transform {
                origin: Pos2::ZERO,
                scale: 1.0,
            },
            ThemeMode::Light,
        );
    });
    let triangles = shapes_out
        .iter()
        .filter(|s| matches!(s, Shape::Path(p) if p.closed && p.points.len() == 3))
        .count();
    // 5 条可见边都有实心箭头（虚线边也有）。
    assert!(triangles >= 5, "arrowheads: {triangles}");
    let texts = shapes_out
        .iter()
        .filter(|s| matches!(s, Shape::Text(_)))
        .count();
    // 5 个节点 + 2 个边标签 + 子图标题。
    assert!(texts >= 8, "texts: {texts}");
    // 菱形画成 4 个顶点的多边形（不是矩形外框）。
    let diamond = shapes_out.iter().any(|s| {
        matches!(s, Shape::Path(p) if p.closed && p.points.len() == 4
            && (p.points[0].y - p.points[2].y).abs() > 1.0
            && (p.points[0].x - p.points[2].x).abs() < 0.5)
    });
    assert!(diamond, "diamond outline missing");
}

#[test]
fn painting_culls_prims_outside_the_clip() {
    let ctx = ctx_with_fonts();
    let layout = layout_source(FLOW, Some(&ctx)).unwrap();
    let mut count = usize::MAX;
    run(&ctx, |ui| {
        let painter = ui.painter_at(Rect::from_min_size(pos2(-500.0, -500.0), vec2(10.0, 10.0)));
        count = shapes(
            &painter,
            &layout,
            Transform {
                origin: Pos2::ZERO,
                scale: 1.0,
            },
            ThemeMode::Dark,
        )
        .len();
    });
    assert_eq!(count, 0);
}

#[test]
fn concave_polygons_triangulate_without_escaping() {
    // `>text]` 不对称形状是凹多边形。
    let pts = vec![
        pos2(0.0, 0.0),
        pos2(100.0, 0.0),
        pos2(100.0, 40.0),
        pos2(0.0, 40.0),
        pos2(20.0, 20.0),
    ];
    assert!(!is_convex(&pts));
    let tris = triangulate(&pts);
    assert_eq!(tris.len(), 3);
    let area: f32 = tris
        .iter()
        .map(|[a, b, c]| cross(pts[*a], pts[*b], pts[*c]).abs() / 2.0)
        .sum();
    // 100×40 减去缺口三角形 20×40/2。
    assert!((area - 3600.0).abs() < 1.0, "{area}");
}

#[test]
fn rounded_corners_keep_endpoints() {
    let pts = [pos2(0.0, 0.0), pos2(0.0, 50.0), pos2(80.0, 50.0)];
    let r = round_corners(&pts, 6.0);
    assert_eq!(r.first(), Some(&pts[0]));
    assert_eq!(r.last(), Some(&pts[2]));
    assert!(r.len() > 3);
}

#[test]
fn sequence_diagram_paints_lifelines_badges_and_fragments() {
    let src = "sequenceDiagram\n  autonumber\n  participant A as Alice\n  actor B as Bob\n  A->>+B: Hello\n  loop every minute\n    B-->>A: ping\n  end\n  Note right of B: a note\n  B-->>-A: done\n";
    let ctx = ctx_with_fonts();
    let layout = layout_source(src, Some(&ctx)).unwrap();
    let kinds: Vec<ShapeKind> = layout
        .geom
        .prims
        .iter()
        .filter_map(|p| match p {
            Prim::Shape { kind, .. } => Some(*kind),
            _ => None,
        })
        .collect();
    for want in [
        ShapeKind::Actor,
        ShapeKind::Activation,
        ShapeKind::Fragment,
        ShapeKind::Note,
        ShapeKind::NumberBadge,
    ] {
        assert!(kinds.contains(&want), "{want:?} missing");
    }
    let mut n = 0;
    run(&ctx, |ui| {
        let painter = ui.painter_at(Rect::from_min_size(Pos2::ZERO, vec2(4000.0, 4000.0)));
        n = shapes(
            &painter,
            &layout,
            Transform {
                origin: Pos2::ZERO,
                scale: 0.8,
            },
            ThemeMode::Dark,
        )
        .len();
    });
    assert!(n > 20, "{n}");
}
