//! 性能关卡（仅 release 检查耗时）：数字来自 `cargo run --release -p eguichart --example bench`
//! 在 960×540 画布上的实测（见 `README.md`），上限约为实测 p99 的 3 倍，防止回退。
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
    let ctx = perf::context();
    let (v, points) = perf::million_point_line(&ctx, 10);
    let p = perf::p99(v);
    assert!(p < Duration::from_millis(75), "100 万点 p99 {p:?}");
    // M4 降采样：点数与像素宽度成正比，与数据量无关。
    assert!(points <= perf::W as usize * 4 + 8, "{points}");
}

#[cfg(not(debug_assertions))]
#[test]
fn hundred_k_point_area_layout_and_tessellate_stays_under_15ms() {
    let ctx = perf::context();
    let (v, points) = perf::area(&ctx, 100_000, 10);
    let p = perf::p99(v);
    // 面积用竖条 O(n) 三角化 + 上下两条边按像素列 M4（以前 earcut 在原始点上是平方级：10 万点约 15 s）。
    assert!(p < Duration::from_millis(15), "10 万点面积 p99 {p:?}");
    assert!(points <= perf::W as usize * 6 + 8, "{points}");
}

#[cfg(not(debug_assertions))]
#[test]
fn top20_replace_and_tessellate_stays_under_12ms() {
    let ctx = perf::context();
    let p = perf::p99(perf::top20_replace(&ctx, 200));
    assert!(p < Duration::from_millis(12), "Top 20 更新 p99 {p:?}");
}

#[cfg(not(debug_assertions))]
#[test]
fn streaming_append_and_tessellate_stays_under_12ms() {
    let ctx = perf::context();
    let p = perf::p99(perf::streaming_append(&ctx));
    assert!(p < Duration::from_millis(12), "流式追加 p99 {p:?}");
}

#[cfg(not(debug_assertions))]
#[test]
fn hover_frame_stays_under_5ms() {
    let ctx = perf::context();
    let v = perf::hover(&ctx, 300);
    let (p50, p99) = (perf::p50(v.clone()), perf::p99(v));
    assert!(p99 < Duration::from_millis(5), "悬停 p99 {p99:?}");
    // 悬停不重新细分图元网格：中位数远低于整帧布局。
    assert!(p50 < Duration::from_micros(500), "悬停 p50 {p50:?}");
}

#[test]
fn hover_scenario_actually_shows_a_tooltip() {
    let ctx = perf::context();
    assert!(perf::hover_shows_tooltip(&ctx));
}
