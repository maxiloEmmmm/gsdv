//! 性能场景（`examples/bench.rs` 与 `tests/perf_gates.rs` 共用）：每个场景返回每次迭代的耗时。
//!
//! 一次迭代 = 宿主一帧里图表的全部工作：数据更新 → layout（缓存未命中时）→ 画到 egui `Shape`
//! → egui 细分成三角形网格（`Context::tessellate`，上传 GPU 之前的最后一步）。

#![allow(dead_code)]

#[path = "../../../termchart/examples/support/iperf3.rs"]
mod iperf3;
#[path = "../../../termchart/examples/support/ps.rs"]
mod ps;

use egui::epaint::ClippedShape;
use egui::{Pos2, Rect, vec2};
use eguichart::{Chart, ChartState, Input, Opt, Table, Value};
use std::time::{Duration, Instant};
use termchart::Column;

/// 画布宽度（逻辑像素）。
pub const W: f32 = 960.0;
/// 画布高度。
pub const H: f32 = 540.0;

/// 性能关卡互斥：`cargo test` 默认并行跑测试，计时的关卡和别的关卡（百万点布局、几十 MB 的分配）同时跑时，
/// 4 核机器上 µs 级的关卡 p99 翻倍（§2.20）。每个计时关卡开头拿这把锁，关卡之间串行，与 `--test-threads=1` 一样。
pub fn exclusive() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// 带字体的 egui 上下文（跑一帧让字体就绪），并 [`settle`]：每个关卡开始前上一个测试留下的垃圾已经释放完。
pub fn context() -> egui::Context {
    let ctx = egui::Context::default();
    settle(&ctx);
    ctx
}

/// 测量前让环境安静下来：等后台释放线程把之前的旧场景（几十 MB）释放完（否则它与测量争内存分配器，
/// `--test-threads=1` 时排在大图测试之后的关卡 p99 翻倍，§2.20），再跑两帧空的 egui pass（字体就绪、
/// 帧末的 galley 缓存 / 图集整理跑过）。
pub fn settle(ctx: &egui::Context) {
    eguichart::build::flush_background_drops();
    for _ in 0..2 {
        let mut out = ctx.run_ui(raw_input(), |_| {});
        // 没有 GPU：丢弃纹理增量（debug 下未处理的增量会断言）。
        out.textures_delta.clear();
    }
}

fn raw_input() -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(W + 16.0, H + 16.0))),
        ..Default::default()
    }
}

fn chart(spec: &str) -> Chart {
    Chart::new(Opt::from_json(&serde_json::from_str(spec).unwrap()))
}

fn rect(w: f32) -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(w, H))
}

/// 画一帧（图表 + 浮层）并细分，返回网格顶点数。走完整的 egui pass（`run_ui`）：宿主的一帧就是这样，
/// 帧末的 galley 缓存整理也要跑（之前直接调 `frame_shapes`，缓存只增不减，悬停越久越慢）。
pub fn frame(ctx: &egui::Context, c: &mut Chart, r: Rect, state: &ChartState) -> usize {
    let mut out = ctx.run_ui(raw_input(), |ui| {
        let painter = ui.painter();
        for (clip, shape) in c.frame_shapes(ui.ctx(), r, state, Instant::now(), 1.0) {
            painter.with_clip_rect(clip).add(shape);
        }
    });
    out.textures_delta.clear();
    let shapes: Vec<ClippedShape> = out.shapes;
    ctx.tessellate(shapes, 1.0)
        .iter()
        .map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
            _ => 0,
        })
        .sum()
}

/// 测量前不计时的预热迭代数。
pub const WARM_UP: usize = 3;

/// 99 分位。
pub fn p99(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[((v.len() - 1) as f64 * 0.99) as usize]
}

