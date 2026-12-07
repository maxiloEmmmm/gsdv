//! egui helper 的时序测试。
//!
//! `EframeSim` 按 eframe 0.38 native 的调度规则驱动（`native/run.rs`、`epi_integration.rs`）：
//! - repaint 回调 -> `RepaintAt(when)`，多个取最早；请求的 `cumulative_pass_nr`
//!   落后当前 2 遍以上时丢弃（outdated）。
//! - 窗口输入 -> `RepaintNext`：立即重绘（覆盖已排的时间）。
//! - 可见时每次重绘是一次 `Context::run_ui`，里面先 `App::logic` 再 `App::ui`；
//!   `request_discard` 时同一帧多遍。窗口隐藏时只跑 `Context::run_logic` + `App::logic`。

use super::*;
use crate::{Ctx, Sender};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};
use std::thread;

const FPS: u32 = 20;
const FRAME: Duration = Duration::from_millis(50);

#[derive(Debug)]
enum Ev {
    Change,
    ScheduleTick(Duration),
    Tick,
}

#[derive(Default)]
struct State {
    handled: u64,
    ticks: Vec<Instant>,
}

impl Handler<Ev> for State {
    fn handle(&mut self, event: Ev, ctx: &mut Ctx<'_, Ev>) {
        self.handled += 1;
        match event {
            Ev::Change => ctx.mark_render_dirty(),
            Ev::ScheduleTick(delay) => ctx.schedule_after(delay, Ev::Tick),
            Ev::Tick => self.ticks.push(Instant::now()),
        }
    }
}

/// 按模块文档接入的最小 eframe app。
struct TestApp {
    runtime: Runtime<Ev>,
    frames: EguiFrames,
    state: State,
    /// 测试注入：在第一遍绘制中途投递一个事件（模拟后台线程在绘制期间投递）。
    send_during_paint: Option<Sender<Ev>>,
}

impl TestApp {
    fn new(ctx: &Context) -> Self {
        let (runtime, frames) = runtime::<Ev>(Config {
            event_budget: Duration::from_millis(200),
            max_frame_rate: FPS,
        });
        frames.attach(ctx);
        Self {
            runtime,
            frames,
            state: State::default(),
            send_during_paint: None,
        }
    }

    fn logic(&mut self, _ctx: &Context) {
        self.frames.logic(&mut self.runtime, &mut self.state);
    }

    fn ui(&mut self, ui: &mut ::egui::Ui) {
        self.frames
            .begin_ui(&mut self.runtime, &ui.ctx().clone(), &mut self.state);
        ui.label(format!("handled {}", self.state.handled));
        if ui.ctx().current_pass_index() == 0
            && let Some(sender) = self.send_during_paint.take()
        {
            sender.send(Ev::Change).unwrap();
        }
        self.frames.end_ui(&mut self.runtime, false);
    }
}

#[derive(Debug, Clone)]
struct FrameRecord {
    started: Instant,
    passes: Vec<Duration>,
    painted_at: Instant,
}

struct EframeSim {
    ctx: Context,
    requests: Arc<Mutex<Vec<(Instant, u64)>>>,
    next_repaint: Option<Instant>,
    pending_input: Vec<::egui::Event>,
    started: Instant,
    frames: Vec<FrameRecord>,
    logic_only_calls: usize,
    dropped_outdated: usize,
    discard_next_frame: bool,
    hidden: bool,
}

impl EframeSim {
    fn new() -> Self {
        let ctx = Context::default();
        let requests = Arc::new(Mutex::new(Vec::new()));
        {
            let requests = requests.clone();
            ctx.set_request_repaint_callback(move |info| {
                requests
                    .lock()
                    .unwrap()
                    .push((Instant::now() + info.delay, info.current_cumulative_pass_nr));
            });
        }
        Self {
            ctx,
            requests,
            next_repaint: None,
            pending_input: Vec::new(),
            started: Instant::now(),
            frames: Vec::new(),
            logic_only_calls: 0,
            dropped_outdated: 0,
            discard_next_frame: false,
            hidden: false,
        }
    }

