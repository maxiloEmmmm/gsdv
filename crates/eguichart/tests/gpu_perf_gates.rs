//! GPU 关卡（feature `gpu`，仅 release 检查耗时；没有 adapter 时打印原因后跳过）。
//! docs/eguichart-gpu-design.md §6.1 / §6.2：场景已到达后，100 万点散点的静止帧 UI 线程成本与数据量无关
//! （`Arc` 克隆 + 每个 GPU 层一个 paint 回调），GPU 时间用时间戳查询测（不支持时用提交到完成的墙钟时间）。
//!
//! `cargo test -p eguichart --release --features gpu --test gpu_perf_gates -- --nocapture`

#![cfg(feature = "gpu")]
#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

#[path = "../examples/support/perf.rs"]
mod perf;

use egui::vec2;
use eguichart::ChartState;
use eguichart::gpu::ChartGpu;
use std::time::{Duration, Instant};

#[test]
fn gpu_million_point_scatter_static_frame_stays_under_80us() {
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
    let n = 1_000_000;
    let mut c = perf::scatter(n);
    c.set_gpu(Some(gpu.clone()));
    c.set_sync_budget(Duration::ZERO);
    let t = Instant::now();
    c.core_mut().prepare().unwrap();
    let prepare = t.elapsed();
    let state = ChartState::default();
    let size = vec2(perf::W, perf::H);
    let (relayout, r) = perf::ui_frame(&ctx, &mut c, size, &state);
    let job = r.build.expect("large scatter builds in the background");
    assert!(c.begin_build(&job));
    let t = Instant::now();
    let scene = job.build(&ctx);
    let build = t.elapsed();
    let g = scene.gpu.clone().expect("gpu scene");
    println!(
        "1M scatter: prepare {prepare:?}, background build {build:?} (layout {:?}, record {:?}, compile {:?}, upload {:?}), {} points, {} segments, {} mesh vtx, {:.1} MB, {} layers",
        scene.timings.layout,
        scene.timings.record,
        scene.timings.tessellate,
        scene.timings.upload,
        g.counts[0],
        g.counts[1],
        g.counts[2],
        g.bytes as f64 / 1e6,
        g.layers.len(),
    );
    let t = Instant::now();
    c.accept_scene(scene, Instant::now());
    let accept = t.elapsed();
    let (first, r) = perf::ui_frame(&ctx, &mut c, size, &state);
    assert!(r.build.is_none());
    let mut still = Vec::new();
    for _ in 0..300 {
        let (dt, r) = perf::ui_frame(&ctx, &mut c, size, &state);
        assert!(r.build.is_none());
        still.push(dt);
    }
    let (p50, p99) = (perf::p50(still.clone()), perf::p99(still));
    println!(
        "UI thread: relayout frame {relayout:?}, accept {accept:?} + first frame {first:?}, static p50 {p50:?} p99 {p99:?}"
    );
    for cached in [false, true] {
        let (wall, gpu_times) = g.time_gpu(&gpu, [perf::W, perf::H], 2.0, 12, cached);
        let wall_p50 = perf::p50(wall[2..].to_vec());
        let gpu_p50 = (!gpu_times.is_empty()).then(|| perf::p50(gpu_times[2..].to_vec()));
        println!(
            "GPU ({}): 1M points at ppp 2, {}: submit→done p50 {wall_p50:?}, timestamp p50 {gpu_p50:?}",
            gpu.info.name,
            if cached {
                "static frame (layer cache blit)"
            } else {
                "full redraw (cache miss)"
            }
        );
    }
    // 列式快路径：后台构建（布局 + 记录 + 编译 + 上传）≤ 0.5 s（P2 时 3.2 s，布局逐行建 Element）。
    assert!(
        build <= Duration::from_millis(500),
        "1M scatter background build {build:?}"
    );
    assert!(p50 <= Duration::from_micros(80), "static frame p50 {p50:?}");
    assert!(p99 < Duration::from_micros(200), "static frame p99 {p99:?}");
    assert!(
        accept + first < Duration::from_micros(400),
        "first frame {:?}",
        accept + first
    );
}

