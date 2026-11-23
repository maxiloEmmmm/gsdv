//! P6 动画关卡（release，feature `gpu`；没有 adapter 时跳过）：大图（10 万+ 实例）在 GPU 上播放动画，
//! 动画帧的 UI 线程成本与数据量无关（每个 GPU 层一个带毫秒数的 paint 回调）——关卡 p50 / p99 ≤ 80 µs。
//! 同时打印后台编译动画的耗时与 GPU 一帧（计算插值 + 绘制）的时间。
//!
//! `cargo test -p eguichart --release --features gpu --test anim_perf_gates -- --nocapture`

#![cfg(feature = "gpu")]
#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

#[path = "../examples/support/perf.rs"]
mod perf;

use egui::vec2;
use eguichart::gpu::ChartGpu;
use eguichart::{Chart, ChartState};
use std::time::{Duration, Instant};
use termchart::data::{Column, Table};

fn table(n: usize, phase: f64, bars: bool) -> Table {
    let mut t = Table::new();
    if bars {
        t.set_column("x", Column::Num((0..n).map(|i| i as f64).collect()));
    } else {
        t.set_column(
            "x",
            Column::Num((0..n).map(|i| ((i * 7919) % 100_003) as f64).collect()),
        );
    }
    t.set_column(
        "y",
        Column::Num(
            (0..n)
                .map(|i| ((i as f64) * 0.013 + phase).sin() * 100.0 + ((i * 7919) % 41) as f64)
                .collect(),
        ),
    );
    t
}

fn chart(spec: &str, data: Table, gpu: &ChartGpu) -> Chart {
    let mut c = Chart::from_json(spec).unwrap();
    c.core_mut().set_data(data);
    c.set_gpu(Some(gpu.clone()));
    c.set_sync_budget(Duration::ZERO);
    c
}

/// 在后台构建一次场景并换入；返回构建耗时与动画编译耗时。
fn build_once(ctx: &egui::Context, c: &mut Chart, state: &ChartState) -> (Duration, Duration) {
    let (_, r) = perf::ui_frame(ctx, c, vec2(perf::W, perf::H), state);
    let job = r.build.expect("big chart builds in the background");
    assert!(c.begin_build(&job));
    let t = Instant::now();
    let scene = job.build(ctx);
    let total = t.elapsed();
    let anim = scene.anim.as_ref().map_or(Duration::ZERO, |a| a.build);
    if let Some(a) = &scene.anim {
        println!("  animation: pairing {:?}, total {:?}", a.ir_build, a.build);
    }
    c.accept_scene(scene, Instant::now());
    (total, anim)
}

fn measure(name: &str, ctx: &egui::Context, c: &mut Chart, gpu: &ChartGpu) {
    let state = ChartState::default();
    let size = vec2(perf::W, perf::H);
    assert!(c.animation().is_some(), "{name}: animation playing");
    assert_eq!(
        c.gpu_animation_fallbacks(),
        Some(0),
        "{name}: GPU from/to aligned"
    );
    let mut frames = Vec::new();
    for i in 0..400 {
        c.pin_animation(Some(10.0 + (i % 250) as f32));
        let (dt, r) = perf::ui_frame(ctx, c, size, &state);
        assert!(r.build.is_none());
        assert!(r.next_frame.is_some(), "{name}: still animating");
        frames.push(dt);
    }
    let (p50, p99) = (perf::p50(frames.clone()), perf::p99(frames));
    let ir = c.animation().unwrap().clone();
    println!(
        "{name}: animation frame UI thread p50 {p50:?} p99 {p99:?} ({} items, {} animated, {} slots)",
        ir.items.len(),
        ir.animated(),
        ir.slots.len()
    );
    if let Some(g) = c.gpu_animation_scene() {
        let (wall, ts) = g.time_gpu(gpu, [perf::W, perf::H], 2.0, 14, false);
        // GPU 帧（插值 + 画）的回归防线：120k 散点变形在 Iris Plus 上 14～22 ms（P6 记 11 ms、P7 全量回归时
        // 20.7 ms：同一份代码不同时刻的 GPU 频率；去掉 P7 的状态查找做对照仍是 14～15 ms，不是它造成的）。
        let wall_p50 = perf::p50(wall[2..].to_vec());
        assert!(
            wall_p50 <= Duration::from_millis(35),
            "{name}: GPU animation frame p50 {wall_p50:?}"
        );
        println!(
            "{name}: GPU frame (interpolate + draw, ppp 2) submit→done p50 {:?}, timestamp p50 {:?}, anim buffers {:.1} MB",
            perf::p50(wall[2..].to_vec()),
            (!ts.is_empty()).then(|| perf::p50(ts[2..].to_vec())),
            g.bytes as f64 / 1e6
        );
    }
    assert!(p50 <= Duration::from_micros(80), "{name}: p50 {p50:?}");
    assert!(p99 <= Duration::from_micros(80), "{name}: p99 {p99:?}");
}

#[test]
fn gpu_animation_frames_of_100k_charts_stay_under_80us() {
    if cfg!(debug_assertions) {
        return;
    }
    let gpu = match ChartGpu::headless() {
        Ok(gpu) => gpu,
        Err(e) => {
            println!("no wgpu adapter: {e}");
            return;
        }
    };
    gpu.warm_up();
    let ctx = perf::context();
    let state = ChartState::default();

    // 12 万点散点（逐点画，不走密度）：数据更新 → 每个点按行号 morph 到新位置。
    let n = 120_000;
    let spec = r#"{"type":"point","encode":{"x":"x","y":"y"},"style":{"density":false}}"#;
    let mut c = chart(spec, table(n, 0.0, false), &gpu);
    let (first, _) = build_once(&ctx, &mut c, &state);
    c.core_mut().set_data(table(n, 1.0, false));
    let (total, anim) = build_once(&ctx, &mut c, &state);
    println!(
        "120k scatter: first build {first:?}; update build {total:?} (animation compile + upload {anim:?})"
    );
    measure("120k scatter morph", &ctx, &mut c, &gpu);

    // 10 万根柱（列式 interval）：第一次显示播放 enter（scaleInY，从基线长出）。
    let n = 100_000;
    let spec = r#"{"type":"interval","encode":{"x":"x","y":"y"},"axis":{"x":false}}"#;
    let mut c = chart(spec, table(n, 0.0, true), &gpu);
    c.set_animate_enter(true);
    let (total, anim) = build_once(&ctx, &mut c, &state);
    println!("100k bars: build {total:?} (animation compile + upload {anim:?})");
    measure("100k bars enter", &ctx, &mut c, &gpu);
}
