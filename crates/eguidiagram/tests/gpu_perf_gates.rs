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

/// GPU 一帧（派发 + 画进离屏目标，提交后等完成）的墙钟时间。示例：`gpu_time(&gpu, &paint, &view, size)` -> 2.3 ms。
fn gpu_time(
    gpu: &VizGpu,
    paint: &eguidiagram::gpu::DiagramPaint,
    target: &vizgpu::wgpu::TextureView,
    size: [f32; 2],
) -> Duration {
    use vizgpu::wgpu;
    let t = Instant::now();
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    let slot = paint.prepare_with(&gpu.device, &gpu.queue, &mut enc, size, 1.0);
    {
        let mut pass = vizgpu::clear_pass(&mut enc, target, [255, 255, 255, 255]);
        paint.scene.draw(&mut pass, slot, false);
    }
    gpu.queue.submit([enc.finish()]);
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    t.elapsed()
}

/// 全部边流动、每 25 个节点一个呼吸或涟漪、带 G6 默认动效（不播首次 enter）的大图。
fn animated(mut g: Geometry) -> Geometry {
    use vizshape::motion::{Flow, Motion, Pulse};
    let edges = g
        .prims
        .iter()
        .filter(|p| matches!(p.role(), Role::Edge(_)))
        .count();
    g.flows = (0..edges)
        .map(|j| {
            (
                j,
                Flow {
                    dash: [9.0, 5.0],
                    speed: 45.0,
                },
            )
        })
        .collect();
    g.pulses = (0..200)
        .map(|k| {
            let p = if k % 2 == 0 {
                Pulse::Breathe {
                    period: 1000.0,
                    width: 20.0,
                    color: None,
                }
            } else {
                Pulse::Ripple {
                    period: 5000.0,
                    rings: 5,
                    spread: 25.0,
                    color: None,
                }
            };
            (k * 25, p)
        })
        .collect();
    let mut motion = Motion::g6_default();
    motion.initial_enter = false;
    g.motion = Some(Arc::new(motion));
    g
}