/// 中位数。
pub fn p50(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

/// 100 万点折线：每次换宽度（布局缓存未命中），layout + 画 + 细分。返回（耗时，折线点数）。
pub fn million_point_line(ctx: &egui::Context, iters: usize) -> (Vec<Duration>, usize) {
    let n = 1_000_000;
    let mut table = Table::new();
    table.set_column("x", Column::Num((0..n).map(|i| i as f64).collect()));
    table.set_column(
        "y",
        Column::Num((0..n).map(|i| ((i as f64) * 0.001).sin() * 100.0).collect()),
    );
    let mut c = chart(r#"{"type":"line","encode":{"x":"x","y":"y"},"animate":false}"#);
    c.set_animate_enter(false);
    c.set_data(table);
    c.core_mut().prepare().unwrap();
    for i in 0..WARM_UP {
        frame(
            ctx,
            &mut c,
            rect(W - 2.0 - i as f32),
            &ChartState::default(),
        );
    }
    settle(ctx);
    let mut samples = Vec::new();
    let mut points = 0;
    for i in 0..iters {
        let t = Instant::now();
        frame(
            ctx,
            &mut c,
            rect(W - (i % 2) as f32),
            &ChartState::default(),
        );
        samples.push(t.elapsed());
        points = c.plan().unwrap().elements[0].points.len();
    }
    (samples, points)
}

/// `n` 点面积图（锯齿数据，正负交替跨过基线）：每次换宽度（布局缓存未命中），layout + 画 + 细分。
/// 返回（耗时，面积上边的点数）。
pub fn area(ctx: &egui::Context, n: usize, iters: usize) -> (Vec<Duration>, usize) {
    let mut table = Table::new();
    table.set_column("x", Column::Num((0..n).map(|i| i as f64).collect()));
    table.set_column(
        "y",
        Column::Num(
            (0..n)
                .map(|i| ((i as f64) * 0.0007).sin() * 100.0 + ((i * 7919) % 41) as f64 - 20.0)
                .collect(),
        ),
    );
    let mut c = chart(r#"{"type":"area","encode":{"x":"x","y":"y"},"animate":false}"#);
    c.set_animate_enter(false);
    c.set_data(table);
    c.core_mut().prepare().unwrap();
    for i in 0..WARM_UP {
        frame(
            ctx,
            &mut c,
            rect(W - 2.0 - i as f32),
            &ChartState::default(),
        );
    }
    settle(ctx);
    let mut samples = Vec::new();
    let mut points = 0;
    for i in 0..iters {
        let t = Instant::now();
        frame(
            ctx,
            &mut c,
            rect(W - (i % 2) as f32),
            &ChartState::default(),
        );
        samples.push(t.elapsed());
        points = c.plan().unwrap().elements[0].points.len() / 2;
    }
    (samples, points)
}

/// Top 20 进程（ps）：每次替换整张表（约 300 行），groupX + sortX + slice，横向条形 + 标签。
pub fn top20_replace(ctx: &egui::Context, iters: usize) -> Vec<Duration> {
    let mut c = chart(
        r#"{"type":"interval","encode":{"x":"name","y":"cpu","color":"name"},
        "transform":[{"type":"groupX","y":"sum"},{"type":"sortX","by":"y","reverse":true,"slice":20}],
        "coordinate":{"transform":[{"type":"transpose"}]},"labels":[{"text":"cpu","formatter":".1f"}],
        "legend":false,"animate":false}"#,
    );
    c.set_animate_enter(false);
    c.set_animate_updates(false);
    let mut samples = Vec::new();
    for tick in 0..iters {
        let mut rows = ps::demo(tick as u32);
        rows.extend((0..275).map(|i| (format!("proc{i}"), (i % 13) as f64 * 0.1)));
        let table = Table::from_rows(
            rows.iter()
                .map(|(n, c)| vec![("name", Value::from(n.as_str())), ("cpu", Value::Num(*c))]),
        );
        let t = Instant::now();
        c.set_data(table);
        frame(ctx, &mut c, rect(W), &ChartState::default());
        samples.push(t.elapsed());
    }
    samples
}

fn push_iperf(c: &mut Chart, second: u32) {
    let rows = iperf3::parse_line(&iperf3::demo_line(second, 4), true);
    c.core_mut().push_rows(rows.into_iter().map(|s| {
        vec![
            ("t", Value::Num(s.t)),
            ("stream", Value::from(s.stream)),
            ("mbps", Value::Num(s.mbps)),
        ]
    }));
}

/// iperf3 流式追加：每秒 5 行（4 流 + SUM），60 秒窗口，跑 300 秒，统计窗口满之后。
pub fn streaming_append(ctx: &egui::Context) -> Vec<Duration> {
    let mut c =
        chart(r#"{"type":"line","encode":{"x":"t","y":"mbps","color":"stream"},"animate":false}"#);
    c.set_animate_enter(false);
    c.set_animate_updates(false);
    c.core_mut().set_x_window("t", Some(60.0));
    let mut samples = Vec::new();
    for second in 1..=300 {
        let t = Instant::now();
        push_iperf(&mut c, second);
        frame(ctx, &mut c, rect(W), &ChartState::default());
        if second > 60 {
            samples.push(t.elapsed());
        }
    }
    samples
}

/// 悬停：指针扫过 60 秒 × 5 系列的折线，每帧命中 + tooltip 浮层 + 整帧细分（图元网格已缓存）。
pub fn hover(ctx: &egui::Context, iters: usize) -> Vec<Duration> {
    let mut c =
        chart(r#"{"type":"line","encode":{"x":"t","y":"mbps","color":"stream"},"animate":false}"#);
    c.set_animate_enter(false);
    for second in 1..=60 {
        push_iperf(&mut c, second);
    }
    let mut state = ChartState::default();
    frame(ctx, &mut c, rect(W), &state);
    // 预热：tooltip 文字的字形第一次用到时要光栅进字体图集（只发生一次，不是悬停的稳态成本）。
    for i in 0..WARM_UP {
        let x = 60 + (i * 7 % 840) as u16;
        for a in c.handle(&state, Input::Move(x, 240)) {
            state.apply(a);
        }
        frame(ctx, &mut c, rect(W), &state);
    }
    settle(ctx);
    let mut samples = Vec::new();
    for i in 0..iters {
        let t = Instant::now();
        let x = 60 + (i * 7 % 840) as u16;
        for a in c.handle(&state, Input::Move(x, 240)) {
            state.apply(a);
        }
        frame(ctx, &mut c, rect(W), &state);
        samples.push(t.elapsed());
    }
    samples
}

/// 悬停时 tooltip 确实出现（防止基准测的是空操作）。
pub fn hover_shows_tooltip(ctx: &egui::Context) -> bool {
    let mut c =
        chart(r#"{"type":"line","encode":{"x":"t","y":"mbps","color":"stream"},"animate":false}"#);
    c.set_animate_enter(false);
    for second in 1..=60 {
        push_iperf(&mut c, second);
    }
    let mut state = ChartState::default();
    let r = rect(W);
    frame(ctx, &mut c, r, &state);
    let before = c.paint_overlay(ctx, r, &state, 1.0).len();
    for a in c.handle(&state, Input::Move(480, 240)) {
        state.apply(a);
    }
    frame(ctx, &mut c, r, &state);
    c.paint_overlay(ctx, r, &state, 1.0).len() > before
}

// ───────────────────────── P1：场景构建分列与 UI 线程成本 ─────────────────────────

/// 分列基准的场景名。
pub const SCENARIOS: &[&str] = &[
    "bars_300",
    "top20_300",
    "stream_300",
    "scatter_10k",
    "area_10k",
    "area_100k",
    "line_1m",
];

/// 场景的 spec 与数据。
pub fn scenario(name: &str) -> (Chart, Table) {
    let num = |v: Vec<f64>| Column::Num(v);
    let wave = |n: usize, k: f64| -> Vec<f64> {
        (0..n)
            .map(|i| ((i as f64) * k).sin() * 100.0 + ((i * 7919) % 41) as f64 - 20.0)
            .collect()
    };
    let (spec, table) = match name {
        "bars_300" => {
            let rows = (0..300).map(|i| {
                vec![
                    ("g", Value::from(format!("c{i:03}").as_str())),
                    ("v", Value::Num(((i * 37) % 101) as f64)),
                    ("s", Value::from(["a", "b", "c", "d", "e"][i % 5])),
                ]
            });
            (
                r#"{"type":"interval","encode":{"x":"g","y":"v","color":"s"},"animate":false}"#,
                Table::from_rows(rows),
            )
        }
        "top20_300" => {
            let mut rows = ps::demo(1);
            rows.extend((0..275).map(|i| (format!("proc{i}"), (i % 13) as f64 * 0.1)));
            (
                r#"{"type":"interval","encode":{"x":"name","y":"cpu","color":"name"},
                "transform":[{"type":"groupX","y":"sum"},{"type":"sortX","by":"y","reverse":true,"slice":20}],
                "coordinate":{"transform":[{"type":"transpose"}]},"labels":[{"text":"cpu","formatter":".1f"}],
                "legend":false,"animate":false}"#,
                Table::from_rows(rows.iter().map(|(n, c)| {
                    vec![("name", Value::from(n.as_str())), ("cpu", Value::Num(*c))]
                })),
            )
        }
        "stream_300" => {
            let rows = (1..=60).flat_map(|second| {
                iperf3::parse_line(&iperf3::demo_line(second, 4), true)
                    .into_iter()
                    .map(|s| {
                        vec![
                            ("t", Value::Num(s.t)),
                            ("stream", Value::from(s.stream)),
                            ("mbps", Value::Num(s.mbps)),
                        ]
                    })
            });
            (
                r#"{"type":"line","encode":{"x":"t","y":"mbps","color":"stream"},"animate":false}"#,
                Table::from_rows(rows),
            )
        }
        "scatter_10k" => {
            let n = 10_000;
            let mut t = Table::new();
            t.set_column(
                "x",
                num((0..n).map(|i| ((i * 7919) % 10007) as f64).collect()),
            );
            t.set_column("y", num(wave(n, 0.013)));
            (
                r#"{"type":"point","encode":{"x":"x","y":"y"},"animate":false}"#,
                t,
            )
        }
        "area_10k" | "area_100k" => {
            let n = if name == "area_10k" { 10_000 } else { 100_000 };
            let mut t = Table::new();
            t.set_column("x", num((0..n).map(|i| i as f64).collect()));
            t.set_column("y", num(wave(n, 0.0007)));
            (
                r#"{"type":"area","encode":{"x":"x","y":"y"},"animate":false}"#,
                t,
            )
        }
        "line_1m" => {
            let n = 1_000_000;
            let mut t = Table::new();
            t.set_column("x", num((0..n).map(|i| i as f64).collect()));
            t.set_column(
                "y",
                num((0..n).map(|i| ((i as f64) * 0.001).sin() * 100.0).collect()),
            );
            (
                r#"{"type":"line","encode":{"x":"x","y":"y"},"animate":false}"#,
                t,
            )
        }
        other => panic!("unknown scenario {other}"),
    };
    let mut c = chart(spec);
    c.set_animate_enter(false);
    c.set_animate_updates(false);
    (c, table)
}

/// 一次场景构建的各阶段耗时。
#[derive(Clone, Copy, Debug, Default)]
pub struct Stages {
    /// termchart prepare（数据变换、比例尺、mark 几何）。
    pub prepare: Duration,
    /// eguichart 像素布局。
    pub layout: Duration,
    /// 场景构建（图元记录成 IR）。
    pub record: Duration,
    /// IR → egui 形状（CPU 路径细分）。
    pub tessellate: Duration,
    /// egui 把形状细分成三角形网格（`Context::tessellate`，宿主每帧都做）。
    pub egui: Duration,
    /// 网格上传到 GPU buffer（feature `gpu` 且有 adapter 时）。
    pub upload: Duration,
    /// 上传字节数。
    pub upload_bytes: u64,
    /// 网格顶点数。
    pub vertices: usize,
    /// IR 图元数。
    pub prims: usize,
}

/// 场景 `name` 构建 `iters` 次（每次重新 prepare、布局，宽度交替以避开缓存），ppp 2。
pub fn stages(
    ctx: &egui::Context,
    name: &str,
    iters: usize,
    #[cfg(feature = "gpu")] gpu: Option<&eguichart::gpu::ChartGpu>,
) -> Vec<Stages> {
    let (mut c, table) = scenario(name);
    let mut out = Vec::new();
    for i in 0..iters {
        c.set_data(table.clone());
        let t = Instant::now();
        c.core_mut().prepare().unwrap();
        let prepare = t.elapsed();
        let r = rect(W - (i % 2) as f32);
        let job = c
            .scene_job(r, &ChartState::default(), 2.0, Instant::now())
            .expect("job")
            .with_ir(true);
        let scene = job.build(ctx);
        let shapes: Vec<ClippedShape> = scene
            .output
            .iter()
            .map(|(clip, shape)| ClippedShape::new(*clip, shape.clone()))
            .collect();
        let t = Instant::now();
        let prims = ctx.tessellate(shapes, 2.0);
        let egui = t.elapsed();
        let vertices = prims
            .iter()
            .map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                _ => 0,
            })
            .sum();
        #[allow(unused_mut)]
        let (mut upload, mut upload_bytes) = (Duration::ZERO, 0);
        #[cfg(feature = "gpu")]
        if let Some(gpu) = gpu {
            let t = Instant::now();
            let meshes: Vec<_> = prims
                .iter()
                .filter_map(|p| match &p.primitive {
                    egui::epaint::Primitive::Mesh(m) => Some(gpu.upload_mesh(m)),
                    _ => None,
                })
                .collect();
            gpu.queue.submit([]);
            let _ = gpu
                .device
                .poll(eguichart::gpu::wgpu::PollType::wait_indefinitely());
            upload = t.elapsed();
            upload_bytes = meshes.iter().map(|m| m.bytes()).sum();
        }
        out.push(Stages {
            prepare,
            layout: scene.timings.layout,
            record: scene.timings.record,
            tessellate: scene.timings.tessellate,
            egui,
            upload,
            upload_bytes,
            vertices,
            prims: scene.ir.as_ref().map_or(0, |ir| ir.len()),
        });
    }
    out
}

/// UI 线程上 `show_scene` 的成本（场景在“后台”建好，同步预算为 0）。返回（重新布局那一帧，
/// 场景到达后的第一帧（含 `accept_scene`），之后的静止帧），各 `iters` 个样本。
pub fn ui_thread(
    ctx: &egui::Context,
    name: &str,
    iters: usize,
) -> (Vec<Duration>, Vec<Duration>, Vec<Duration>) {
    let (mut c, table) = scenario(name);
    c.set_data(table);
    c.core_mut().prepare().unwrap();
    c.set_sync_budget(Duration::ZERO);
    let state = ChartState::default();
    let (mut relayout, mut first, mut still) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..iters + WARM_UP {
        if i == WARM_UP {
            relayout.clear();
            first.clear();
            still.clear();
            settle(ctx);
        }
        let size = vec2(W - (i % 2) as f32, H);
        let (dt, r) = ui_frame(ctx, &mut c, size, &state);
        let job = r.build.expect("background job");
        relayout.push(dt);
        assert!(c.begin_build(&job));
        let scene = job.build(ctx);
        let t = Instant::now();
        c.accept_scene(scene, Instant::now());
        let accept = t.elapsed();
        let (dt, r) = ui_frame(ctx, &mut c, size, &state);
        assert!(r.build.is_none());
        first.push(accept + dt);
        let (dt, _) = ui_frame(ctx, &mut c, size, &state);
        still.push(dt);
    }
    (relayout, first, still)
}

pub fn ui_frame(
    ctx: &egui::Context,
    c: &mut Chart,
    size: egui::Vec2,
    state: &ChartState,
) -> (Duration, eguichart::ChartResponse) {
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(W + 16.0, H + 16.0))),
        ..Default::default()
    };
    let mut result = None;
    let mut out = ctx.run_ui(raw, |ui| {
        let t = Instant::now();
        let r = c.show_scene(ui, size, state);
        result = Some((t.elapsed(), r));
    });
    out.textures_delta.clear();
    result.expect("frame ran")
}

