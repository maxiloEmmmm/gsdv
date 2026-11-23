//! 后台构建失败（崩溃）的处理（docs/eguichart-gpu-design.md §2.20）：panic 被捕获、原因回到图表，同一输入
//! 退避重试，失败几次后不再重试并画错误（GPU 后端的图先退回 CPU 路径，见 tests/gpu_robust.rs）。

use egui::{Color32, Galley, Rect, pos2, vec2};
use eguichart::text::Fonts;
use eguichart::{Chart, ChartState};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 排版时 panic 的字体（模拟构建里的崩溃）。
struct PanickingFonts;

impl Fonts for PanickingFonts {
    fn galley(&self, _: &str, _: f32, _: bool, _: Color32) -> Arc<Galley> {
        panic!("fonts exploded");
    }
    fn has_bold(&self) -> bool {
        false
    }
}

fn bars() -> String {
    r#"{"type":"interval","data":[{"g":"a","v":3},{"g":"b","v":5}],"encode":{"x":"g","y":"v"}}"#
        .to_owned()
}

#[test]
fn panicking_build_backs_off_and_stops_after_repeated_failures() {
    let mut chart = Chart::from_json(&bars()).expect("spec");
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 200.0));
    let state = ChartState::default();
    let mut now = Instant::now();
    for attempt in 1..=eguichart::chart::MAX_BUILD_FAILURES {
        let job = chart
            .scene_job(rect, &state, 1.0, now)
            .unwrap_or_else(|| panic!("attempt {attempt}: job"));
        let generation = job.generation();
        assert!(chart.begin_build(&job));
        let err = job.try_build(&PanickingFonts).expect_err("build panics");
        assert!(err.contains("fonts exploded"), "{err}");
        chart.abandon_build(generation);
        if attempt == 1 {
            // 第一次失败（常见是任务被取消）立即重试。
            assert!(chart.scene_job(rect, &state, 1.0, Instant::now()).is_some());
            assert!(chart.last_build_failure().is_some());
        } else if attempt < eguichart::chart::MAX_BUILD_FAILURES {
            // 退避期间不再给同一个任务（之前下一帧立即重发，崩溃的构建无限循环）。
            assert!(chart.scene_job(rect, &state, 1.0, Instant::now()).is_none());
            assert!(
                chart
                    .last_build_failure()
                    .is_some_and(|e| e.contains("fonts exploded"))
            );
            assert!(
                chart.next_frame(Instant::now()).is_some(),
                "host repaints to retry"
            );
        }
        now = Instant::now() + Duration::from_secs(10);
    }
    // 失败够次数：不再重试，画错误。
    assert!(chart.scene_job(rect, &state, 1.0, now).is_none());
    assert!(
        chart
            .build_error()
            .is_some_and(|e| e.contains("fonts exploded")),
        "{:?}",
        chart.build_error()
    );
    // 换数据后重新构建。
    chart.set_spec(
        Chart::from_json(
            r#"{"type":"interval","data":[{"g":"a","v":4}],"encode":{"x":"g","y":"v"}}"#,
        )
        .unwrap()
        .core()
        .spec()
        .clone(),
    );
    assert!(chart.scene_job(rect, &state, 1.0, now).is_some());
}

/// termchart 的 prepare 失败不缓存错误：图表这边按关键帧缓存失败，不每帧重跑（坏 spec 的图之前每帧都 prepare 一遍）。
#[test]
fn failed_prepare_is_not_rerun_every_frame() {
    // `Chart::from_json` 会先 prepare 一次：直接由 spec 创建。
    let json: serde_json::Value = serde_json::from_str(
        r#"{"type":"view","children":[{"data":[{"g":"a"}],"encode":{"x":"g"}}]}"#,
    )
    .expect("json");
    let mut chart = Chart::new(termchart::opts::Opt::from_json(&json));
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 200.0));
    let state = ChartState::default();
    let now = Instant::now();
    if chart.scene_job(rect, &state, 1.0, now).is_some() {
        // 这个 spec 在当前 termchart 下能 prepare：换一种失败方式没有意义，跳过。
        return;
    }
    assert!(chart.error().is_some());
    let t = Instant::now();
    for _ in 0..1000 {
        assert!(chart.scene_job(rect, &state, 1.0, now).is_none());
    }
    assert!(chart.error().is_some(), "error kept");
    println!("1000 frames of a failed chart: {:?}", t.elapsed());
}

/// 后台释放队列有界：释放线程卡住时多出来的就地释放（之前无界队列可以无限堆积几十 MB 的旧场景）；
/// `flush_background_drops` 等队列里的东西都释放完。
#[test]
fn background_drop_queue_is_bounded_and_flushable() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static DROPPED: AtomicUsize = AtomicUsize::new(0);
    struct Slow;
    impl Drop for Slow {
        fn drop(&mut self) {
            std::thread::sleep(Duration::from_millis(2));
            DROPPED.fetch_add(1, Ordering::SeqCst);
        }
    }
    let n = eguichart::build::DROP_QUEUE_CAPACITY * 3;
    let t = Instant::now();
    for _ in 0..n {
        eguichart::build::drop_in_background(Slow);
    }
    // 不阻塞在满的队列上（超出容量的就地释放）。
    assert!(t.elapsed() < Duration::from_secs(5));
    eguichart::build::flush_background_drops();
    assert_eq!(DROPPED.load(Ordering::SeqCst), n);
}

/// `scene_job` 在 egui 一帧多次调用时安全：丢弃的 pass 里给出（宿主没有构建）的任务不会吃掉 `play_enter` 的请求。
#[test]
fn discarded_scene_job_keeps_the_enter_replay_request() {
    let ctx = egui::Context::default();
    ctx.run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();
    let mut chart = Chart::from_json(&bars()).expect("spec");
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 200.0));
    let state = ChartState::default();
    let now = Instant::now();
    let job = chart.scene_job(rect, &state, 1.0, now).expect("job");
    assert!(chart.accept_scene(job.build(&ctx), now));
    chart.play_enter(now);
    // 第一个 pass 被丢弃：任务没有构建。
    let discarded = chart.scene_job(rect, &state, 1.0, now);
    assert!(discarded.is_some());
    drop(discarded);
    let job = chart
        .scene_job(rect, &state, 1.0, now)
        .expect("enter job again");
    let scene = job.build(&ctx);
    assert!(
        scene.replays_enter && scene.anim.is_some(),
        "enter animation"
    );
    assert!(chart.accept_scene(scene, now));
    assert!(
        chart.scene_job(rect, &state, 1.0, now).is_none(),
        "request cleared"
    );
}
