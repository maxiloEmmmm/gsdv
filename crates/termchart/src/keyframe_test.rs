use super::*;
use crate::Chart;
use crate::state::ChartState;

fn timeline(json: &str) -> Timeline {
    let v: serde_json::Value = serde_json::from_str(json).expect("json");
    Timeline::from_spec(&Opt::from_json(&v)).expect("timeline")
}

const THREE: &str = r#"{"type": "timingKeyframe", "children": [{}, {}, {}]}"#;

#[test]
fn sequence_follows_g2_direction_and_iteration_count() {
    assert_eq!(timeline(THREE).sequence, vec![0, 1, 2]);
    let alt = timeline(
        r#"{"type": "timingKeyframe", "direction": "alternate", "iterationCount": 3,
            "children": [{}, {}, {}]}"#,
    );
    // 换向时不重复同一帧（G2 prevIndex）。
    assert_eq!(alt.sequence, vec![0, 1, 2, 1, 0, 1, 2]);
    let rev = timeline(
        r#"{"type": "timingKeyframe", "direction": "reverse", "iterationCount": 2,
            "children": [{}, {}]}"#,
    );
    assert_eq!(rev.sequence, vec![1, 0, 1, 0]);
    let inf = timeline(
        r#"{"type": "timingKeyframe", "iterationCount": "infinite", "children": [{}, {}]}"#,
    );
    assert!(inf.sequence.len() >= 1000);
}

#[test]
fn locate_holds_first_frame_then_transitions_each_step() {
    let t = timeline(r#"{"type": "timingKeyframe", "duration": 500, "children": [{}, {}, {}]}"#);
    assert_eq!(t.total(), Duration::from_millis(1500));
    let p = t.locate(Duration::from_millis(250));
    assert_eq!(
        (p.step, p.frame, p.progress, p.finished),
        (0, 0, 1.0, false)
    );
    let p = t.locate(Duration::from_millis(750));
    assert_eq!((p.step, p.frame), (1, 1));
    assert!((p.progress - 0.5).abs() < 1e-9);
    assert_eq!(p.start, Duration::from_millis(500));
    let p = t.locate(Duration::from_millis(1499));
    assert_eq!(p.frame, 2);
    assert!(p.progress > 0.99 && !p.finished);
    let p = t.locate(Duration::from_secs(9));
    assert_eq!((p.frame, p.progress, p.finished), (2, 1.0, true));
}

const BARS_TO_POINTS: &str = r#"{
  "type": "timingKeyframe",
  "duration": 400,
  "children": [
    {"type": "interval",
     "data": [{"g": "m", "w": 80}, {"g": "f", "w": 60}],
     "encode": {"x": "g", "y": "w", "color": "g", "key": "g"}},
    {"type": "point",
     "data": [{"g": "m", "h": 180, "w": 82}, {"g": "m", "h": 170, "w": 78},
              {"g": "f", "h": 160, "w": 58}, {"g": "f", "h": 165, "w": 62}],
     "encode": {"x": "h", "y": "w", "color": "g", "groupKey": "g", "shape": "point"}}
  ]
}"#;

#[test]
fn single_child_infinite_keyframes_and_huge_durations_do_not_hang_or_overflow() {
    let started = Instant::now();
    for count in [r#""infinite""#, "1e12"] {
        let one = timeline(&format!(
            r#"{{"type": "timingKeyframe", "iterationCount": {count}, "children": [{{}}]}}"#
        ));
        assert_eq!(one.sequence, vec![0]);
    }
    for duration in ["1e20", "1e300", "-5"] {
        let spec = format!(
            r#"{{"type": "timingKeyframe", "duration": {duration}, "iterationCount": "infinite",
                "children": [{{"type": "interval", "data": [{{"a": "x", "b": 1}}],
                               "encode": {{"x": "a", "y": "b"}}}},
                             {{"type": "interval", "data": [{{"a": "x", "b": 2}}],
                               "encode": {{"x": "a", "y": "b"}}}}]}}"#
        );
        let mut chart = Chart::from_json(&spec).expect("spec");
        let now = Instant::now();
        chart.render(20, 6, &ChartState::default(), now);
        let _ = chart.next_frame(now);
        chart.render(20, 6, &ChartState::default(), now + Duration::from_secs(5));
        let _ = chart.next_frame(now + Duration::from_secs(5));
    }
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn chart_plays_keyframes_with_visible_morph_and_requests_frames_until_end() {
    let mut chart = Chart::from_json(BARS_TO_POINTS).expect("spec");
    let state = ChartState::default();
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    // 第 0 帧：柱子，静止到第一次过渡。
    let first = chart.render(40, 12, &state, at(0)).to_plain();
    assert!(first.contains('█'));
    assert_eq!(chart.keyframe_step(), Some((0, 2)));
    assert_eq!(chart.next_frame(at(10)), Some(at(400)));
    // 过渡中：点从柱子中心飞向各自位置，每帧都要重绘。
    let mid = chart.render(40, 12, &state, at(600)).to_plain();
    assert_eq!(chart.keyframe_step(), Some((1, 2)));
    assert_eq!(chart.next_frame(at(600)), Some(at(616)));
    let end = chart.render(40, 12, &state, at(800)).to_plain();
    assert_ne!(mid, end, "过渡中间帧与终点不同");
    assert_ne!(mid, first);
    assert!(end.contains('●'));
    assert_eq!(chart.next_frame(at(800)), None, "序列结束后不再请求帧");
    // 重新播放回到第 0 帧。
    chart.restart_keyframes(at(1000));
    let again = chart.render(40, 12, &state, at(1000)).to_plain();
    assert_eq!(again, first);
}

