//! eguichart 基准：每个场景一帧的全部工作（数据更新 → layout → 画 → egui 细分）。
//!
//! 运行：`cargo run --release -p eguichart --example bench`

#[path = "support/perf.rs"]
mod perf;

use std::time::Duration;

fn row(name: &str, v: Vec<Duration>) {
    let n = v.len();
    let (p50, p99) = (perf::p50(v.clone()), perf::p99(v));
    println!("| {name} | {n} | {p50:.2?} | {p99:.2?} |");
}

fn main() {
    let ctx = perf::context();
    println!("画布 {}×{} 逻辑像素，ppp 1。", perf::W, perf::H);
    println!();
    println!("| 场景 | 次数 | p50 | p99 |");
    println!("|---|---:|---:|---:|");
    let (v, points) = perf::million_point_line(&ctx, 20);
    row(
        &format!("100 万点折线 layout + 画 + 细分（降采样后 {points} 点）"),
        v,
    );
    let (v, points) = perf::area(&ctx, 100_000, 20);
    row(
        &format!("10 万点面积 layout + 画 + 细分（降采样后 {points} 点）"),
        v,
    );
    row(
        "Top 20 替换（约 300 行）+ layout + 画 + 细分",
        perf::top20_replace(&ctx, 300),
    );
    row(
        "流式追加（iperf3 5 系列，60 s 窗口）+ 整帧",
        perf::streaming_append(&ctx),
    );
    row("悬停：命中 + tooltip + 整帧细分", perf::hover(&ctx, 500));
    stages(&ctx);
    ui_thread(&ctx);
}

fn p50(v: impl Iterator<Item = Duration>) -> Duration {
    perf::p50(v.collect())
}

/// 场景构建分列（p50）：prepare / layout / 场景构建（记录 IR）/ 细分 / egui 细分 / 上传。
fn stages(ctx: &egui::Context) {
    #[cfg(feature = "gpu")]
    let gpu = match eguichart::gpu::ChartGpu::headless() {
        Ok(gpu) => {
            println!();
            println!(
                "GPU：{} ({:?}, {:?})",
                gpu.info.name, gpu.info.device_type, gpu.info.backend
            );
            Some(gpu)
        }
        Err(e) => {
            println!("no wgpu adapter: {e}（不测上传）");
            None
        }
    };
    println!();
    println!("场景构建分列（960×540，ppp 2，p50；上传需要 `--features gpu`）：");
    println!();
    println!(
        "| 场景 | prepare | layout | 场景构建（IR） | 细分 | egui 细分 | 上传 | 上传字节 | 顶点 | 图元 |"
    );
    println!("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
    for name in perf::SCENARIOS {
        let iters = if name.ends_with("1m") || name.ends_with("100k") {
            8
        } else {
            30
        };
        let v = perf::stages(
            ctx,
            name,
            iters,
            #[cfg(feature = "gpu")]
            gpu.as_ref(),
        );
        let last = v.last().copied().unwrap_or_default();
        println!(
            "| {name} | {:.2?} | {:.2?} | {:.2?} | {:.2?} | {:.2?} | {:.2?} | {} | {} | {} |",
            p50(v.iter().map(|s| s.prepare)),
            p50(v.iter().map(|s| s.layout)),
            p50(v.iter().map(|s| s.record)),
            p50(v.iter().map(|s| s.tessellate)),
            p50(v.iter().map(|s| s.egui)),
            p50(v.iter().map(|s| s.upload)),
            last.upload_bytes,
            last.vertices,
            last.prims,
        );
    }
}

/// UI 线程（场景在后台建好）：重新布局那一帧 / 场景到达后第一帧 / 静止帧，p50 / p99。
fn ui_thread(ctx: &egui::Context) {
    println!();
    println!("UI 线程 `show_scene`（场景在后台构建，ppp 1）：");
    println!();
    println!("| 场景 | 重新布局帧 p50 / p99 | 场景到达后第一帧 p50 / p99 | 静止帧 p50 / p99 |");
    println!("|---|---:|---:|---:|");
    for name in perf::SCENARIOS {
        let iters = if name.ends_with("1m") || name.ends_with("100k") {
            8
        } else {
            40
        };
        let (a, b, c) = perf::ui_thread(ctx, name, iters);
        let f = |v: Vec<Duration>| format!("{:.1?} / {:.1?}", perf::p50(v.clone()), perf::p99(v));
        println!("| {name} | {} | {} | {} |", f(a), f(b), f(c));
    }
}
