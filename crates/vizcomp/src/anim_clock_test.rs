use super::*;

#[test]
fn transition_reports_elapsed_and_done() {
    let start = Instant::now();
    let tr = Transition::new(start, 500.0);
    assert_eq!(tr.elapsed_ms(start), 0.0);
    let at = |ms| start + Duration::from_millis(ms);
    assert!((tr.elapsed_ms(at(250)) - 250.0).abs() < 1e-3);
    assert!(!tr.done(at(499)));
    assert!(tr.done(at(500)));
    assert!(tr.done(at(600)));
    // 早于开始时刻（时钟回拨或预先建好的过渡）：按 0 算。
    let later = Transition::new(at(1000), 500.0);
    assert_eq!(later.elapsed_ms(start), 0.0);
}

#[test]
fn next_frame_prefers_the_tween_interval_while_transitioning() {
    let now = Instant::now();
    let running = Transition::new(now, 500.0);
    assert_eq!(
        next_frame(now, Some(&running), false, true),
        Some(now + TWEEN_INTERVAL)
    );
    assert_eq!(
        next_frame(now, Some(&running), true, true),
        Some(now + TWEEN_INTERVAL)
    );
    // 过渡结束：有循环动效按 30 fps，否则不再唤醒。
    let after = now + Duration::from_millis(600);
    assert_eq!(
        next_frame(after, Some(&running), true, true),
        Some(after + LOOP_INTERVAL)
    );
    assert_eq!(next_frame(after, Some(&running), false, true), None);
    assert_eq!(next_frame(now, None, true, true), Some(now + LOOP_INTERVAL));
    assert_eq!(next_frame(now, None, false, true), None);
}

#[test]
fn invisible_views_never_wake() {
    let now = Instant::now();
    let running = Transition::new(now, 500.0);
    assert_eq!(next_frame(now, Some(&running), true, false), None);
    assert_eq!(next_frame(now, None, true, false), None);
}

#[test]
fn loop_time_advances_and_stays_inside_the_wrap() {
    let t0 = Instant::now();
    let a = loop_ms(t0);
    let b = loop_ms(t0 + Duration::from_millis(100));
    assert!((0.0..LOOP_WRAP_MS as f32).contains(&a));
    // 共用原点：相隔 100 ms 的两个时刻差约 100（不回绕时）。
    if b > a {
        assert!((b - a - 100.0).abs() < 0.5, "{a} -> {b}");
    }
    let far = loop_ms(t0 + Duration::from_secs(3 * 3600 + 7));
    assert!((0.0..LOOP_WRAP_MS as f32).contains(&far));
}