/// 1000 万点（docs/eguichart-gpu-design.md §6.1 / §6.2、§2.15）：散点走密度模式（每个点都计入物理像素计数），
/// 折线 / 面积走物理像素列 M4。UI 线程每帧与 N 无关；后台构建（prepare 之后：布局 + 记录 + 编译 + 上传）；
/// GPU 的密度 pass = 缓存失效那一帧的累积 + 着色。
#[test]
fn gpu_ten_million_points_density_and_line() {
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
    let n = 10_000_000;
    let size = vec2(perf::W, perf::H);
    let state = ChartState::default();
    let mut report = Vec::new();
    for kind in ["point", "line", "area"] {
        // 换入 + 第一帧只量一次时会被冷启动尖峰带偏（安静机器上 10M 折线多数 100～155 µs，偶尔单次 405 µs，
        // perf-audit 2026-12-01）：每种重建几张全新的图各量一次，关卡取中位数；其余数字用第一张图。
        let samples = if kind == "point" { 3 } else { 5 };
        let mut firsts = Vec::new();
        let mut kept = None;
        for _ in 0..samples {
            let mut c = if kind == "point" {
                perf::scatter(n)
            } else {
                perf::series(kind, n)
            };
            c.set_gpu(Some(gpu.clone()));
            c.set_sync_budget(Duration::ZERO);
            let t = Instant::now();
            c.core_mut().prepare().unwrap();
            let prepare = t.elapsed();
            let (relayout, r) = perf::ui_frame(&ctx, &mut c, size, &state);
            let job = r.build.expect("10M builds in the background");
            assert!(c.begin_build(&job));
            let t = Instant::now();
            let mut coarse = None;
            let scene = job.build_progressive(&ctx, |_| coarse = Some(t.elapsed()));
            let build = t.elapsed();
            let g = scene.gpu.clone().expect("gpu scene");
            let timings = scene.timings;
            let t = Instant::now();
            c.accept_scene(scene, Instant::now());
            let accept = t.elapsed();
            let (first, _) = perf::ui_frame(&ctx, &mut c, size, &state);
            firsts.push(accept + first);
            if kept.is_none() {
                kept = Some((
                    c, g, timings, prepare, relayout, coarse, build, accept, first,
                ));
            }
        }
        let (mut c, g, timings, prepare, relayout, coarse, build, accept, first) =
            kept.expect("at least one sample");
        let first_p50 = perf::p50(firsts.clone());
        if let Some(coarse) = coarse {
            println!("  progressive: coarse scene after {coarse:?}");
        }
        let mut still = Vec::new();
        for _ in 0..300 {
            let (dt, r) = perf::ui_frame(&ctx, &mut c, size, &state);
            assert!(r.build.is_none());
            still.push(dt);
        }
        let (p50, p99) = (perf::p50(still.clone()), perf::p99(still));
        let fill = g.time_cache_fill(&gpu, [perf::W, perf::H], 2.0, 12);
        let fill_p50 = perf::p50(fill[2..].to_vec());
        // 关卡用最小值：GPU 与显示合成器、其他进程共用，单次墙钟会被别人的提交拉长（同一台机器上 p50 在 20～34 ms 间跳）。
        let fill_min = fill[2..].iter().copied().min().unwrap_or_default();
        let (wall, _) = g.time_gpu(&gpu, [perf::W, perf::H], 2.0, 8, true);
        let blit_p50 = perf::p50(wall[2..].to_vec());
        println!(
            "10M {kind}: prepare {prepare:?}, background build {build:?} (layout {:?}, record {:?}, compile {:?}, upload {:?}), fields {}, points {}, {:.1} MB",
            timings.layout,
            timings.record,
            timings.tessellate,
            timings.upload,
            g.field_count(),
            g.counts[0],
            g.bytes as f64 / 1e6,
        );
        println!(
            "  UI thread: relayout frame {relayout:?}, accept {accept:?} + first {first:?} (p50 of {} fresh charts {first_p50:?}: {firsts:?}), static p50 {p50:?} p99 {p99:?}; GPU ({}): cache fill min {fill_min:?} p50 {fill_p50:?}, static frame p50 {blit_p50:?}",
            firsts.len(),
            gpu.info.name
        );
        // 渐进绘制：1000 万点的散点先在 0.5 s 内给出抽样的粗略场景（折线 / 面积按像素列 M4，完整构建就够快）。
        if kind == "point" {
            assert!(
                coarse.is_some_and(|c| c <= Duration::from_millis(500)),
                "{kind} coarse {coarse:?}"
            );
        } else {
            assert!(coarse.is_none(), "{kind} is not progressive");
        }
        report.push((kind, build, p99, first_p50, fill_min, g.field_count()));
    }
    for (kind, build, p99, first, fill, fields) in report {
        if kind == "point" {
            assert_eq!(fields, 1, "10M scatter is a density field");
            // 密度 pass（累积 1000 万个点 + 着色；墙钟，含临时 buffer 分配与提交），取 10 次的最小值。§2.22 起 `cs_max`
            // 按 16 × 16 块归约；安静机器上（perf-audit 2026-12-01，Iris Plus，13 次）最小值 17.2～20.5 ms。关卡 = 设计目标
            // 25 ms（约 1.2～1.45×：最小值本身已滤掉别的进程的提交，剩下的是 GPU 频率 / 温度的漂移）。
            println!("density pass {fill:?} (gate 25 ms)");
            assert!(fill <= Duration::from_millis(25), "density pass {fill:?}");
        }
        assert!(
            build <= Duration::from_millis(1500),
            "{kind} build {build:?}"
        );
        assert!(
            p99 <= Duration::from_micros(80),
            "{kind} static p99 {p99:?}"
        );
        // 换入 + 第一帧的中位数（安静机器，13 次：点 25～65 µs、折线 100～155 µs、面积 55～135 µs），上限 400 µs
        // 约 2.6×，留给负载下的抖动；折线单样本的冷启动尖峰（一次 405 µs）由中位数滤掉。
        assert!(
            first < Duration::from_micros(400),
            "{kind} accept + first p50 {first:?}"
        );
    }
}