    fn process_repaint_requests(&mut self) {
        let requests = std::mem::take(&mut *self.requests.lock().unwrap());
        let current = self.ctx.cumulative_pass_nr();
        for (when, pass_nr) in requests {
            if current == pass_nr || current == pass_nr + 1 {
                self.next_repaint = Some(self.next_repaint.map_or(when, |at| at.min(when)));
            } else {
                self.dropped_outdated += 1;
            }
        }
    }

    fn window_input(&mut self, event: ::egui::Event) {
        self.pending_input.push(event);
        self.next_repaint = Some(Instant::now());
    }

    fn raw_input(&mut self) -> ::egui::RawInput {
        ::egui::RawInput {
            screen_rect: Some(::egui::Rect::from_min_size(
                ::egui::Pos2::ZERO,
                ::egui::vec2(800.0, 600.0),
            )),
            time: Some(self.started.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.pending_input),
            ..Default::default()
        }
    }

    fn run_frame(&mut self, app: &mut TestApp) {
        let raw_input = self.raw_input();
        if self.hidden {
            self.logic_only_calls += 1;
            let _ = self.ctx.run_logic(&raw_input, |ctx| app.logic(ctx));
            return;
        }
        let discard = std::mem::take(&mut self.discard_next_frame);
        let mut passes = Vec::new();
        let started = Instant::now();
        let mut output = self.ctx.run_ui(raw_input, |ui| {
            let pass_started = Instant::now();
            app.logic(&ui.ctx().clone());
            app.ui(ui);
            if passes.is_empty() && discard {
                ui.ctx().request_discard("uiloop egui test");
            }
            passes.push(pass_started.elapsed());
        });
        // 没有真实 painter：纹理增量直接丢弃（egui 0.37 要求显式处理）。
        output.textures_delta.clear();
        let painted_at = app.runtime.last_frame_at().unwrap();
        self.frames.push(FrameRecord {
            started,
            passes,
            painted_at,
        });
    }

