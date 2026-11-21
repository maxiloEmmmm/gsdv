use super::*;
use std::sync::atomic::AtomicUsize;
use std::thread;

#[derive(Debug, Clone, PartialEq)]
enum Ev {
    Add(u64),
    Slow(Duration),
    Dirty,
    Quit,
    Tick(u32),
}

#[derive(Default)]
struct TestApp {
    seen: Vec<u64>,
    ticks: Vec<u32>,
    renders: Vec<Instant>,
    total_at_render: Vec<u64>,
}

impl Handler<Ev> for TestApp {
    fn handle(&mut self, event: Ev, ctx: &mut Ctx<'_, Ev>) {
        match event {
            Ev::Add(value) => {
                self.seen.push(value);
                ctx.mark_render_dirty();
            }
            Ev::Slow(duration) => thread::sleep(duration),
            Ev::Dirty => ctx.mark_render_dirty(),
            Ev::Quit => ctx.quit(),
            Ev::Tick(value) => self.ticks.push(value),
        }
    }
}

impl App<Ev> for TestApp {
    fn render(&mut self, _ctx: &mut Ctx<'_, Ev>) {
        self.renders.push(Instant::now());
        self.total_at_render.push(self.seen.len() as u64);
    }
}

fn config(event_budget_ms: u64, max_frame_rate: u32) -> Config {
    Config {
        event_budget: Duration::from_millis(event_budget_ms),
        max_frame_rate,
    }
}

/// 一批里多次请求渲染只渲染一次，渲染看到的是整批处理后的状态。
#[test]
fn many_render_requests_in_one_batch_render_once() {
    let mut runtime = Runtime::new(config(200, 0));
    let sender = runtime.sender();
    for value in 0..100 {
        sender.send(Ev::Add(value)).unwrap();
    }
    let mut app = TestApp::default();
    let step = runtime.step(&mut app);
    assert_eq!(step.handled, 100);
    assert!(step.rendered && !step.more_pending);
    assert_eq!(app.renders.len(), 1);
    assert_eq!(app.total_at_render, vec![100]);
    // 没有新事件、也没有渲染请求：不渲染。
    let step = runtime.step(&mut app);
    assert!(!step.rendered && step.handled == 0);
}

/// 预算用完后剩余事件留到下一轮，顺序不变。
#[test]
fn budget_break_keeps_remaining_events_in_order() {
    let mut runtime = Runtime::new(config(20, 0));
    let sender = runtime.sender();
    sender.send(Ev::Add(1)).unwrap();
    sender.send(Ev::Slow(Duration::from_millis(30))).unwrap();
    for value in 2..6 {
        sender.send(Ev::Add(value)).unwrap();
    }
    let mut app = TestApp::default();
    let first = runtime.step(&mut app);
    assert!(first.more_pending && first.rendered);
    assert_eq!(first.next_wakeup, Some(Duration::ZERO));
    assert_eq!(app.seen, vec![1]);
    let second = runtime.step(&mut app);
    assert!(!second.more_pending);
    assert_eq!(app.seen, vec![1, 2, 3, 4, 5]);
    assert_eq!(runtime.stats().budget_breaks, 1);
}

/// 疯狂"事件 + 渲染请求"：渲染次数被内部帧率上限住，事件一个不丢。
#[test]
fn flooding_events_with_render_requests_is_capped_by_max_frame_rate() {
    let mut runtime = Runtime::new(config(200, 20));
    let sender = runtime.sender();
    let producer = thread::spawn(move || {
        let started = Instant::now();
        let mut value = 0;
        while started.elapsed() < Duration::from_millis(500) {
            sender.send(Ev::Add(value)).unwrap();
            value += 1;
        }
        sender.send(Ev::Quit).unwrap();
        value
    });
    let mut app = TestApp::default();
    let started = Instant::now();
    runtime.run(&mut app);
    let sent = producer.join().unwrap();
    let elapsed = started.elapsed();
    assert_eq!(app.seen.len() as u64, sent, "no event lost");
    // 20 fps × ~0.5s ≈ 10 帧（首帧立即），留一帧余量。
    let max_frames = (elapsed.as_secs_f64() * 20.0).ceil() as usize + 1;
    assert!(
        app.renders.len() <= max_frames,
        "{} renders > {max_frames}",
        app.renders.len()
    );
    assert!(app.renders.len() >= 5, "{} renders", app.renders.len());
    for pair in app.renders.windows(2) {
        assert!(
            pair[1] - pair[0] >= Duration::from_millis(49),
            "frames too close: {:?}",
            pair[1] - pair[0]
        );
    }
}

