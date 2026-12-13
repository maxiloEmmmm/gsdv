//! 需要先解析 + 布局的 egui 后端测试（mermaid 源码 → `eguidiagram::layout::layout` → 绘制 / 轮廓 / 离屏）。

use diagram::LayoutOptions;
use diagram::geom::{Curve, Geometry, Prim, Rect, ShapeKind, Symbol};
use diagram::metrics::PixelMetrics;
use egui::{Color32, Shape};
use eguidiagram::outline::clip_edges;
use eguidiagram::{Palette, Style, Transform, shapes};
use vizshape::outline::{distance_to_outline, node_outline};

/// 解析 + egui 布局（测试用）。示例：`"flowchart LR\nA-->B"` -> 两个节点一条边的几何。
fn layout_src(
    src: &str,
    ctx: Option<&egui::Context>,
    style: &Style,
) -> Result<Geometry, diagram::diag::Error> {
    eguidiagram::layout::layout(&mermaid::parse(src)?, ctx, style)
}

/// 解析 + 任意度量的布局（测试用）。示例：`(src, &PixelMetrics::new(14.0))` -> 像素单位的几何。
fn layout(
    parsed: &diagram::Parsed,
    m: &dyn diagram::metrics::LayoutMetrics,
    o: &LayoutOptions,
) -> Result<Geometry, diagram::diag::Error> {
    diagram::layout(parsed, m, o)
}

use mermaid::parse;

#[test]
fn circle_endpoints_land_on_the_circle() {
    let src = "flowchart LR\n a((Start)) --> b{Decide}\n b -->|yes| c{{Hex}}\n b -->|no| d([Done])\n c --> e[/Lean/]\n e --> a";
    let parsed = parse(src).unwrap();
    let mut g = layout(&parsed, &PixelMetrics::new(14.0), &LayoutOptions::default()).unwrap();
    clip_edges(&mut g);
    let shapes: Vec<(Rect, Symbol)> = g
        .prims
        .iter()
        .filter_map(|prim| match prim {
            Prim::Shape {
                rect,
                kind: ShapeKind::Node(s),
                ..
            } => Some((*rect, *s)),
            _ => None,
        })
        .collect();
    let mut checked = 0;
    for prim in &g.prims {
        let Prim::Path { points, .. } = prim else {
            continue;
        };
        for q in [points[0], points[points.len() - 1]] {
            // 端点落在某个节点的真实轮廓上（距离 < 0.5px）。
            let near = shapes.iter().any(|(r, s)| {
                let o = node_outline(*s, *r);
                distance_to_outline(&o.polys[0], q) < 0.5
            });
            assert!(near, "{q:?} 不在任何轮廓上");
            checked += 1;
        }
    }
    assert!(checked >= 10);
}

#[test]
fn participants_use_actor_colours_and_edges_follow_the_curve() {
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(Default::default(), |_| {});
    out.textures_delta.clear();
    let style = Style {
        palette: Palette {
            actor_fill: Color32::from_rgb(1, 2, 3),
            ..Palette::mermaid_default()
        },
        ..Style::mermaid()
    };
    let seq = layout_src("sequenceDiagram\nA->>B: hi", Some(&ctx), &style).unwrap();
    let flow = layout_src("flowchart TD\nA-->B & C\nB-->D\nC-->D", Some(&ctx), &style).unwrap();
    let mut found = (false, 0, 0);
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let painter = ui.painter().clone();
        let seq_shapes = shapes(&painter, &seq, Transform::default(), &style);
        found.0 = seq_shapes.iter().any(|s| match s {
            Shape::Path(p) => p.fill == Color32::from_rgb(1, 2, 3),
            _ => false,
        });
        let count = |geom: &Geometry| {
            shapes(&painter, geom, Transform::default(), &style)
                .iter()
                .map(|s| match s {
                    Shape::Path(p) if !p.closed => p.points.len(),
                    _ => 0,
                })
                .sum::<usize>()
        };
        found.1 = count(&flow);
        let mut linear = flow.clone();
        linear.curve = Curve::Linear;
        found.2 = count(&linear);
    });
    out.textures_delta.clear();
    assert!(found.0, "participant box uses actor_fill");
    assert!(
        found.1 > found.2,
        "basis curves sample more points than linear"
    );
}

#[cfg(feature = "offscreen")]
#[test]
fn renders_a_flowchart_to_a_non_blank_png() {
    let (mut off, style) = eguidiagram::offscreen::Offscreen::with_mermaid_fonts();
    let geom = layout_src(
        "flowchart LR\n  A[Start] --> B{OK?}",
        Some(&off.ctx),
        &style,
    )
    .unwrap();
    let img = off.render(&geom, &style, 8.0);
    assert_eq!(img.width, (geom.width + 16.0).ceil() as u32);
    let ink = img
        .rgba
        .chunks_exact(4)
        .filter(|p| p[0] < 200 || p[1] < 200)
        .count();
    assert!(ink > 200, "ink {ink}");
    let path = std::env::temp_dir().join("eguidiagram-offscreen-test.png");
    img.save_png(&path).unwrap();
    assert_eq!(eguidiagram::offscreen::Image::load_png(&path).unwrap(), img);
}
