use super::*;
use crate::gpu::compile::compile;
use crate::gpu::offscreen::render_at;
use crate::gpu::scene::Clock;
use crate::gpu::state::{ElemState, slot_styles};
use egui::Color32;
use vizshape::geom::{
    Align, Font, FontSize, LineKind, Marker, Paint, Point, Prim, Rect, Role, ShapeKind, Stroke,
    Symbol,
};
use vizshape::motion::{Fields, Flow};
use vizshape::text::Label;

/// 字体就绪的 egui 上下文。
fn ctx() -> egui::Context {
    let ctx = egui::Context::default();
    let mut o = ctx.run_ui(egui::RawInput::default(), |_| {});
    o.textures_delta.clear();
    ctx
}

/// 两个节点（圆、圆角矩形）、一条带箭头的点线边、一个标签；`dx` 平移第二个节点。
fn graph(dx: f64) -> Geometry {
    let node = |i: usize, x: f64, sym| Prim::Shape {
        rect: Rect::new(x, 20.0, 40.0, 40.0),
        kind: ShapeKind::Node(sym),
        paint: Paint {
            fill: Some(vizshape::style::Rgb(0x17, 0x83, 0xFF)),
            ..Paint::default()
        },
        role: Role::Node(i),
    };
    Geometry {
        width: 300.0,
        height: 100.0,
        prims: vec![
            Prim::Path {
                points: vec![Point::new(60.0, 40.0), Point::new(120.0 + dx, 40.0)],
                stroke: Stroke {
                    kind: LineKind::Dotted,
                    color: None,
                    width: Some(2.0),
                },
                start: Marker::None,
                end: Marker::Arrow,
                role: Role::Edge(0),
            },
            node(0, 20.0, Symbol::Circle),
            node(1, 120.0 + dx, Symbol::Round),
            Prim::Text {
                rect: Rect::new(120.0 + dx, 62.0, 40.0, 14.0),
                label: Label::plain("b"),
                align: Align::Center,
                font: Font::regular(FontSize::px(12.0)),
                color: None,
                background: false,
                angle: 0.0,
                role: Role::Node(1),
            },
        ],
        ..Geometry::default()
    }
}

/// 线性的平移过渡：每个图元同一条轨道。
fn tween(from: Geometry, to: Geometry, total: f32) -> Tween {
    let n = from.prims.len();
    Tween {
        from,
        to,
        tracks: vec![
            Track {
                delay: 0.0,
                duration: total,
                ease: Ease::Linear,
                alpha: [1.0, 1.0],
                fields: Fields::POSITION,
                leaving: false,
            };
            n
        ],
        total,
    }
}

#[test]
fn stable_compiles_of_moved_geometry_pair_up() {
    let ctx = ctx();
    let style = Style::default();
    let tw = tween(graph(0.0), graph(100.0), 400.0);
    let opts = CompileOpts {
        stable: true,
        flows: None,
        pulses: false,
    };
    let a = compile_with(&ctx, &tw.from, &style, 1.0, opts);
    let b = compile_with(&ctx, &tw.to, &style, 1.0, opts);
    let anim = pair(&a, &b, &tw).expect("pairs");
    assert_eq!(anim.recs[2].len(), a.points.len());
    // 点线边是一条着色器虚线（不随长度切段）。
    assert!(a.dashed && !a.flowing);
    assert_eq!(a.segments.len(), b.segments.len());
    assert_eq!(anim.recs[3][0][1], 400.0);
}

#[test]
fn mismatched_prim_is_detected_and_crossfaded() {
    let ctx = ctx();
    let style = Style::default();
    let mut to = graph(100.0);
    // 终点的节点 1 换成虚线描边：轮廓变成网格 + 虚线，实例结构不同。
    if let Prim::Shape { paint, .. } = &mut to.prims[2] {
        paint.dashed = true;
    }
    let tw = tween(graph(0.0), to, 400.0);
    let opts = CompileOpts {
        stable: true,
        flows: None,
        pulses: false,
    };
    let a = compile_with(&ctx, &tw.from, &style, 1.0, opts);
    let b = compile_with(&ctx, &tw.to, &style, 1.0, opts);
    assert_eq!(pair(&a, &b, &tw).err(), Some(Mismatch::Prims(vec![2])));
    let x = crossfade(&tw, &[2]);
    assert_eq!(x.from.prims.len(), 5);
    assert_eq!(x.tracks[2].alpha, [1.0, 0.0]);
    assert_eq!(x.tracks[3].alpha, [0.0, 1.0]);
    let a = compile_with(&ctx, &x.from, &style, 1.0, opts);
    let b = compile_with(&ctx, &x.to, &style, 1.0, opts);
    assert!(pair(&a, &b, &x).is_ok());
}