/// 被推迟的渲染在帧到点时执行，不需要新事件来唤醒。
#[test]
fn deferred_render_fires_at_frame_time_without_new_events() {
    let mut runtime = Runtime::new(config(200, 10));
    let sender = runtime.sender();
    sender.send(Ev::Dirty).unwrap();
    let mut app = TestApp::default();
    assert!(
        runtime.step(&mut app).rendered,
        "first frame renders immediately"
    );
    sender.send(Ev::Dirty).unwrap();
    let step = runtime.step(&mut app);
    assert!(!step.rendered);
    let wait = step.next_wakeup.expect("must wake for the deferred frame");
    assert!(
        wait > Duration::from_millis(50) && wait <= Duration::from_millis(100),
        "{wait:?}"
    );
    // 阻塞运行：没有新事件，循环应在帧到点时自己醒来渲染。
    let quitter = runtime.sender();
    let handle = thread::spawn(move || {
        thread::sleep(Duration::from_millis(250));
        quitter.send(Ev::Quit).unwrap();
    });
    runtime.run(&mut app);
    handle.join().unwrap();
    assert_eq!(app.renders.len(), 2);
    let gap = app.renders[1] - app.renders[0];
    assert!(
        gap >= Duration::from_millis(99) && gap < Duration::from_millis(200),
        "{gap:?}"
    );
}