// ───────────────────────── 拾取：空间索引 ─────────────────────────

/// `n` 点散点图（x 打散、y 正弦加噪）的 spec 与数据。
pub fn scatter(n: usize) -> Chart {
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
    let mut c = chart(r#"{"type":"point","encode":{"x":"x","y":"y"},"animate":false}"#);
    c.set_animate_enter(false);
    c.set_data(t);
    c
}

/// `n` 点折线 / 面积（`kind`：`line` | `area`；x 递增，y 正弦 + 锯齿噪声）。
pub fn series(kind: &str, n: usize) -> Chart {
    let mut t = Table::new();
    t.set_column("x", Column::Num((0..n).map(|i| i as f64).collect()));
    t.set_column(
        "y",
        Column::Num(
            (0..n)
                .map(|i| ((i as f64) * 1e-5).sin() * 100.0 + ((i * 7919) % 41) as f64)
                .collect(),
        ),
    );
    let mut c = chart(&format!(
        r#"{{"type":"{kind}","encode":{{"x":"x","y":"y"}},"animate":false}}"#
    ));
    c.set_animate_enter(false);
    c.set_data(t);
    c
}

/// `n` 格热力图（600 列，值 0..97 重复）。
pub fn cells(n: usize) -> Chart {
    let mut t = Table::new();
    t.set_column("x", Column::Num((0..n).map(|i| (i % 600) as f64).collect()));
    t.set_column("y", Column::Num((0..n).map(|i| (i / 600) as f64).collect()));
    t.set_column(
        "v",
        Column::Num((0..n).map(|i| ((i * 31) % 97) as f64).collect()),
    );
    let mut c = chart(r#"{"type":"cell","encode":{"x":"x","y":"y","color":"v"},"animate":false}"#);
    c.set_animate_enter(false);
    c.set_data(t);
    c
}

/// 布局一次（960×540）：耗时与计划。
pub fn layout_once(
    ctx: &egui::Context,
    mut c: Chart,
) -> (Duration, std::sync::Arc<eguichart::plan::Plan>) {
    c.core_mut().prepare().expect("prepare");
    let t = Instant::now();
    let plan = c
        .layout(vec2(W, H), &ChartState::default(), ctx, Instant::now())
        .expect("plan");
    (t.elapsed(), plan)
}

/// `n` 点散点图布局后的计划（960×540）。
pub fn scatter_plan(ctx: &egui::Context, n: usize) -> std::sync::Arc<eguichart::plan::Plan> {
    scatter(n)
        .layout(vec2(W, H), &ChartState::default(), ctx, Instant::now())
        .expect("plan")
}

/// 指针在绘图区内随机移动时 `interact::pick` 的耗时（每次一个样本）。
pub fn pick(plan: &eguichart::plan::Plan, iters: usize) -> Vec<Duration> {
    let plot = plan.views[0].plot;
    let mut s = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 40) as f32 / (1u64 << 24) as f32
    };
    let mut hits = 0;
    let v = (0..iters)
        .map(|_| {
            let p = egui::pos2(
                plot.min.x + next() * plot.width(),
                plot.min.y + next() * plot.height(),
            );
            let t = Instant::now();
            let el = eguichart::interact::pick(plan, p);
            let dt = t.elapsed();
            hits += usize::from(el.is_some());
            std::hint::black_box(el);
            dt
        })
        .collect();
    assert!(hits > 0, "没有命中任何点");
    v
}