    fn run_for(&mut self, app: &mut TestApp, duration: Duration) {
        let end = Instant::now() + duration;
        loop {
            self.process_repaint_requests();
            let now = Instant::now();
            if now >= end {
                return;
            }
            if self.next_repaint.is_some_and(|at| at <= now) {
                self.next_repaint = None;
                self.run_frame(app);
                continue;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn frames_since(&self, since: Instant) -> Vec<FrameRecord> {
        self.frames
            .iter()
            .filter(|frame| frame.started >= since)
            .cloned()
            .collect()
    }

    /// 直到连续 4 个帧间隔没有重绘（最多 5 秒）。
    fn settle(&mut self, app: &mut TestApp) {
        self.next_repaint = Some(Instant::now());
        let give_up = Instant::now() + Duration::from_secs(5);
        loop {
            let before = self.frames.len() + self.logic_only_calls;
            self.run_for(app, FRAME * 4);
            if self.frames.len() + self.logic_only_calls == before {
                return;
            }
            assert!(Instant::now() < give_up, "启动后一直在重绘");
        }
    }
}

fn setup() -> (EframeSim, TestApp) {
    let mut sim = EframeSim::new();
    let mut app = TestApp::new(&sim.ctx);
    sim.settle(&mut app);
    (sim, app)
}

fn assert_paint_gaps(frames: &[FrameRecord]) {
    for pair in frames.windows(2) {
        let gap = pair[1].painted_at.duration_since(pair[0].painted_at);
        assert!(
            gap >= FRAME - Duration::from_millis(2),
            "两次绘制间隔小于帧间隔：{gap:?}"
        );
    }
}

/// 空闲时没有事件就不重绘。
#[test]
fn idle_does_not_repaint() {
    let (mut sim, mut app) = setup();
    let since = Instant::now();
    sim.run_for(&mut app, Duration::from_millis(600));
    assert!(sim.frames_since(since).is_empty());
}

/// 空闲后单个事件：立即画（不白等一帧），只画一帧（避开 egui 零延迟连画两帧）。
#[test]
fn event_after_idle_paints_once_immediately() {
    let (mut sim, mut app) = setup();
    let sent = Instant::now();
    app.runtime.sender().send(Ev::Change).unwrap();
    sim.run_for(&mut app, Duration::from_millis(400));
    let frames = sim.frames_since(sent);
    assert_eq!(frames.len(), 1, "{frames:?}");
    let latency = frames[0].painted_at.duration_since(sent);
    assert!(latency < FRAME / 2, "{latency:?}");
}

/// 后台事件洪流：全部消费，绘制不超过帧率上限。
#[test]
fn background_flood_is_capped_and_fully_consumed() {
    let (mut sim, mut app) = setup();
    let sender = app.runtime.sender();
    let sent = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let producer = {
        let (sent, stop) = (sent.clone(), stop.clone());
        thread::spawn(move || {
            while !stop.load(AtomicOrdering::Relaxed) {
                if sender.send(Ev::Change).is_err() {
                    break;
                }
                sent.fetch_add(1, AtomicOrdering::Relaxed);
                thread::sleep(Duration::from_micros(200));
            }
        })
    };
    let before = app.state.handled;
    let since = Instant::now();
    sim.run_for(&mut app, Duration::from_millis(1000));
    stop.store(true, AtomicOrdering::Relaxed);
    producer.join().unwrap();
    sim.run_for(&mut app, FRAME * 3);

    let frames = sim.frames_since(since);
    let in_window = frames
        .iter()
        .filter(|frame| frame.started.duration_since(since) < Duration::from_millis(1000))
        .count();
    assert!(
        (14..=22).contains(&in_window),
        "1s 内应约 {FPS} 帧：{in_window}"
    );
    assert_paint_gaps(&frames);
    assert_eq!(
        (app.state.handled - before) as usize,
        sent.load(AtomicOrdering::Relaxed)
    );
}

/// 输入风暴提前唤醒：不超过帧率上限；等帧期间到达的事件赶上本帧。
#[test]
fn early_input_waits_for_slot_and_consumes_events_meanwhile() {
    let (mut sim, mut app) = setup();
    let since = Instant::now();
    let end = since + Duration::from_millis(600);
    let mut x = 10.0;
    while Instant::now() < end {
        x += 1.0;
        sim.window_input(::egui::Event::PointerMoved(::egui::pos2(x, 100.0)));
        sim.run_for(&mut app, Duration::from_millis(5));
    }
    let frames = sim.frames_since(since);
    assert_paint_gaps(&frames);
    assert!(frames.len() <= 14, "{}", frames.len());
    assert!(
        frames
            .iter()
            .any(|frame| frame.painted_at > frame.started + Duration::from_millis(5)),
        "应出现提前唤醒后等帧时间片"
    );

    sim.window_input(::egui::Event::PointerMoved(::egui::pos2(1.0, 1.0)));
    sim.run_for(&mut app, Duration::from_millis(1));
    let sender = app.runtime.sender();
    let worker = thread::spawn(move || {
        thread::sleep(Duration::from_millis(10));
        sender.send(Ev::Change).unwrap();
    });
    let before = app.state.handled;
    sim.window_input(::egui::Event::PointerMoved(::egui::pos2(2.0, 2.0)));
    let frame_start = Instant::now();
    sim.run_frame(&mut app);
    worker.join().unwrap();
    assert!(frame_start.elapsed() >= FRAME - Duration::from_millis(10));
    assert_eq!(
        app.state.handled - before,
        1,
        "等帧期间到达的事件应在本帧消费"
    );
}

/// multipass：第二遍不等帧时间、不消费事件。
#[test]
fn multipass_second_pass_does_not_wait() {
    let (mut sim, mut app) = setup();
    let batches_before = app.runtime.stats().batches;
    sim.discard_next_frame = true;
    sim.run_frame(&mut app);
    let frame = sim.frames.last().unwrap().clone();
    assert_eq!(frame.passes.len(), 2);
    assert!(frame.passes[1] < FRAME / 2, "{frame:?}");
    // 每遍 logic 各一批 + 第一遍 begin_ui 一批。
    assert_eq!(app.runtime.stats().batches - batches_before, 3);
}

/// multipass 帧里投递的事件：它的唤醒请求会被 eframe 当作过期丢弃，
/// 但下一遍的 `logic` 会消费它（`end_ui` 的补请求是第二层保险）。
#[test]
fn event_sent_during_multipass_frame_is_handled_despite_dropped_wakeup() {
    let (mut sim, mut app) = setup();
    let before = app.state.handled;
    app.send_during_paint = Some(app.runtime.sender());
    sim.discard_next_frame = true;
    sim.next_repaint = Some(Instant::now());
    sim.run_for(&mut app, Duration::from_millis(300));
    assert!(sim.dropped_outdated > 0, "场景应触发 eframe 的过期丢弃");
    assert!(
        app.state.handled > before,
        "绘制期间投递的事件没有被处理（唤醒丢失）"
    );
}

/// 窗口隐藏（只跑 logic）：事件照样消费，定时器照样触发，不按帧率空转。
#[test]
fn hidden_window_runs_logic_without_spinning() {
    let (mut sim, mut app) = setup();
    sim.hidden = true;
    let sender = app.runtime.sender();
    sender.send(Ev::Change).unwrap();
    sender
        .send(Ev::ScheduleTick(Duration::from_millis(150)))
        .unwrap();
    let since = Instant::now();
    sim.run_for(&mut app, Duration::from_millis(500));
    assert_eq!(app.state.ticks.len(), 1, "隐藏时定时器仍应触发");
    let tick_after = app.state.ticks[0].duration_since(since);
    assert!(
        tick_after >= Duration::from_millis(140) && tick_after < Duration::from_millis(260),
        "{tick_after:?}"
    );
    assert!(
        sim.logic_only_calls <= 4,
        "隐藏时不应按帧率空转：logic 调用 {} 次",
        sim.logic_only_calls
    );
    assert!(sim.frames_since(since).is_empty());
}

/// 闸门：一帧内多次请求合并成一次 egui 唤醒；更早的请求会替换更晚的。
#[test]
fn gate_coalesces_requests_and_prefers_earlier() {
    let ctx = Context::default();
    let calls = Arc::new(Mutex::new(Vec::new()));
    {
        let calls = calls.clone();
        ctx.set_request_repaint_callback(move |info| calls.lock().unwrap().push(info.delay));
    }
    let gate = RepaintGate::new();
    assert!(!gate.request_repaint(), "未 attach 时不请求");
    gate.attach(&ctx);
    gate.frame_started(FRAME);
    assert!(gate.request_repaint());
    assert!(!gate.request_repaint());
    assert!(!gate.request_repaint_after(Duration::from_millis(500)));
    assert_eq!(calls.lock().unwrap().len(), 1);
    let first = calls.lock().unwrap()[0];
    assert!(
        first > Duration::from_millis(40) && first <= FRAME,
        "{first:?}"
    );
}

/// 跑一帧：一个可聚焦控件 + 每帧设置 IME 输出（与终端控件一样），返回本帧是否打断组字。
fn frame_interrupts_ime(ctx: &Context, focus: impl Fn(&::egui::Response)) -> bool {
    let mut output = ctx.run_ui(::egui::RawInput::default(), |ui| {
        let (rect, response) =
            ui.allocate_exact_size(::egui::vec2(200.0, 100.0), ::egui::Sense::click());
        focus(&response);
        ui.output_mut(|output| {
            output.ime = Some(::egui::output::IMEOutput {
                purpose: ::egui::IMEPurpose::Terminal,
                rect,
                cursor_rect: rect,
                should_interrupt_composition: false,
            });
        });
    });
    output.textures_delta.clear();
    output
        .platform_output
        .ime
        .is_some_and(|ime| ime.should_interrupt_composition)
}

/// 已有焦点时 keep_focus 不再请求，不会打断输入法组字。
#[test]
fn keep_focus_does_not_interrupt_ime_once_focused() {
    let ctx = Context::default();
    assert!(
        frame_interrupts_ime(&ctx, keep_focus),
        "首次获得焦点会打断一次"
    );
    for _ in 0..3 {
        assert!(!frame_interrupts_ime(&ctx, keep_focus));
    }
}

/// egui 0.38 只在焦点改变时打断组字。例如连续请求同一控件 → 仅首次打断。
#[test]
fn requesting_focus_again_preserves_ime_composition() {
    let ctx = Context::default();
    assert!(frame_interrupts_ime(&ctx, |response| response.request_focus()));
    for _ in 0..3 {
        assert!(!frame_interrupts_ime(&ctx, |response| response.request_focus()));
    }
}
