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
}