#[test]
fn bridge_pairs_points_with_bars_by_group_key() {
    let mut chart = Chart::from_json(BARS_TO_POINTS).expect("spec");
    let state = ChartState::default();
    let t0 = Instant::now();
    chart.render(40, 12, &state, t0);
    let bars = chart.plan().expect("plan").clone();
    let bars_prep = chart.prepare().expect("prep").clone();
    chart.render(40, 12, &state, t0 + Duration::from_millis(450));
    let points = chart.plan().expect("plan").clone();
    let points_prep = chart.prepare().expect("prep").clone();
    let bridged = bridge(&bars, &points, &bars_prep, &points_prep);
    assert_eq!(bridged.elements.len(), 4, "每个点都找到对应的柱子");
    for (b, p) in bridged.elements.iter().zip(&points.elements) {
        assert_eq!(b.key, p.key);
        assert_eq!(b.norm.len(), 1, "柱子收成中心点");
    }
    // 同组的点起点相同（同一根柱子的中心）。
    assert_eq!(bridged.elements[0].norm, bridged.elements[1].norm);
    assert_ne!(bridged.elements[0].norm, bridged.elements[2].norm);
}

#[test]
fn static_prepare_of_keyframe_spec_uses_first_frame() {
    let v: serde_json::Value = serde_json::from_str(BARS_TO_POINTS).expect("json");
    let prepared = crate::prepare::prepare(&Opt::from_json(&v), &crate::mark::Registry::default())
        .expect("prepare");
    assert_eq!(&*prepared.views[0].marks[0].kind, "interval");
}

fn sync_prepares() -> usize {
    crate::chart::SYNC_PREPARES.with(|c| c.get())
}

#[test]
fn keyframe_job_prepares_on_another_thread_and_switch_reads_the_cache() {
    let state = ChartState::default();
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let mut reference = Chart::from_json(BARS_TO_POINTS).expect("spec");
    reference.render(40, 12, &state, at(0));
    let mid_ref = reference.render(40, 12, &state, at(600)).to_plain();

    let mut chart = Chart::from_json(BARS_TO_POINTS).expect("spec");
    chart.render(40, 12, &state, at(0));
    let job = chart.keyframe_job().expect("第 1 帧还没 prepare");
    assert_eq!(job.frames(), &[1]);
    let done = std::thread::spawn(move || job.run())
        .join()
        .expect("thread");
    assert!(done.iter().all(|d| d.is_ok()));
    let before = sync_prepares();
    for d in done {
        assert!(chart.adopt_keyframe(d));
    }
    assert!(chart.keyframe_job().is_none());
    let mid = chart.render(40, 12, &state, at(600)).to_plain();
    assert_eq!(sync_prepares(), before, "换帧只取缓存，不在本线程 prepare");
    assert_eq!(mid, mid_ref, "与同步 prepare 的画面相同");

    // 输入变了：旧任务的结果作废。
    let stale = chart_job_results(&state, at(0));
    let mut c = Chart::from_json(BARS_TO_POINTS).expect("spec");
    c.render(40, 12, &state, at(0));
    c.set_spec(c.spec().clone());
    assert!(!c.adopt_keyframe(stale[0].clone()), "代数不同的结果丢弃");
}

