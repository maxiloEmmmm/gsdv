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

impl App<Ev> for TestApp {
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
    impl App<Ev> for TimerApp {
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
    impl App<Ev> for Animated {
        fn handle(&mut self, event: Ev, ctx: &mut Ctx<'_, Ev>) {
            if event == Ev::Quit {
                ctx.quit();
            } else {
                ctx.mark_render_dirty();
            }
        }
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
