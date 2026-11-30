//! P7 交互关卡（feature `gpu`，仅 release 检查耗时；没有 adapter 时跳过）：100 万点散点、10 万根柱上
//! 悬停（tooltip + 高亮）、框选高亮、滚轮缩放时 UI 线程每帧（输入 → 动作 → 应用 → `show_scene`）≤ 80 µs。
//! 状态变化只写 GPU 状态 buffer（不重建场景）；缩放改窗口仿射，重新布局在后台（这里只开始、不等它）。
//!
//! `cargo test -p eguichart --release --features gpu --test interact_perf_gates -- --nocapture`

#![cfg(feature = "gpu")]
#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

#[path = "../examples/support/perf.rs"]
mod perf;

use egui::vec2;
use eguichart::gpu::ChartGpu;
use eguichart::gpu::wgpu;
use eguichart::{Chart, ChartState, Table};
use std::time::{Duration, Instant};
use termchart::Column;
use termchart::interaction::Input;

const INTERACTION: &str = r#""interaction":{"elementHighlight":true,"brushXHighlight":true,"sliderWheel":true},"state":{"inactive":{"opacity":0.3}},"animate":false"#;

fn scatter(n: usize) -> Chart {
    let mut t = Table::new();
    t.set_column(
        "x",
        Column::Num((0..n).map(|i| ((i * 7919) % 100_003) as f64).collect()),
    );
    t.set_column(
        "y",
        Column::Num(
            (0..n)
                .map(|i| ((i as f64) * 0.013).sin() * 100.0 + ((i * 7919) % 41) as f64 - 20.0)
                .collect(),
        ),
    );
    // 逐点画（不走密度）：交互状态作用在每个点上。
    let mut c = Chart::from_json(&format!(
        r#"{{"type":"point","encode":{{"x":"x","y":"y"}},"style":{{"density":false}},{INTERACTION}}}"#
    ))
    .expect("spec");
    c.set_animate_enter(false);
    c.set_data(t);
    c
}

fn bars(n: usize) -> Chart {
    let mut t = Table::new();
    t.set_column("x", Column::Num((0..n).map(|i| i as f64).collect()));
    t.set_column(
        "v",
        Column::Num((0..n).map(|i| 10.0 + ((i * 37) % 50) as f64).collect()),
    );
    let mut c = Chart::from_json(&format!(
        r#"{{"type":"interval","encode":{{"x":"x","y":"v"}},{INTERACTION}}}"#
    ))
    .expect("spec");
    c.set_animate_enter(false);
    c.set_data(t);
    c
}

struct Gate {
    name: &'static str,
    hover: (Duration, Duration),
    /// 渲染端 `prepare` 录制状态改动（暂存带）的 p50 / p99。
    flush: (Duration, Duration),
    /// 悬停移动后一帧的 GPU 墙钟 p50（层缓存的底图不重画，悬停的图元画在覆盖层）与对照：
    /// 改选中（作废底图、整层重画）后一帧的 p50。
    hover_gpu: (Duration, Duration),
    /// 没有悬停时一帧的 GPU 墙钟 p50（只贴层缓存）。
    idle_gpu: Duration,
    brush: (Duration, Duration),
    zoom: (Duration, Duration),
    rebuilt: bool,
}

/// 一帧：输入 → 动作 → 应用 → `show_scene`（宿主的 UI 线程工作）。返回耗时。
fn frame(ctx: &egui::Context, c: &mut Chart, state: &mut ChartState, input: Input) -> Duration {
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            vec2(perf::W + 16.0, perf::H + 16.0),
        )),
        ..Default::default()
    };
    let mut dt = Duration::ZERO;
    let mut out = ctx.run_ui(raw, |ui| {
        let t = Instant::now();
        for a in c.handle(state, input) {
            state.apply(a);
        }
        let r = c.show_scene(ui, vec2(perf::W, perf::H), state);
        // 宿主：后台构建（缩放后的重新布局）开始后不等它。
        if let Some(job) = r.build {
            c.begin_build(&job);
        }
        dt = t.elapsed();
    });
    out.textures_delta.clear();
    dt
}

