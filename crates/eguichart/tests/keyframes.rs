//! timingKeyframe 换帧不在 UI 线程 prepare（docs/eguichart-gpu-design.md §2.20 第 11 条）：其余关键帧在
//! termchart 的后台线程 prepare，`scene_job` 换帧时只换缓存；目标帧还没好时停在当前帧。

use egui::{Rect, pos2, vec2};
use eguichart::{Chart, ChartState};
use std::time::{Duration, Instant};

/// 第 0 帧 3 根柱子，第 1 帧 `n` 个点（prepare 慢）。
fn spec(n: usize) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| format!(r#"{{"x":{i},"y":{},"g":"{}"}}"#, (i * 7919) % 1000, i % 5))
        .collect();
    format!(
        r#"{{"type":"timingKeyframe","duration":300,"children":[
          {{"type":"interval","data":[{{"g":"a","v":3}},{{"g":"b","v":5}},{{"g":"c","v":2}}],
            "encode":{{"x":"g","y":"v","color":"g"}}}},
          {{"type":"point","data":[{}],"encode":{{"x":"x","y":"y","color":"g"}}}}]}}"#,
        rows.join(",")
    )
}

#[test]
fn keyframe_switch_does_not_prepare_on_the_ui_thread() {
    let json = spec(150_000);
    // 第 1 帧同步 prepare 的耗时（参照）。
    let reference = termchart::Chart::from_json(&json).expect("spec");
    let t = Instant::now();
    let job = reference.keyframe_job().expect("frame 1");
    assert!(job.run().iter().all(|d| d.is_ok()));
    let prepare_time = t.elapsed();

    let ctx = egui::Context::default();
    ctx.run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();
    let mut chart = Chart::from_json(&json).expect("spec");
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 200.0));
    let state = ChartState::default();
    let t0 = Instant::now();
    let job = chart.scene_job(rect, &state, 1.0, t0).expect("first scene");
    assert!(chart.accept_scene(job.build(&ctx), t0));
    assert_eq!(chart.core().keyframe_step(), Some((0, 2)));

    // 立刻到了换帧时间：每次 `scene_job` 都远快于一次 prepare；后台好之前停在第 0 帧。
    let mut ms = 400;
    let mut slowest = Duration::ZERO;
    let mut waited = false;
    let deadline = Instant::now() + Duration::from_secs(30);
    let job = loop {
        let t = Instant::now();
        let job = chart.scene_job(rect, &state, 1.0, t0 + Duration::from_millis(ms));
        slowest = slowest.max(t.elapsed());
        if let Some(job) = job {
            break job;
        }
        assert!(chart.core().keyframe_waiting(), "没有任务时在等后台");
        assert_eq!(chart.core().keyframe_step(), Some((0, 2)));
        assert!(chart.next_frame(t0 + Duration::from_millis(ms)).is_some());
        waited = true;
        assert!(Instant::now() < deadline, "后台 prepare 超时");
        std::thread::sleep(Duration::from_millis(2));
        ms += 2;
    };
    assert_eq!(chart.core().keyframe_step(), Some((1, 2)));
    println!("prepare {prepare_time:?}, slowest scene_job {slowest:?}, waited {waited}");
    assert!(
        slowest * 4 < prepare_time,
        "scene_job {slowest:?} vs prepare {prepare_time:?}"
    );
    let now = t0 + Duration::from_millis(ms);
    assert!(chart.accept_scene(job.build(&ctx), now));
    assert!(!chart.core().keyframe_waiting());
}