/// 定时器按时间顺序投递事件，同一时刻按安排顺序。
#[test]
fn timers_fire_in_order_and_wake_the_loop() {
    struct TimerApp {
        ticks: Vec<u32>,
        started: bool,
    }
    impl Handler<Ev> for TimerApp {
        fn handle(&mut self, event: Ev, ctx: &mut Ctx<'_, Ev>) {
            match event {
                Ev::Dirty if !self.started => {
                    self.started = true;
                    ctx.schedule_after(Duration::from_millis(40), Ev::Tick(3));
                    ctx.schedule_after(Duration::from_millis(10), Ev::Tick(1));
                    ctx.schedule_after(Duration::from_millis(10), Ev::Tick(2));
                    ctx.schedule_after(Duration::from_millis(60), Ev::Quit);
                }
                Ev::Tick(value) => self.ticks.push(value),
                Ev::Quit => ctx.quit(),
                _ => {}
            }
        }
    }

    impl App<Ev> for TimerApp {
        fn render(&mut self, _ctx: &mut Ctx<'_, Ev>) {}
    }
    let mut runtime = Runtime::new(Config::default());
    runtime.sender().send(Ev::Dirty).unwrap();
    let mut app = TimerApp {
        ticks: Vec::new(),
        started: false,
    };
    let started = Instant::now();
    runtime.run(&mut app);
    assert_eq!(app.ticks, vec![1, 2, 3]);
    assert!(started.elapsed() >= Duration::from_millis(60));
}

/// 合并器：未处理前重复触发只投递一次，reset 后才会再次投递。
#[test]
fn coalescer_sends_once_until_reset() {
    let mut runtime: Runtime<Ev> = Runtime::new(config(200, 0));
    let coalescer = runtime.sender().coalescer(|| Ev::Dirty);
    assert!(coalescer.trigger());
    assert!(!coalescer.trigger());
    assert!(!coalescer.trigger());
    let mut app = TestApp::default();
    assert_eq!(runtime.step(&mut app).handled, 1);
    coalescer.reset();
    assert!(coalescer.trigger());
    assert_eq!(runtime.step(&mut app).handled, 1);
}

/// 唤醒钩子在每次投递后调用（外部框架驱动时用来请求重绘）。
#[test]
fn waker_is_called_on_send() {
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    let runtime: Runtime<Ev> = Runtime::with_waker(Config::default(), move || {
        counter.fetch_add(1, AtomicOrdering::SeqCst);
    });
    let sender = runtime.sender();
    sender.send(Ev::Dirty).unwrap();
    sender.clone().send(Ev::Dirty).unwrap();
    assert_eq!(wakes.load(AtomicOrdering::SeqCst), 2);
}

/// 渲染中再次请求渲染（动画）：下一帧继续渲染。
#[test]
fn render_can_request_next_frame() {
    struct Animated(u32);
    impl Handler<Ev> for Animated {
        fn handle(&mut self, event: Ev, ctx: &mut Ctx<'_, Ev>) {
            if event == Ev::Quit {
                ctx.quit();
            } else {
                ctx.mark_render_dirty();
            }
        }
    }

    impl App<Ev> for Animated {
        fn render(&mut self, ctx: &mut Ctx<'_, Ev>) {
            self.0 += 1;
            if self.0 < 5 {
                ctx.mark_render_dirty();
            } else {
                ctx.quit();
            }
        }
    }
    let mut runtime = Runtime::new(config(200, 100));
    runtime.sender().send(Ev::Dirty).unwrap();
    let mut app = Animated(0);
    runtime.run(&mut app);
    assert_eq!(app.0, 5);
}

/// batch_start 投递的事件在同一批里被消费；batch_end 在事件之后、渲染之前。
#[test]
fn batch_hooks_wrap_each_batch_and_events_posted_in_start_are_handled_same_batch() {
    #[derive(Default)]
    struct Hooks {
        log: Vec<String>,
        post_in_start: bool,
    }
    impl Handler<Ev> for Hooks {
        fn handle(&mut self, event: Ev, _ctx: &mut Ctx<'_, Ev>) {
            self.log.push(format!("handle {event:?}"));
        }
        fn batch_start(&mut self, ctx: &mut Ctx<'_, Ev>) {
            self.log.push("start".into());
            if std::mem::take(&mut self.post_in_start) {
                ctx.sender().send(Ev::Tick(7)).unwrap();
            }
        }
        fn batch_end(&mut self, ctx: &mut Ctx<'_, Ev>) {
            self.log.push("end".into());
            ctx.mark_render_dirty();
        }
    }
    impl App<Ev> for Hooks {
        fn render(&mut self, _ctx: &mut Ctx<'_, Ev>) {
            self.log.push("render".into());
        }
    }
    let mut runtime = Runtime::new(config(200, 0));
    runtime.sender().send(Ev::Add(1)).unwrap();
    let mut app = Hooks {
        post_in_start: true,
        ..Hooks::default()
    };
    let step = runtime.step(&mut app);
    assert_eq!(step.handled, 2);
    assert!(step.rendered, "batch_end 的渲染请求本批生效");
    assert_eq!(
        app.log,
        ["start", "handle Add(1)", "handle Tick(7)", "end", "render"]
    );
}

/// wake_at 多次调用只保留最早时刻；到点唤醒一批（不带事件），之后不再空转。
#[test]
fn wake_at_keeps_earliest_and_wakes_once_without_event() {
    struct Waker {
        batches: Vec<Instant>,
    }
    impl Handler<Ev> for Waker {
        fn handle(&mut self, event: Ev, ctx: &mut Ctx<'_, Ev>) {
            if event == Ev::Quit {
                ctx.quit();
            }
        }
        fn batch_start(&mut self, ctx: &mut Ctx<'_, Ev>) {
            self.batches.push(ctx.now());
        }
        fn batch_end(&mut self, ctx: &mut Ctx<'_, Ev>) {
            // 只在第一批安排：晚的、早的、更晚的；只能保留 30ms 那个。
            if self.batches.len() == 1 {
                ctx.wake_after(Duration::from_millis(80));
                ctx.wake_after(Duration::from_millis(30));
                ctx.wake_after(Duration::from_millis(120));
            }
        }
    }
    impl App<Ev> for Waker {
        fn render(&mut self, _ctx: &mut Ctx<'_, Ev>) {}
    }
    let mut runtime = Runtime::new(config(200, 60));
    let sender = runtime.sender();
    let started = Instant::now();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(250));
        let _ = sender.send(Ev::Quit);
    });
    let mut app = Waker {
        batches: Vec::new(),
    };
    runtime.wake_at(started); // 首批立即开始
    runtime.run(&mut app);
    // 首批 + 30ms 唤醒 + Quit 事件；80ms/120ms 被合并掉，不会额外醒来。
    assert_eq!(app.batches.len(), 3, "{:?}", app.batches);
    let woke = app.batches[1].duration_since(started);
    assert!(
        woke >= Duration::from_millis(30) && woke < Duration::from_millis(70),
        "{woke:?}"
    );
}

