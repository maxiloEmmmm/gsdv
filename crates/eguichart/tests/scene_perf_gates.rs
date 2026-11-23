//! 场景接口的性能关卡（仅 release 检查耗时；从 `perf_gates.rs` 分出来，docs/eguichart-gpu-design.md §2.20）：
//! 这些关卡经 `accept_scene` 把旧场景交给后台释放线程，几十 MB 的跨线程释放会让同一进程里之后的计时关卡变慢
//! （实测 10 万点面积 p50 6 → 15 ms、悬停 p99 0.2 → 5 ms，`settle` 等释放完也一样），所以放在自己的进程里。
//!
//! 运行：`cargo test -p eguichart --release --test scene_perf_gates`

#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

#[path = "../examples/support/perf.rs"]
mod perf;

use std::time::Duration;

/// P1 UI 线程关卡：场景在后台构建时，重新布局那一帧（只产生任务）与场景到达后的第一帧
/// （`accept_scene` + `show_scene`）p99 < 200 µs，与数据量无关。
#[cfg(not(debug_assertions))]
#[test]
fn background_scene_ui_thread_first_frame_and_relayout_stay_under_200us() {
    let _quiet = perf::exclusive();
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
        println!("{name}: relayout {r:?} first {f:?} still {s:?}");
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
    let _quiet = perf::exclusive();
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