fn run(name: &'static str, mut c: Chart, gpu: &ChartGpu) -> Gate {
    let ctx = perf::context();
    c.set_gpu(Some(gpu.clone()));
    c.set_sync_budget(Duration::ZERO);
    c.core_mut().prepare().unwrap();
    let mut state = ChartState::default();
    let (_, r) = perf::ui_frame(&ctx, &mut c, vec2(perf::W, perf::H), &state);
    let job = r.build.expect("large chart builds in the background");
    assert!(c.begin_build(&job));
    let t = Instant::now();
    let scene = job.build(&ctx);
    let build = t.elapsed();
    assert!(
        scene.gpu.as_ref().is_some_and(|g| g.state.is_some()),
        "{name}: GPU state buffer"
    );
    c.accept_scene(scene, Instant::now());
    let generation = c.scene().expect("scene").generation;
    let plot = c.plan().expect("plan").views[0].plot;
    let at = |f: f32, g: f32| {
        (
            (plot.min.x + plot.width() * f) as u16,
            (plot.min.y + plot.height() * g) as u16,
        )
    };
    // 悬停：指针沿绘图区移动（每帧一次命中 + tooltip + 高亮写一两个字节）。
    // 渲染端：paint 回调的 `prepare` 把状态改动经暂存带录进 encoder（这里每帧录进一个 encoder 再提交）。
    let g0 = c.scene().and_then(|s| s.gpu.clone()).expect("gpu scene");
    let mut hover = Vec::new();
    let mut flush: Vec<Duration> = Vec::new();
    // 图表先显示一会儿再悬停（应用里总是这样）：空闲帧里预热 tooltip 字体（`tip_text`，每帧一小步），
    // 量的是稳定悬停的每帧开销。第一次悬停现排的开销见 §2.22。
    for _ in 0..100 {
        frame(&ctx, &mut c, &mut state, Input::Leave);
    }
    for i in 0..400 {
        let (x, y) = at(
            0.05 + 0.9 * (i as f32 / 400.0),
            0.3 + 0.4 * ((i as f32) * 0.05).sin(),
        );
        hover.push(frame(&ctx, &mut c, &mut state, Input::Move(x, y)));
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let t = Instant::now();
        g0.flush_state(&gpu.queue, &mut enc, None);
        flush.push(t.elapsed());
        gpu.queue.submit([enc.finish()]);
        // 应用里下一帧的 `prepare` 在这一帧的提交完成之后（垂直同步），暂存块已经回到暂存带。
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }
    assert!(!g0.state.as_ref().is_some_and(|s| s.has_pending()));
    // GPU：悬停移动（热集合变了）后一帧 vs 选中变了（作废层缓存）后一帧。
    let g = c.scene().and_then(|s| s.gpu.clone()).expect("gpu scene");
    let st = g.state.clone().expect("gpu state");
    let size = [perf::W, perf::H];
    let mut hover_gpu = g.time_state_frames(gpu, size, 2.0, 12, &mut |i| {
        let (x, y) = at(0.1 + 0.07 * i as f32, 0.9);
        for a in c.handle(&state, Input::Move(x, y)) {
            state.apply(a);
        }
        st.sync(&state, &[]);
    });
    assert!(st.has_hot(), "{name}: hover uses the hot set");
    let keys: Vec<_> = state.active.iter().cloned().collect();
    let mut redraw = g.time_state_frames(gpu, size, 2.0, 6, &mut |i| {
        let mut s = state.clone();
        if i % 2 == 0 {
            s.selected.extend(keys.iter().cloned());
        }
        st.sync(&s, &[]);
    });
    // 对照：没有悬停（只贴层缓存、不画覆盖层）。
    let mut idle = g.time_state_frames(gpu, size, 2.0, 12, &mut |_| {
        st.sync(&ChartState::default(), &[]);
    });
    st.sync(&state, &[]);
    hover_gpu.drain(..2);
    redraw.drain(..1);
    idle.drain(..2);
    frame(&ctx, &mut c, &mut state, Input::Leave);
    // 框选高亮：拖出一个框（区域高亮，O(1)）。
    let (x0, y0) = at(0.1, 0.2);
    frame(&ctx, &mut c, &mut state, Input::DragStart(x0, y0));
    let mut brush = Vec::new();
    for i in 0..300 {
        let (x, y) = at(0.15 + 0.8 * (i as f32 / 300.0), 0.8);
        brush.push(frame(&ctx, &mut c, &mut state, Input::Drag(x, y)));
    }
    let (x, y) = at(0.95, 0.8);
    frame(&ctx, &mut c, &mut state, Input::DragEnd(x, y));
    let rebuilt = c.scene().expect("scene").generation != generation;
    assert!(
        state.active_region.is_some(),
        "{name}: brush highlight set the region"
    );
    // 滚轮缩放：视口变了（布局键变了），旧场景按窗口仿射画；后台重建只开始、不等。
    frame(&ctx, &mut c, &mut state, Input::Leave);
    let mut zoom = Vec::new();
    let mut zoomed = false;
    for i in 0..300 {
        let (x, y) = at(0.5, 0.5);
        let d = if (i / 30) % 2 == 0 { 1 } else { -1 };
        // 缩放只在图表有焦点或按住 Ctrl 时生效（egui 层）；这里直接给图表输入。
        zoom.push(frame(&ctx, &mut c, &mut state, Input::Wheel(x, y, d)));
        zoomed |= state.viewport_x.contains_key(&0);
    }
    assert!(zoomed, "{name}: wheel zoom set the x window");
    println!(
        "{name}: background build {build:?}; GPU state {} elements, {} slots",
        c.scene()
            .and_then(|s| s.gpu.as_ref())
            .and_then(|g| g.state.as_ref())
            .map_or(0, |s| s.meta.elems.len()),
        c.scene()
            .and_then(|s| s.gpu.as_ref())
            .and_then(|g| g.state.as_ref())
            .map_or(0, |s| s.meta.slots.len()),
    );
    Gate {
        name,
        hover: (perf::p50(hover.clone()), perf::p99(hover)),
        flush: {
            // 前几次是暂存带第一次分配映射块（每个 `ChartGpu` 一次，之后循环复用）。
            flush.drain(..8);
            (perf::p50(flush.clone()), perf::p99(flush))
        },
        hover_gpu: (perf::p50(hover_gpu), perf::p50(redraw)),
        idle_gpu: perf::p50(idle),
        brush: (perf::p50(brush.clone()), perf::p99(brush)),
        zoom: (perf::p50(zoom.clone()), perf::p99(zoom)),
        rebuilt,
    }
}