/// 外部帧模式：帧已到点时只消费已排队事件，不等待。
#[test]
fn begin_frame_when_due_drains_queue_without_waiting() {
    let mut runtime = Runtime::new(config(200, 20));
    let sender = runtime.sender();
    for value in 0..10 {
        sender.send(Ev::Add(value)).unwrap();
    }
    let mut app = TestApp::default();
    let started = Instant::now();
    let frame = runtime.begin_frame(&mut app);
    assert_eq!(frame.handled, 10);
    assert!(!frame.more_pending);
    assert!(started.elapsed() < Duration::from_millis(10));
    assert_eq!(
        runtime.end_frame(false),
        None,
        "没有积压、定时器和渲染请求时只等事件"
    );
}

/// 外部帧模式：被提前唤醒（帧没到点）时一边等帧时间一边消费事件，等待中到达的事件赶上本帧。
#[test]
fn begin_frame_before_due_waits_for_slot_and_handles_events_arriving_meanwhile() {
    let mut runtime = Runtime::new(config(200, 20)); // 50ms 一帧
    let mut app = TestApp::default();
    runtime.begin_frame(&mut app);
    runtime.end_frame(false);
    let frame_at = Instant::now();

    let sender = runtime.sender();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(15));
        sender.send(Ev::Add(42)).unwrap();
    });
    let frame = runtime.begin_frame(&mut app);
    let elapsed = frame_at.elapsed();
    assert_eq!(app.seen, [42], "等待期间到达的事件在本帧前被消费");
    assert_eq!(frame.handled, 1);
    assert!(
        elapsed >= Duration::from_millis(45) && elapsed < Duration::from_millis(80),
        "到帧时间才返回：{elapsed:?}"
    );
}

/// 外部帧模式：事件洪流下 begin_frame 仍在帧时间返回，帧率不超上限、也不被拖慢。
#[test]
fn begin_frame_under_event_flood_keeps_frame_rate() {
    let mut runtime = Runtime::new(config(200, 50)); // 20ms 一帧
    let sender = runtime.sender();
    let stop = Arc::new(AtomicBool::new(false));
    let producer = {
        let stop = stop.clone();
        thread::spawn(move || {
            let mut value = 0;
            while !stop.load(AtomicOrdering::Relaxed) {
                if sender.send(Ev::Add(value)).is_err() {
                    break;
                }
                value += 1;
                if value % 64 == 0 {
                    thread::yield_now();
                }
            }
        })
    };
    let mut app = TestApp::default();
    let started = Instant::now();
    let mut frames = 0;
    while started.elapsed() < Duration::from_millis(500) {
        runtime.begin_frame(&mut app);
        runtime.end_frame(false);
        frames += 1;
    }
    stop.store(true, AtomicOrdering::Relaxed);
    producer.join().unwrap();
    // 500ms / 20ms = 25 帧；允许调度抖动，但不能明显超出或被洪流拖慢。
    assert!((20..=27).contains(&frames), "frames={frames}");
    assert!(
        app.seen.len() > 1000,
        "洪流期间持续消费事件：{}",
        app.seen.len()
    );
}

