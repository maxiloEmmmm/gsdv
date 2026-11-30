//! 性能关卡（仅 release 检查耗时）：数字来自 `cargo run --release -p eguichart --example bench`
//! 在 960×540 画布上的实测（见 `README.md`）。上限相对安静机器上实测 p99 的余量（2026-11-24，单独跑、
//! `--test-threads=1`、并行各三次）：100 万点折线 20 ms / 75 ms（~3.5×）、10 万点面积 6～8 ms / 20 ms（~3×；并行时
//! 偶尔整轮慢到 15～17 ms，见 §2.20）、Top 20 3.2 ms / 12 ms、流式追加 4.4 ms / 12 ms、悬停 p99 0.12～0.43 ms / 1.5 ms、p50 ~70 µs / 500 µs、
//! 拾取 p99 7 µs / 25 µs（悬停与拾取 2026-12-01 收紧）、100 万点散点布局 60 ms / 300 ms、30 万格布局 110 ms / 400 ms。计时关卡互斥（`perf::exclusive`），
//! 每个关卡开始前 `perf::settle`；用到后台释放线程（`accept_scene`）的场景关卡在 `scene_perf_gates.rs`（单独的进程，§2.20）。
//! 每次迭代 = 数据更新 → layout → 画到 egui `Shape` → egui 细分。
//!
//! 运行：`cargo test -p eguichart --release --test perf_gates`

#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

#[path = "../examples/support/perf.rs"]
mod perf;

use std::time::Duration;

#[cfg(not(debug_assertions))]
#[test]
fn million_point_line_layout_and_tessellate_stays_under_75ms() {
    let _quiet = perf::exclusive();
    let ctx = perf::context();
    let (v, points) = perf::million_point_line(&ctx, 10);
    let p = perf::p99(v);
    println!("p99 {p:?}");
    assert!(p < Duration::from_millis(75), "100 万点 p99 {p:?}");
    // M4 降采样：点数与像素宽度成正比，与数据量无关。
    assert!(points <= perf::W as usize * 4 + 8, "{points}");
}

#[cfg(not(debug_assertions))]
#[test]
fn hundred_k_point_area_layout_and_tessellate_stays_under_20ms() {
    let _quiet = perf::exclusive();
    let ctx = perf::context();
    let (v, points) = perf::area(&ctx, 100_000, 10);
    println!(
        "area p50 {:?} p99 {:?}",
        perf::p50(v.clone()),
        perf::p99(v.clone())
    );
    let p = perf::p99(v);
    println!("p99 {p:?}");
    // 面积用竖条 O(n) 三角化 + 上下两条边按像素列 M4（以前 earcut 在原始点上是平方级：10 万点约 15 s）。
    assert!(p < Duration::from_millis(20), "10 万点面积 p99 {p:?}");
    assert!(points <= perf::W as usize * 6 + 8, "{points}");
}

#[cfg(not(debug_assertions))]
#[test]
fn top20_replace_and_tessellate_stays_under_12ms() {
    let _quiet = perf::exclusive();
    let ctx = perf::context();
    let p = perf::p99(perf::top20_replace(&ctx, 200));
    println!("p99 {p:?}");
    assert!(p < Duration::from_millis(12), "Top 20 更新 p99 {p:?}");
}

#[cfg(not(debug_assertions))]
#[test]
fn streaming_append_and_tessellate_stays_under_12ms() {
    let _quiet = perf::exclusive();
    let ctx = perf::context();
    let p = perf::p99(perf::streaming_append(&ctx));
    println!("p99 {p:?}");
    assert!(p < Duration::from_millis(12), "流式追加 p99 {p:?}");
}

#[cfg(not(debug_assertions))]
#[test]
fn hover_frame_stays_under_1500us() {
    let _quiet = perf::exclusive();
    let ctx = perf::context();
    let v = perf::hover(&ctx, 300);
    let (p50, p99) = (perf::p50(v.clone()), perf::p99(v));
    println!("hover p50 {p50:?} p99 {p99:?}");
    // 安静机器（perf-audit 2026-12-01，4 次）：p99 115～122 µs，一次 428 µs（p99 只看 3 帧，偶发调度就能顶上去）。
    // 上限取最坏值的约 3.5×；以前的 5 ms 是 tooltip 还要整段排版时定的。
    assert!(p99 < Duration::from_micros(1500), "悬停 p99 {p99:?}");
    // 悬停不重新细分图元网格：中位数远低于整帧布局。
    assert!(p50 < Duration::from_micros(500), "悬停 p50 {p50:?}");
}

#[test]
fn hover_scenario_actually_shows_a_tooltip() {
    let _quiet = perf::exclusive();
    let ctx = perf::context();
    assert!(perf::hover_shows_tooltip(&ctx));
}

/// 空间索引（设计文档 §3.7）：20 万点散点图上，指针在绘图区随机移动时的命中查询
/// p99 < 25 µs（线性扫描未命中时要测完 20 万个点，约 16 ms）。安静机器（perf-audit 2026-12-01，4 次）：
/// p50 1.9 µs、p99 6.6～7.3 µs；上限约 3.4×（以前 200 µs）。
#[cfg(not(debug_assertions))]
#[test]
fn hover_pick_on_200k_scatter_stays_under_25us() {
    let _quiet = perf::exclusive();
    let ctx = perf::context();
    let plan = perf::scatter_plan(&ctx, 200_000);
    assert!(plan.index.is_some(), "大图布局时建索引");
    let v = perf::pick(&plan, 2000);
    let (p50, p99) = (perf::p50(v.clone()), perf::p99(v));
    println!("p50 {p50:?} p99 {p99:?}");
    assert!(
        p99 < Duration::from_micros(25),
        "拾取 p99 {p99:?}（p50 {p50:?}）"
    );
    assert_eq!(plan.columns.len(), 1, "20 万点散点走列式快路径");
}

/// 列式快路径（设计文档 §3.2 / §3.10）：100 万点散点的布局不逐行建 `Element`
/// （以前约 2.9 s，现在约 85 ms；上限约 3 倍）。
#[cfg(not(debug_assertions))]
#[test]
fn million_point_scatter_layout_stays_under_300ms() {
    let _quiet = perf::exclusive();
    let ctx = perf::context();
    let (dt, plan) = perf::layout_once(&ctx, perf::scatter(1_000_000));
    println!("layout {dt:?}");
    assert_eq!(plan.columns.len(), 1, "列式快路径");
    assert_eq!(plan.columns[0].cols.len(), 1_000_000);
    assert!(plan.elements.len() < 100, "{}", plan.elements.len());
    assert!(dt < Duration::from_millis(300), "100 万点散点布局 {dt:?}");
}

/// 30 万格热力图（cell）的布局（以前约 1.26 s，现在约 130 ms）。
#[cfg(not(debug_assertions))]
#[test]
fn three_hundred_k_cell_layout_stays_under_400ms() {
    let _quiet = perf::exclusive();
    let ctx = perf::context();
    let (dt, plan) = perf::layout_once(&ctx, perf::cells(300_000));
    println!("layout {dt:?}");
    assert_eq!(plan.columns.len(), 1, "列式快路径");
    assert!(dt < Duration::from_millis(400), "30 万格布局 {dt:?}");
}
