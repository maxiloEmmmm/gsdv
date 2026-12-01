//! GPU 画家关卡（feature `gpu`，只在 release 下断言；没有 adapter 时打印原因后跳过）。`docs/g6-design.md` §9.6：
//! 5000 节点 / 10000 边的图，场景到达后静止帧 UI p50 ≤ 80 µs，平移 / 缩放帧 UI p50 ≤ 1 ms。
//! UI 时间 = `graph_view::show_graph` 一次调用（输入映射、命中、浏览迁移、加 paint 回调），不含 GPU。
//!
//! ```sh
//! cd crates/eguidiagram && cargo test --release --features gpu --test gpu_perf_gates -- --nocapture
//! ```

#![cfg(feature = "gpu")]
#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

use egui::{Event, Pos2, vec2};
use eguidiagram::Style;
use eguidiagram::gpu::{GpuDiagram, VizGpu};
use eguidiagram::graph_view::{GraphView, show_graph};
use eguidiagram::view::Options;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vizcomp::graph::Behaviors;
use vizshape::geom::{
    Align, Font, FontSize, Geometry, LineKind, Marker, Paint, Point, Prim, Rect, Role, ShapeKind,
    Stroke, Symbol,
};
use vizshape::style::Rgb;
use vizshape::text::Label;

/// 确定性的伪随机数（线性同余）。
struct Lcg(u64);

impl Lcg {
    /// `0..n` 里的下一个数。示例：`Lcg(7).next(10)` -> 固定的某个 `0..10`。
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

/// `n` 个带标签的圆节点（网格排开）与 `m` 条带箭头的边（随机两端）。
///
/// 示例：`big(5000, 10000)` -> 5000 个形状 + 5000 段文字 + 10000 条折线。
fn big(n: usize, m: usize) -> Geometry {
    let cols = 80;
    let center = |i: usize| {
        Point::new(
            20.0 + (i % cols) as f64 * 60.0,
            20.0 + (i / cols) as f64 * 60.0,
        )
    };
    let mut prims = Vec::with_capacity(n * 2 + m);
    let mut rng = Lcg(11);
    for j in 0..m {
        let (a, b) = (rng.next(n as u64) as usize, rng.next(n as u64) as usize);
        prims.push(Prim::Path {
            points: vec![center(a), center(b)],
            stroke: Stroke {
                kind: LineKind::Solid,
                color: Some(Rgb(0x99, 0xAD, 0xD1)),
                width: Some(1.0),
            },
            start: Marker::None,
            end: Marker::Arrow,
            role: Role::Edge(j),
        });
    }
    for i in 0..n {
        let c = center(i);
        prims.push(Prim::Shape {
            rect: Rect::new(c.x - 12.0, c.y - 12.0, 24.0, 24.0),
            kind: ShapeKind::Node(Symbol::Circle),
            paint: Paint {
                fill: Some(Rgb(0x17, 0x83, 0xFF)),
                stroke: Some(Rgb(0, 0, 0)),
                stroke_width: Some(0.0),
                ..Paint::default()
            },
            role: Role::Node(i),
        });
        prims.push(Prim::Text {
            rect: Rect::new(c.x - 20.0, c.y + 13.0, 40.0, 14.0),
            label: Label::plain(&format!("n{i}")),
            align: Align::Center,
            font: Font::regular(FontSize::px(12.0)),
            color: None,
            background: false,
            angle: 0.0,
            role: Role::Node(i),
        });
    }
    Geometry {
        width: 20.0 + cols as f64 * 60.0,
        height: 20.0 + (n / cols + 1) as f64 * 60.0,
        prims,
        ..Geometry::default()
    }
}

/// 中位数。示例：`[3, 1, 2]` -> `2`。
fn p50(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

/// 99 分位。示例：100 个数 -> 第 99 个。
fn p99(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[(v.len() * 99 / 100).min(v.len() - 1)]
}

#[test]
fn gpu_5k_nodes_10k_edges_static_and_pan_zoom_frames() {
    if cfg!(debug_assertions) {
        return;
    }
    let gpu = match VizGpu::headless() {
        Ok(g) => g,
        Err(e) => {
            println!("no wgpu adapter: {e}");
            return;
        }
    };
    gpu.warm_up();
    let ctx = egui::Context::default();
    let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
    let style = Style::default();
    let geom = Arc::new(big(5000, 10_000));
    let size = vec2(900.0, 620.0);
    let opts = Options {
        max_height: 600.0,
        ..Options::default()
    };
    let mut gv = GraphView::new(Behaviors::browse());
    gv.gpu = Some(GpuDiagram::new(gpu.clone()));
    let mut time = 1.0;
    let frame = |gv: &mut GraphView, events: Vec<Event>, time: f64| -> (Duration, bool) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, size)),
            events,
            time: Some(time),
            ..Default::default()
        };
        let mut out = (Duration::ZERO, false);
        let mut o = ctx.run_ui(raw, |ui| {
            let t = Instant::now();
            let r = show_graph(ui, &geom, &style, gv, &opts);
            out = (t.elapsed(), r.gpu);
        });
        o.textures_delta.clear();
        out
    };
    // 第一帧：命中索引（每张图一次）+ 视图初始化；之后按当前缩放同步编译场景。
    let (first, _) = frame(&mut gv, Vec::new(), time);
    let zoom = gv.browse.view.map_or(1.0, |v| v.scale as f32);
    let t = Instant::now();
    let scene = gv
        .gpu
        .as_mut()
        .expect("gpu")
        .build_now(&ctx, &geom, &style, zoom);
    let build = t.elapsed();
    println!(
        "{} ({:?}): 5000 nodes / 10000 edges: first frame {first:?} (hit index), compile + upload {build:?}, instances {:?}, {} draws, {:.1} MB",
        gpu.info.name,
        gpu.info.backend,
        scene.counts,
        scene.draw_count(),
        scene.bytes as f64 / 1e6
    );
    let mut still = Vec::new();
    for _ in 0..300 {
        time += 0.016;
        let (dt, used) = frame(&mut gv, Vec::new(), time);
        assert!(used, "static frame went through the CPU path");
        still.push(dt);
    }
    let center = Pos2::new(450.0, 300.0);
    let mut moving = Vec::new();
    for i in 0..200 {
        time += 0.016;
        let p = center + vec2((i % 40) as f32 * 3.0, (i % 25) as f32 * 2.0);
        let ev = vec![
            Event::PointerMoved(p),
            Event::Zoom(if i % 2 == 0 { 1.05 } else { 1.0 / 1.05 }),
        ];
        let (dt, used) = frame(&mut gv, ev, time);
        assert!(used, "zoom frame went through the CPU path");
        moving.push(dt);
    }
    let (s50, s99, m50, m99) = (
        p50(still.clone()),
        p99(still),
        p50(moving.clone()),
        p99(moving),
    );
    println!("UI: static p50 {s50:?} p99 {s99:?}; pan/zoom + hover p50 {m50:?} p99 {m99:?}");
    assert!(s50 <= Duration::from_micros(80), "static frame p50 {s50:?}");
    assert!(
        m50 <= Duration::from_millis(1),
        "pan/zoom frame p50 {m50:?}"
    );
}