/// 动画关卡：5000 节点 / 10000 边，全部边流动、200 个节点呼吸或涟漪。(a) 静止帧（流动 + 循环）UI p50 ≤ 80 µs；
/// (b) 过渡帧（拖动松开后的全图重排）UI p50 ≤ 1 ms。另报后台 tween + 编译 + 上传与 GPU 时间。
/// UI 时间与静止关卡同一口径（`show_graph` 一次调用）；paint 回调的 `prepare`（写视图、状态全局里的时间，派发插值）
/// 单独计，同样要在关卡内（静止帧 ≤ 80 µs、过渡帧 ≤ 1 ms）。
#[test]
fn gpu_5k_flows_pulses_and_transition_frames() {
    use eguidiagram::gpu::{DiagramPaint, Drawn, ElemState};
    use vizgpu::wgpu;
    use vizshape::tween::Cause;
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
    let mut o = ctx.run_ui(egui::RawInput::default(), |_| {});
    o.textures_delta.clear();
    let style = Style::default();
    let geom = Arc::new(animated(big(5000, 10_000)));
    // 重排后的几何：每个节点（连同标签）挪一点，边跟着端点（全图过渡）。
    let mut moved = big(5000, 10_000);
    let mut rng = Lcg(5);
    let shift: Vec<(f64, f64)> = (0..5000)
        .map(|_| (rng.next(40) as f64 - 20.0, rng.next(40) as f64 - 20.0))
        .collect();
    let mut ends = Lcg(11);
    for p in &mut moved.prims {
        match p {
            Prim::Shape {
                rect,
                role: Role::Node(i),
                ..
            }
            | Prim::Text {
                rect,
                role: Role::Node(i),
                ..
            } => {
                rect.x += shift[*i].0;
                rect.y += shift[*i].1;
            }
            Prim::Path { points, .. } => {
                // 与 `big` 同一个随机序列：两端节点的平移。
                let (a, b) = (ends.next(5000) as usize, ends.next(5000) as usize);
                points[0].x += shift[a].0;
                points[0].y += shift[a].1;
                points[1].x += shift[b].0;
                points[1].y += shift[b].1;
            }
            _ => {}
        }
    }
    let geom2 = Arc::new(animated(moved));
    let size = vec2(900.0, 620.0);
    let opts = Options {
        max_height: 600.0,
        ..Options::default()
    };
    let mut gv = GraphView::new(Behaviors::browse());
    gv.gpu = Some(GpuDiagram::new(gpu.clone()));
    let t0 = Instant::now();
    let mut time = 1.0;
    let run = |gv: &mut GraphView, g: &Arc<Geometry>, time: f64| -> (Duration, bool) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(time),
            ..Default::default()
        };
        let mut out = (Duration::ZERO, false);
        let mut o = ctx.run_ui(raw, |ui| {
            let t = Instant::now();
            let r = show_graph(ui, g, &style, gv, &opts);
            out = (t.elapsed(), r.gpu);
        });
        o.textures_delta.clear();
        out
    };
    // 第一帧：命中索引 + 后台编译静止场景（带流动与环）。
    gv.now = Some(t0);
    run(&mut gv, &geom, time);
    gv.wait(&ctx);
    let target = gpu
        .device
        .create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: size.x as u32,
                height: size.y as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: gpu.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let st = Arc::new(ElemState::default());
    // 这一帧的回调（与控件画的相同场景与时钟）：再取一次这一帧的画法，不计时。
    let paint_of = |gv: &mut GraphView, g: &Arc<Geometry>, time: f64, frame: u64| {
        let zoom = gv.browse.view.map_or(1.0, |v| v.scale as f32);
        let d = gv.gpu.as_mut().expect("gpu");
        match d.frame(&ctx, g, &style, zoom, (time, true)) {
            Drawn::Gpu { scene, clock, .. } => {
                let mut p = DiagramPaint::new(scene, st.clone(), [0.0, 0.0], zoom, frame);
                p.clock = clock;
                Some(p)
            }
            Drawn::Cpu => None,
        }
    };
    // 计一帧的 prepare（录进一个 encoder 再提交，与 egui-wgpu 一样每帧一次提交）。
    let prepare = |p: &DiagramPaint| {
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let t = Instant::now();
        p.prepare_with(&gpu.device, &gpu.queue, &mut enc, [size.x, size.y], 1.0);
        let dp = t.elapsed();
        gpu.queue.submit([enc.finish()]);
        dp
    };
    // (a) 静止帧（流动 + 环）：与静止关卡同一口径（UI = `show_graph` 一次调用），时间每帧往前走。
    let mut still = Vec::new();
    for k in 0..300u64 {
        time += 0.016;
        gv.now = Some(t0 + Duration::from_millis(16 * (k + 1)));
        let (dt, used) = run(&mut gv, &geom, time);
        assert!(used, "loop frame went through the CPU path");
        still.push(dt);
    }
    // 回调的 prepare（写视图 / 状态全局里的时间、环的参数 + 一个计算 pass）：O(1)，单独计。
    let p = paint_of(&mut gv, &geom, time, 7).expect("gpu frame");
    assert!(p.scene.looping() && !p.scene.is_tween());
    let mut still_prep = Vec::new();
    let mut gpu_still = Vec::new();
    for k in 0..300u64 {
        let mut q = DiagramPaint::new(p.scene.clone(), st.clone(), [0.0, 0.0], p.zoom, 100 + k);
        q.clock.loop_ms = 33.0 * k as f32;
        still_prep.push(prepare(&q));
        if k % 30 == 0 {
            gpu_still.push(gpu_time(&gpu, &q, &target, [size.x, size.y]));
        }
    }
    // 拖动松开后的重排：Layout 过渡（后台 tween + 两份结构稳定的编译 + 上传 + 目标静止场景）。
    gv.set_cause(Cause::Layout);
    time += 0.033;
    gv.now = Some(t0 + Duration::from_secs(20));
    let ts = Instant::now();
    run(&mut gv, &geom2, time);
    gv.wait(&ctx);
    let background = ts.elapsed();
    let start = t0 + Duration::from_secs(21);
    gv.now = Some(start);
    time += 0.016;
    run(&mut gv, &geom2, time);
    let stats = gv
        .gpu
        .as_ref()
        .and_then(|d| d.last_stats.clone())
        .expect("transition stats");
    let tp = paint_of(&mut gv, &geom2, time, 999)
        .filter(|p| p.scene.is_tween())
        .unwrap_or_else(|| panic!("transition not on the GPU: {stats:?}"));
    let total = tp.scene.tween_total();
    // (b) 过渡帧：UI = `show_graph`；prepare + 派发单独计。
    let n = ((total / 16.0) as u64).clamp(10, 200);
    let mut tween_ui = Vec::new();
    for k in 0..n {
        time += 0.016;
        let at = (f64::from(total) * 1000.0 * k as f64 / n as f64) as u64;
        gv.now = Some(start + Duration::from_micros(at));
        let (dt, used) = run(&mut gv, &geom2, time);
        assert!(used, "transition frame went through the CPU path");
        tween_ui.push(dt);
    }
    let mut tween_prep = Vec::new();
    let mut gpu_tween = Vec::new();
    for k in 0..n {
        let mut q = DiagramPaint::new(tp.scene.clone(), st.clone(), [0.0, 0.0], tp.zoom, 2000 + k);
        q.clock.tween_ms = total * k as f32 / n as f32;
        tween_prep.push(prepare(&q));
        if k % 10 == 0 {
            gpu_tween.push(gpu_time(&gpu, &q, &target, [size.x, size.y]));
        }
    }
    let (s50, s99, sp50, sp99) = (
        p50(still.clone()),
        p99(still),
        p50(still_prep.clone()),
        p99(still_prep),
    );
    let (m50, m99, mp50, mp99) = (
        p50(tween_ui.clone()),
        p99(tween_ui),
        p50(tween_prep.clone()),
        p99(tween_prep),
    );
    println!(
        "{}: flows on 10000 edges + 200 pulsing nodes: UI p50 {s50:?} p99 {s99:?}; prepare p50 {sp50:?} p99 {sp99:?}; GPU frame p50 {:?}",
        gpu.info.name,
        p50(gpu_still)
    );
    println!(
        "layout transition ({total:.0} ms): background {background:?} = tween {:?} + stable compiles {:?} (crossfaded {}) + upload {:?} + target scene {:?}{}",
        stats.tween,
        stats.scene.compile,
        stats.scene.crossfaded,
        stats.scene.upload,
        stats.target,
        stats
            .fallback
            .as_deref()
            .map_or(String::new(), |f| format!(" FALLBACK {f}"))
    );
    println!(
        "transition frames: UI p50 {m50:?} p99 {m99:?}; prepare + dispatch p50 {mp50:?} p99 {mp99:?}; GPU frame p50 {:?}",
        p50(gpu_tween)
    );
    assert!(s50 <= Duration::from_micros(80), "loop frame p50 {s50:?}");
    assert!(
        sp50 <= Duration::from_micros(80),
        "loop prepare p50 {sp50:?}"
    );
    assert!(
        m50 <= Duration::from_millis(1),
        "transition frame p50 {m50:?}"
    );
    assert!(
        mp50 <= Duration::from_millis(1),
        "transition prepare p50 {mp50:?}"
    );
}