fn chart_job_results(state: &ChartState, now: Instant) -> Vec<KeyframeDone> {
    let mut c = Chart::from_json(BARS_TO_POINTS).expect("spec");
    c.render(40, 12, state, now);
    c.keyframe_job().expect("job").run()
}

#[test]
fn keyframe_prefetch_switches_frames_without_preparing_on_the_host_thread() {
    let state = ChartState::default();
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let mut reference = Chart::from_json(BARS_TO_POINTS).expect("spec");
    reference.render(40, 12, &state, at(0));
    let mid_ref = reference.render(40, 12, &state, at(600)).to_plain();

    let mut chart = Chart::from_json(BARS_TO_POINTS).expect("spec");
    chart.set_keyframe_prefetch(true);
    chart.render(40, 12, &state, at(0));
    let before = sync_prepares();
    // 等后台把第 1 帧 prepare 好（静止的第 0 帧期间）。
    let deadline = Instant::now() + Duration::from_secs(10);
    while chart.keyframe_job().is_some() {
        assert!(Instant::now() < deadline, "后台 prepare 超时");
        chart.advance_keyframes(at(10));
        std::thread::sleep(Duration::from_millis(1));
    }
    let mid = chart.render(40, 12, &state, at(600)).to_plain();
    assert_eq!(chart.keyframe_step(), Some((1, 2)));
    assert_eq!(sync_prepares(), before, "换帧不在宿主线程 prepare");
    assert_eq!(mid, mid_ref);
}

#[test]
fn keyframe_prefetch_holds_the_current_frame_until_the_target_is_ready() {
    let state = ChartState::default();
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let mut chart = Chart::from_json(BARS_TO_POINTS).expect("spec");
    chart.set_keyframe_prefetch(true);
    let first = chart.render(40, 12, &state, at(0)).to_plain();
    let before = sync_prepares();
    // 到了换帧时间：后台还没好时停在第 0 帧、每 16 ms 再看；好了就换，过渡从那时开始。
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut ms = 600;
    loop {
        let out = chart.render(40, 12, &state, at(ms)).to_plain();
        if chart.keyframe_step() == Some((1, 2)) {
            assert_ne!(out, first);
            break;
        }
        assert!(chart.keyframe_waiting());
        assert_eq!(out, first, "等待时显示当前帧");
        assert_eq!(chart.next_frame(at(ms)), Some(at(ms + 16)));
        assert!(Instant::now() < deadline, "后台 prepare 超时");
        std::thread::sleep(Duration::from_millis(1));
        ms += 1;
    }
    assert_eq!(sync_prepares(), before);
    assert!(!chart.keyframe_waiting());
}

#[test]
fn keyframe_prepare_errors_are_cached_per_frame() {
    let spec = r#"{"type": "timingKeyframe", "duration": 100, "children": [
        {"type": "interval", "data": [{"a": "x", "b": 1}], "encode": {"x": "a", "y": "b"}},
        {"type": "interval", "data": [{"a": "x", "b": 1}], "encode": {"x": "a", "y": "b"}, "scale": {"x": {"type": "nope"}}}
    ]}"#;
    let state = ChartState::default();
    let t0 = Instant::now();
    let mut chart = Chart::from_json(spec).expect("spec");
    chart.render(40, 12, &state, t0);
    let job = chart.keyframe_job().expect("job");
    for d in job.run() {
        assert!(!d.is_ok(), "第 1 帧的 spec 有错");
        chart.adopt_keyframe(d);
    }
    let before = sync_prepares();
    for ms in [150, 160, 170] {
        chart.render(40, 12, &state, t0 + Duration::from_millis(ms));
    }
    assert!(chart.error().is_some());
    assert_eq!(sync_prepares(), before, "失败的关键帧不重跑");
}

#[test]
fn frames_inherit_g2_default_easing() {
    // G2 `timingKeyframe` 的默认缓动是 `ease-in-out-sine`，原样下发给每一帧的 update 动画。
    let spec = |json: &str| Opt::from_json(&serde_json::from_str(json).expect("json"));
    let child = Timeline::frame_spec(&spec(THREE), 1).expect("frame");
    assert_eq!(
        child.at("animate.update.easing").str(),
        Some("ease-in-out-sine")
    );
    let custom = spec(r#"{"type": "timingKeyframe", "easing": "linear", "children": [{}, {}]}"#);
    let child = Timeline::frame_spec(&custom, 0).expect("frame");
    assert_eq!(child.at("animate.update.easing").str(), Some("linear"));
}
