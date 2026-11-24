use super::*;

/// 无头 Context 上的 repaint 请求不能无限累积：回收两次后 egui 只留下最近一轮的记账。
#[test]
fn recycling_bounds_repaint_causes_of_headless_context() {
    let ctx = egui::Context::default();
    let mut recycler = HeadlessEguiRecycler::new();
    let start = Instant::now();
    assert!(recycler.maybe_recycle(&ctx, start));
    for _ in 0..10_000 {
        ctx.request_repaint();
    }
    let later = start + HEADLESS_EGUI_RECYCLE_INTERVAL;
    assert!(recycler.maybe_recycle(&ctx, later));
    // 上一轮的 10_000 个请求现在是 prev_causes；再轮转一次就只剩空 pass 自己的少量请求。
    assert!(recycler.maybe_recycle(&ctx, later + HEADLESS_EGUI_RECYCLE_INTERVAL));
    assert!(
        ctx.repaint_causes().len() < 10,
        "{}",
        ctx.repaint_causes().len()
    );
}

#[test]
fn recycling_is_throttled_to_the_interval() {
    let ctx = egui::Context::default();
    let mut recycler = HeadlessEguiRecycler::new();
    let start = Instant::now();
    assert!(recycler.maybe_recycle(&ctx, start));
    assert!(!recycler.maybe_recycle(&ctx, start + Duration::from_millis(500)));
    assert!(recycler.maybe_recycle(&ctx, start + HEADLESS_EGUI_RECYCLE_INTERVAL));
}

/// 空 pass 便宜：首帧之后每次远低于一个 30 fps 帧预算。
#[test]
fn empty_pass_is_cheap_after_the_first() {
    let ctx = egui::Context::default();
    let mut recycler = HeadlessEguiRecycler::new();
    let start = Instant::now();
    recycler.maybe_recycle(&ctx, start);
    let timer = Instant::now();
    for round in 1..=50u32 {
        recycler.maybe_recycle(&ctx, start + HEADLESS_EGUI_RECYCLE_INTERVAL * round);
    }
    assert!(
        timer.elapsed() < Duration::from_millis(250),
        "{:?}",
        timer.elapsed()
    );
}
