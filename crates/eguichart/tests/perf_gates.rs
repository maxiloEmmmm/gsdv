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
    println!("area p50 {:?} p99 {:?}", perf::p50(v.clone()), perf::p99(v.clone()));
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
    println!("hover p50 {p50:?} p99 {p99:?}");
    assert!(p99 < Duration::from_millis(5), "悬停 p99 {p99:?}");
    // 悬停不重新细分图元网格：中位数远低于整帧布局。
    assert!(p50 < Duration::from_micros(500), "悬停 p50 {p50:?}");
}

/// P1 UI 线程关卡：场景在后台构建时，重新布局那一帧（只产生任务）与场景到达后的第一帧
/// （`accept_scene` + `show_scene`）p99 < 200 µs，与数据量无关。
#[cfg(not(debug_assertions))]
#[test]
fn background_scene_ui_thread_first_frame_and_relayout_stay_under_200us() {
    let ctx = perf::context();
    for name in [
        "bars_300",
        "stream_300",
        "area_10k",
        "scatter_10k",
        "line_1m",
    ] {
        let iters = if name == "line_1m" { 8 } else { 30 };
        let (relayout, first, still) = perf::ui_thread(&ctx, name, iters);
        let (r, f, s) = (perf::p99(relayout), perf::p99(first), perf::p99(still));
        assert!(
            r < Duration::from_micros(200),
            "{name} 重新布局帧 p99 {r:?}"
        );
        assert!(
            f < Duration::from_micros(200),
            "{name} 场景到达后第一帧 p99 {f:?}"
        );
        assert!(s < Duration::from_micros(200), "{name} 静止帧 p99 {s:?}");
    }
}

/// 混合重新布局：小图（几行数据）估计耗时在同步预算内（同帧 resize），大图超出（交给后台）。
#[cfg(not(debug_assertions))]
#[test]
fn hybrid_relayout_keeps_small_charts_synchronous() {
    use egui::{Rect, pos2, vec2};
    let ctx = perf::context();
    let r = |w: f32| Rect::from_min_size(pos2(0.0, 0.0), vec2(w, 300.0));
    let state = eguichart::ChartState::default();
    let now = std::time::Instant::now();
    let mut small = eguichart::Chart::from_json(
        r#"{"type":"interval","data":[{"g":"a","v":3},{"g":"b","v":5},{"g":"c","v":2}],
        "encode":{"x":"g","y":"v","color":"g"},"animate":false}"#,
    )
    .unwrap();
    // 第一次（没有历史，按行数估计）同步；之后按实测估计，仍在预算内。
    for w in [400.0, 401.0, 402.0, 403.0] {
        let job = small.scene_job(r(w), &state, 2.0, now).unwrap();
        assert!(
            job.estimate() <= eguichart::DEFAULT_SYNC_BUDGET,
            "小图估计 {:?}",
            job.estimate()
        );
        small.accept_scene(job.build(&ctx), now);
    }
    let (mut big, table) = perf::scenario("area_100k");
    big.set_data(table);
    let job = big.scene_job(r(400.0), &state, 2.0, now).unwrap();
    assert!(job.estimate() > eguichart::DEFAULT_SYNC_BUDGET);
    big.accept_scene(job.build(&ctx), now);
    let job = big.scene_job(r(401.0), &state, 2.0, now).unwrap();
    assert!(job.estimate() > eguichart::DEFAULT_SYNC_BUDGET);
}

#[test]
fn hover_scenario_actually_shows_a_tooltip() {
    let ctx = perf::context();
    assert!(perf::hover_shows_tooltip(&ctx));
}

/// 空间索引（设计文档 §3.7）：20 万点散点图上，指针在绘图区随机移动时的命中查询
/// p99 < 200 µs（线性扫描未命中时要测完 20 万个点，约 16 ms）。
#[cfg(not(debug_assertions))]
#[test]
fn hover_pick_on_200k_scatter_stays_under_200us() {
    let ctx = perf::context();
    let plan = perf::scatter_plan(&ctx, 200_000);
    assert!(plan.index.is_some(), "大图布局时建索引");
    let v = perf::pick(&plan, 2000);
    let (p50, p99) = (perf::p50(v.clone()), perf::p99(v));
    assert!(
        p99 < Duration::from_micros(200),
        "拾取 p99 {p99:?}（p50 {p50:?}）"
    );
    assert_eq!(plan.columns.len(), 1, "20 万点散点走列式快路径");
}

/// 列式快路径（设计文档 §3.2 / §3.10）：100 万点散点的布局不逐行建 `Element`
/// （以前约 2.9 s，现在约 85 ms；上限约 3 倍）。
#[cfg(not(debug_assertions))]
#[test]
fn million_point_scatter_layout_stays_under_300ms() {
    let ctx = perf::context();
    let (dt, plan) = perf::layout_once(&ctx, perf::scatter(1_000_000));
    assert_eq!(plan.columns.len(), 1, "列式快路径");
    assert_eq!(plan.columns[0].cols.len(), 1_000_000);
    assert!(plan.elements.len() < 100, "{}", plan.elements.len());
    assert!(dt < Duration::from_millis(300), "100 万点散点布局 {dt:?}");
}

/// 30 万格热力图（cell）的布局（以前约 1.26 s，现在约 130 ms）。
#[cfg(not(debug_assertions))]
#[test]
fn three_hundred_k_cell_layout_stays_under_400ms() {
    let ctx = perf::context();
    let (dt, plan) = perf::layout_once(&ctx, perf::cells(300_000));
    assert_eq!(plan.columns.len(), 1, "列式快路径");
    assert!(dt < Duration::from_millis(400), "30 万格布局 {dt:?}");
}
