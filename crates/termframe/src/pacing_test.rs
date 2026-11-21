use super::*;

/// 验证主循环轮询：未到帧时准时醒来拉取 PTY，帧已到期且无待绘制内容时不忙等。
#[test]
fn poll_timeout_wakes_for_next_frame_without_busy_loop() {
    let ms = Duration::from_millis;
    assert_eq!(poll_timeout(false, ms(5)), ms(5));
    assert_eq!(poll_timeout(false, Duration::ZERO), IDLE_POLL_INTERVAL);
    assert_eq!(poll_timeout(false, ms(200)), IDLE_POLL_INTERVAL);
    assert_eq!(poll_timeout(true, Duration::ZERO), Duration::ZERO);
    assert_eq!(poll_timeout(true, ms(7)), ms(7));
}

/// 验证首帧立即可画，画完后需等待一个间隔。
#[test]
fn pacer_gates_frames_by_interval() {
    let mut pacer = FramePacer::new(10);
    assert!(pacer.frame_due());
    pacer.mark_presented();
    assert!(!pacer.frame_due());
    assert!(pacer.until_next_frame() > Duration::ZERO);
}