#[test]
fn flows_mark_flowing_dash_segments() {
    let ctx = ctx();
    let mut g = graph(0.0);
    g.flows = vec![(
        0,
        Flow {
            dash: [9.0, 5.0],
            speed: 45.0,
        },
    )];
    let d = compile(&ctx, &g, &Style::default(), 1.0);
    assert!(d.flowing);
    let seg = d.segments[0];
    assert_ne!(seg.flags & vizgpu::instance::segment_flags::DASH, 0);
}

/// GPU 帧之间差 > 32 级的像素占比。
fn diff(a: &[u8], b: &[u8]) -> f64 {
    let bad = a
        .chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(x, y)| x.iter().zip(*y).any(|(p, q)| p.abs_diff(*q) > 32))
        .count();
    bad as f64 / (a.len() / 4).max(1) as f64
}

#[test]
fn gpu_tween_endpoints_match_static_scenes() {
    let Ok(gpu) = VizGpu::headless() else {
        eprintln!("no adapter: skipped");
        return;
    };
    let ctx = ctx();
    let style = Style::default();
    let tw = tween(graph(0.0), graph(100.0), 400.0);
    let styles = slot_styles(false, 1.0, false);
    let (scene, stats) = build(&ctx, &gpu, &tw, &style, 1.0, &styles).expect("build");
    assert!(scene.is_tween());
    assert_eq!(stats.crossfaded, 0);
    let st = ElemState::default();
    let at = |s: &GpuScene, ms: f32| {
        render_at(
            &gpu,
            s,
            [300.0, 100.0],
            1.0,
            ([0.0, 0.0], 1.0),
            Color32::WHITE,
            &st,
            Clock {
                tween_ms: ms,
                loop_ms: 0.0,
            },
        )
        .expect("render")
        .2
    };
    let from = GpuScene::upload(&gpu, compile(&ctx, &tw.from, &style, 1.0), &styles);
    let to = GpuScene::upload(&gpu, compile(&ctx, &tw.to, &style, 1.0), &styles);
    let (f0, t0) = (at(&scene, 0.0), at(&from, 0.0));
    let (f1, t1) = (at(&scene, 400.0), at(&to, 0.0));
    let mid = at(&scene, 200.0);
    assert!(diff(&f0, &t0) < 0.002, "t=0 {}", diff(&f0, &t0));
    assert!(diff(&f1, &t1) < 0.002, "t=total {}", diff(&f1, &t1));
    assert!(diff(&mid, &f0) > 0.001 && diff(&mid, &f1) > 0.001);
}

#[test]
fn gpu_flow_moves_the_dashes() {
    let Ok(gpu) = VizGpu::headless() else {
        eprintln!("no adapter: skipped");
        return;
    };
    let ctx = ctx();
    let mut g = graph(0.0);
    g.flows = vec![(
        0,
        Flow {
            dash: [10.0, 10.0],
            speed: 40.0,
        },
    )];
    let styles = slot_styles(false, 1.0, false);
    let scene = GpuScene::upload(&gpu, compile(&ctx, &g, &Style::default(), 1.0), &styles);
    let st = ElemState::default();
    let at = |ms: f32| {
        render_at(
            &gpu,
            &scene,
            [300.0, 100.0],
            1.0,
            ([0.0, 0.0], 1.0),
            Color32::WHITE,
            &st,
            Clock {
                tween_ms: 0.0,
                loop_ms: ms,
            },
        )
        .expect("render")
        .2
    };
    // 周期 20、速度 40：0.25 s 走半个周期（虚线与空白对调），0.5 s 走一整个周期（回到原样）。
    let (a, b, c) = (at(0.0), at(250.0), at(500.0));
    assert!(diff(&a, &b) > 0.001, "half period should differ");
    assert!(diff(&a, &c) < 0.0005, "full period {}", diff(&a, &c));
}