/// 外部帧模式：end_frame 按定时器、唤醒点和"绘制中又请求渲染"给出下次唤醒。
#[test]
fn end_frame_reports_next_wakeup_from_timers_wake_and_render_again() {
    let mut runtime = Runtime::new(config(200, 10)); // 100ms 一帧
    let mut app = TestApp::default();
    runtime.begin_frame(&mut app);
    assert_eq!(runtime.end_frame(false), None);

    runtime.wake_at(Instant::now() + Duration::from_millis(500));
    let next = runtime.end_frame(false).unwrap();
    assert!(next > Duration::from_millis(400) && next <= Duration::from_millis(500));

    let next = runtime.end_frame(true).unwrap();
    assert!(
        next > Duration::from_millis(80) && next <= Duration::from_millis(100),
        "绘制中又请求渲染：下一帧到点再来，{next:?}"
    );
}

/// 外部帧模式：到期定时器在 begin_frame 里触发，包括等帧期间到期的。
#[test]
fn begin_frame_fires_timers_that_come_due_while_waiting_for_slot() {
    struct TimerOnce(Vec<u32>, bool);
    impl Handler<Ev> for TimerOnce {
        fn handle(&mut self, event: Ev, _ctx: &mut Ctx<'_, Ev>) {
            if let Ev::Tick(value) = event {
                self.0.push(value);
            }
        }
        fn batch_start(&mut self, ctx: &mut Ctx<'_, Ev>) {
            if std::mem::take(&mut self.1) {
                ctx.schedule_after(Duration::from_millis(10), Ev::Tick(1));
            }
        }
    }
    let mut runtime = Runtime::new(config(200, 20)); // 50ms 一帧
    let mut app = TimerOnce(Vec::new(), false);
    runtime.begin_frame(&mut app);
    runtime.end_frame(false);
    app.1 = true;
    runtime.begin_frame(&mut app);
    assert_eq!(app.0, [1]);
}

/// 运行中修改帧率上限立即作用于下一帧。
#[test]
fn set_config_changes_frame_interval_for_next_frame() {
    let mut runtime = Runtime::new(config(200, 1)); // 1s 一帧
    let mut app = TestApp::default();
    runtime.begin_frame(&mut app);
    runtime.end_frame(false);
    runtime.set_config(config(200, 50)); // 20ms 一帧
    let started = Instant::now();
    runtime.begin_frame(&mut app);
    assert!(started.elapsed() < Duration::from_millis(60));
}

/// render 发现没有可画内容并 skip_frame：不占用帧时间片，紧接着的真实变化立即出帧。
#[test]
fn skipped_render_does_not_consume_frame_slot() {
    struct MaybeDraw {
        draw_next: bool,
        frames: Vec<Instant>,
    }
    impl Handler<Ev> for MaybeDraw {
        fn handle(&mut self, event: Ev, ctx: &mut Ctx<'_, Ev>) {
            match event {
                // "可能有变化"：请求渲染，但实际没有内容
                Ev::Dirty => ctx.mark_render_dirty(),
                // 真实变化
                Ev::Add(_) => {
                    self.draw_next = true;
                    ctx.mark_render_dirty();
                }
                _ => {}
            }
        }
    }
    impl App<Ev> for MaybeDraw {
        fn render(&mut self, ctx: &mut Ctx<'_, Ev>) {
            if std::mem::take(&mut self.draw_next) {
                self.frames.push(Instant::now());
            } else {
                ctx.skip_frame();
            }
        }
    }
    let mut runtime = Runtime::new(config(200, 4)); // 250ms 一帧
    let sender = runtime.sender();
    let mut app = MaybeDraw {
        draw_next: false,
        frames: Vec::new(),
    };
    sender.send(Ev::Dirty).unwrap();
    let first = runtime.step(&mut app);
    assert!(!first.rendered, "空渲染不算出帧");
    assert_eq!(runtime.stats().skipped_renders, 1);

    sender.send(Ev::Add(1)).unwrap();
    let started = Instant::now();
    let second = runtime.step(&mut app);
    assert!(second.rendered, "空渲染没有占用时间片，真实变化立即出帧");
    assert!(started.elapsed() < Duration::from_millis(50));
    assert_eq!(app.frames.len(), 1);
}

