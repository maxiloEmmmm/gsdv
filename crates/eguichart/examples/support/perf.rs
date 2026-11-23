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

/// 带字体的 egui 上下文（跑一帧让字体就绪）。
pub fn context() -> egui::Context {
    let ctx = egui::Context::default();
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(W, H))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |_| {});
    // 没有 GPU：丢弃纹理增量（debug 下未处理的增量会断言）。
    out.textures_delta.clear();
    ctx
}

fn chart(spec: &str) -> Chart {
    Chart::new(Opt::from_json(&serde_json::from_str(spec).unwrap()))
}

fn rect(w: f32) -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(w, H))
}

/// 画一帧（图表 + 浮层）并细分，返回网格顶点数。
pub fn frame(ctx: &egui::Context, c: &mut Chart, r: Rect, state: &ChartState) -> usize {
    let shapes: Vec<ClippedShape> = c
        .frame_shapes(ctx, r, state, Instant::now(), 1.0)
        .into_iter()
        .map(|(clip_rect, shape)| ClippedShape::new(clip_rect, shape))
        .collect();
    ctx.tessellate(shapes, 1.0)
        .iter()
        .map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
            _ => 0,
        })
        .sum()
}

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