#[test]
fn hover_brush_zoom_frames_stay_under_80us_on_the_gpu_path() {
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
    let gates = [
        run("1M scatter", scatter(1_000_000), &gpu),
        run("100k bars", bars(100_000), &gpu),
    ];
    let mut failures = Vec::new();
    for g in &gates {
        println!(
            "{:<11} UI thread p50 / p99: hover {:?} / {:?}, brush {:?} / {:?}, zoom {:?} / {:?}",
            g.name, g.hover.0, g.hover.1, g.brush.0, g.brush.1, g.zoom.0, g.zoom.1
        );
        println!(
            "{:<11} render-side state flush p50 / p99: {:?} / {:?}",
            g.name, g.flush.0, g.flush.1
        );
        println!(
            "{:<11} GPU frame after hover move p50 {:?} (overlay); after selection change p50 {:?} (layer redraw); no hover p50 {:?}",
            g.name, g.hover_gpu.0, g.hover_gpu.1, g.idle_gpu
        );
        assert!(!g.rebuilt, "{}: hover / brush rebuilt the scene", g.name);
        // 关卡：悬停、框选、缩放 p50 ≤ 80 µs（与 P2 / P5 的静止帧关卡同口径；悬停的热集合只写 64 B 的全局、
        // tooltip 文字测量与绘制共用一次排版，fix-r1 实测 p50 55～62 µs）。UI 线程不再 `write_buffer`（状态改动
        // 在 `prepare` 里经暂存带录制，§2.21）：框选、缩放 p99 实测 5～25 µs，关卡 100 µs；悬停 p99 剩下的是
        // tooltip。§2.22 起数字串按字符拼（`tip_text`，不交给 egui 排版）、阴影网格缓存：负载约 5 时 p99 110～170 µs，
        // 关卡 300 → 200 µs（负载 20 以上 master 与本轮都会超，见 §2.22 的交替对照）。
        for (what, (p50, p99)) in [("hover", g.hover), ("brush", g.brush), ("zoom", g.zoom)] {
            let p99_limit = if what == "hover" { 200 } else { 100 };
            if p50 > Duration::from_micros(80) || p99 > Duration::from_micros(p99_limit) {
                failures.push(format!("{} {what} p50 {p50:?} p99 {p99:?}", g.name));
            }
        }
        // 渲染端：状态改动录进 encoder（复用映射好的块，不新建 buffer）p50 ≤ 10 µs、p99 ≤ 100 µs（实测 1 / 4～40 µs）。
        if g.flush.0 > Duration::from_micros(10) || g.flush.1 > Duration::from_micros(100) {
            failures.push(format!(
                "{} state flush p50 {:?} p99 {:?}",
                g.name, g.flush.0, g.flush.1
            ));
        }
        // GPU：悬停移动后一帧不重画走层缓存的层（整层重画约 90～120 ms），覆盖层只画悬停图元的实例区间
        // （§2.21：之前对 100 万个实例逐个剔除，约 14～17 ms）：覆盖层本身（与没有悬停的一帧之差）< 1 ms。
        if g.name == "1M scatter"
            && (g.hover_gpu.0 > g.idle_gpu + Duration::from_millis(1)
                || g.hover_gpu.0 * 3 > g.hover_gpu.1)
        {
            failures.push(format!(
                "{} GPU frame after hover {:?} (no hover {:?}, layer redraw {:?})",
                g.name, g.hover_gpu.0, g.idle_gpu, g.hover_gpu.1
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}