/// has_pending_events 只预取不消费：之后按原顺序取出。
#[test]
fn has_pending_events_peeks_without_reordering() {
    let mut runtime = Runtime::new(config(200, 0));
    let mut app = TestApp::default();
    assert!(!runtime.has_pending_events());
    let sender = runtime.sender();
    for value in 0..3 {
        sender.send(Ev::Add(value)).unwrap();
    }
    assert!(runtime.has_pending_events());
    assert!(runtime.has_pending_events(), "重复调用不消费");
    runtime.step(&mut app);
    assert_eq!(app.seen, [0, 1, 2]);
    assert!(!runtime.has_pending_events());
}

/// 处理函数阻塞超过一帧会计入 `slow_handler_calls`；三种驱动方式都统计，快的不算。
#[test]
fn slow_handle_calls_are_counted_in_every_drive_mode() {
    let slow = SLOW_HANDLER_CALL + Duration::from_millis(10);
    let send_mix = |runtime: &Runtime<Ev>| {
        let sender = runtime.sender();
        sender.send(Ev::Add(1)).unwrap();
        sender.send(Ev::Slow(slow)).unwrap();
        sender.send(Ev::Add(2)).unwrap();
    };
    let check = |mode: &str, stats: Stats| {
        assert_eq!(stats.events, 3, "{mode}");
        assert_eq!(stats.slow_handler_calls, 1, "{mode}");
        assert!(stats.longest_handler_call >= slow, "{mode}: {stats:?}");
    };

    let mut runtime = Runtime::new(config(1000, 0));
    send_mix(&runtime);
    runtime.drain(&mut TestApp::default(), Duration::from_secs(1));
    check("drain", runtime.stats());

    let mut runtime = Runtime::new(config(1000, 0));
    send_mix(&runtime);
    runtime.step(&mut TestApp::default());
    check("step", runtime.stats());

    let mut runtime = Runtime::new(config(1000, 0));
    send_mix(&runtime);
    runtime.begin_frame(&mut TestApp::default());
    runtime.end_frame(false);
    check("begin_frame", runtime.stats());
}

/// 只有快事件时不报慢处理。
#[test]
fn fast_handle_calls_are_not_counted_as_slow() {
    let mut runtime = Runtime::new(config(1000, 0));
    let sender = runtime.sender();
    for value in 0..1000 {
        sender.send(Ev::Add(value)).unwrap();
    }
    runtime.step(&mut TestApp::default());
    let stats = runtime.stats();
    assert_eq!(stats.events, 1000);
    assert_eq!(stats.slow_handler_calls, 0);
    assert!(stats.longest_handler_call < SLOW_HANDLER_CALL, "{stats:?}");
}

/// 慢的定时器事件和慢的 `batch_end` 也会计入。
#[test]
fn slow_timer_event_and_slow_batch_end_are_counted() {
    struct SlowBatchEnd(Duration);
    impl Handler<Ev> for SlowBatchEnd {
        fn handle(&mut self, event: Ev, _ctx: &mut Ctx<'_, Ev>) {
            if let Ev::Slow(duration) = event {
                thread::sleep(duration);
            }
        }
        fn batch_end(&mut self, _ctx: &mut Ctx<'_, Ev>) {
            thread::sleep(self.0);
        }
    }
    let slow = SLOW_HANDLER_CALL + Duration::from_millis(10);
    let mut runtime = Runtime::new(config(1000, 0));
    let mut app = SlowBatchEnd(slow);
    {
        let mut render_requested = false;
        let mut ctx = Ctx {
            sender: &runtime.sender,
            timers: &mut runtime.timers,
            wake: &mut runtime.wake,
            render_requested: &mut render_requested,
            frame_skipped: false,
            quit: &mut runtime.quit,
            now: Instant::now(),
        };
        ctx.schedule_after(Duration::ZERO, Ev::Slow(slow));
    }
    runtime.drain(&mut app, Duration::from_secs(1));
    let stats = runtime.stats();
    assert_eq!(stats.events, 1);
    assert_eq!(stats.slow_handler_calls, 2, "{stats:?}");
}
