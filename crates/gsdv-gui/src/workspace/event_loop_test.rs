//! egui 前端接入 uiloop 的时序测试。
//!
//! `EframeSim` 按 eframe 0.38 native 的调度规则驱动真实的 `GsdvGuiApp`
//! （见 eframe `native/run.rs`、`epi_integration.rs`）：
//! - `Context::set_request_repaint_callback` 收到的请求变成 `RepaintAt(when)`，
//!   多个请求取最早；请求里的 `cumulative_pass_nr` 落后当前 2 遍以上时丢弃（outdated）。
//! - 窗口输入事件 -> `RepaintNext`：立刻重绘（覆盖已排的时间）。
//! - 可见时每次重绘是一次 `Context::run_ui`，每遍先 `App::logic` 再 `App::ui`；
//!   `request_discard` 时同一帧多遍。窗口隐藏时只跑 `Context::run_logic` + `App::logic`。
//! - 画完返回 Wait：之后只靠 repaint 请求或输入唤醒。
//!
//! 测试 app 没有 workspace，不会启动 Agent 进程；每帧前断言 store 没有被标脏（或标脏时
//! 已有一次模拟的写入在途，writer 不会再启动保存），保证测试永远不会写用户的 `~/.gsdv/store`。

use super::*;
use crate::workspace::terminal_host::{TerminalRuntimeEvent, TerminalRuntimeEventKind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

/// 测试帧率：50ms 一帧，时序断言留足调度抖动余量。
const TEST_FPS: u16 = 20;
const TEST_FRAME: Duration = Duration::from_millis(50);

#[derive(Debug, Clone)]
struct FrameRecord {
    /// eframe 调用 update（Context::run）的时刻。
    started: Instant,
    /// 每次 update 调用（每一遍）的耗时。
    passes: Vec<Duration>,
    /// 事件循环记录的开始绘制时刻（等完帧时间片之后）。
    painted_at: Instant,
}

struct EframeSim {
    ctx: egui::Context,
    /// repaint 回调收到的 (when, cumulative_pass_nr)。
    requests: Arc<Mutex<Vec<(Instant, u64)>>>,
    next_repaint: Option<Instant>,
    pending_input: Vec<egui::Event>,
    frame: eframe::Frame,
    started: Instant,
    /// 每帧（一次 Context::run）的记录。
    frames: Vec<FrameRecord>,
    dropped_outdated: usize,
    /// 测试注入：下一帧第一遍里调用 request_discard。
    discard_next_frame: bool,
    /// 窗口隐藏：eframe 只调 `App::logic`。
    hidden: bool,
    logic_only_calls: usize,
}

impl EframeSim {
    fn new() -> Self {
        let ctx = egui::Context::default();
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
            frame: eframe::Frame::_new_kittest(),
            started: Instant::now(),
            frames: Vec::new(),
            dropped_outdated: 0,
            discard_next_frame: false,
            hidden: false,
            logic_only_calls: 0,
        }
    }

    /// eframe `user_event(RequestRepaint)` + `RepaintAt`：取最早；过期的丢弃。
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

    /// 窗口输入事件：egui-winit 认为需要重绘 -> `RepaintNext`（立即，覆盖）。
    fn window_input(&mut self, event: egui::Event) {
        self.pending_input.push(event);
        self.next_repaint = Some(Instant::now());
    }

    fn run_frame(&mut self, app: &mut GsdvGuiApp) {
        // 标脏只在模拟"写入在途"时允许：在途时 writer 不会再启动保存。
        assert!(
            app.ctl.workspace.workspace_store_dirty_at.is_none()
                || app.ctl.workspace_store_save_pending,
            "测试不能触发 store 写入"
        );
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            time: Some(self.started.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.pending_input),
            ..Default::default()
        };
        let frame = &mut self.frame;
        if self.hidden {
            self.logic_only_calls += 1;
            let _ = self
                .ctx
                .run_logic(&raw_input, |ctx| eframe::App::logic(app, ctx, frame));
            return;
        }
        let discard = std::mem::take(&mut self.discard_next_frame);
        let mut passes = Vec::new();
        let started = Instant::now();
        let mut output = self.ctx.run_ui(raw_input, |ui| {
            let pass_started = Instant::now();
            eframe::App::logic(app, &ui.ctx().clone(), frame);
            eframe::App::ui(app, ui, frame);
            if passes.is_empty() && discard {
                ui.ctx().request_discard("event_loop_test");
            }
            passes.push(pass_started.elapsed());
        });
        // 没有真实 painter：纹理增量直接丢弃（egui 0.37 起要求显式处理）。
        output.textures_delta.clear();
        let painted_at = app.event_loop.as_ref().unwrap().last_frame_at().unwrap();
        self.frames.push(FrameRecord {
            started,
            passes,
            painted_at,
        });
    }

    /// 跑 `duration`：到点就重绘，期间每 1ms 处理一次跨线程 repaint 请求。
    fn run_for(&mut self, app: &mut GsdvGuiApp, duration: Duration) {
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

    /// 让启动阶段的重绘（字体、布局、egui 自己的两帧）全部结束：
    /// 直到连续 4 个帧间隔没有任何重绘（最多 5 秒）。
    fn settle(&mut self, app: &mut GsdvGuiApp) {
        self.next_repaint = Some(Instant::now());
        let give_up = Instant::now() + Duration::from_secs(5);
        loop {
            let before = self.frames.len();
            self.run_for(app, TEST_FRAME * 4);
            if self.frames.len() == before {
                return;
            }
            assert!(Instant::now() < give_up, "启动后一直在重绘");
        }
    }
}

/// 没有 workspace 的 app，帧率固定为 `TEST_FPS`，接入模拟的 egui Context。
fn sim_app(sim: &EframeSim) -> GsdvGuiApp {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        active_workspace: 0,
        workspaces: Vec::new(),
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
    });
    // 不读用户设置里的番茄钟等定时功能，只保留确定的帧率。
    app.ctl.runtime_settings = RuntimeSettings {
        max_frame_rate: TEST_FPS,
        ..RuntimeSettings::default()
    };
    app.bind_egui_context(&sim.ctx);
    app.event_frames.attach(&sim.ctx);
    app
}

/// 一个"可见状态变化"的轻量事件：走 TerminalRuntime -> request_app_repaint。
fn visible_change_event() -> AppEvent {
    AppEvent::Workspace(WorkspaceEvent::TerminalRuntime(TerminalRuntimeEvent {
        id: u64::MAX,
        kind: TerminalRuntimeEventKind::Repaint,
    }))
}

/// 相邻两次开始绘制的间隔不小于帧间隔（计时器抖动留 2ms）。
fn assert_paint_gaps_respect_frame_interval(frames: &[FrameRecord]) {
    for pair in frames.windows(2) {
        let gap = pair[1].painted_at.duration_since(pair[0].painted_at);
        assert!(
            gap >= TEST_FRAME - Duration::from_millis(2),
            "两次完整绘制间隔小于帧间隔：{gap:?}"
        );
    }
}

fn handled_events(app: &GsdvGuiApp) -> u64 {
    app.event_loop.as_ref().unwrap().stats().events
}

/// 空闲时没有任何事件就不重绘：没有 FPS 空转。
#[test]
fn egui_idle_app_does_not_repaint() {
    let mut sim = EframeSim::new();
    let mut app = sim_app(&sim);
    sim.settle(&mut app);
    let since = Instant::now();
    sim.run_for(&mut app, Duration::from_millis(800));
    let frames = sim.frames_since(since);
    assert!(frames.is_empty(), "空闲仍在重绘：{} 帧", frames.len());
}

/// 空闲后单个后台事件：立即画（不白等一整帧），而且只画一帧
/// （egui 对零延迟请求会连画两帧，闸门至少用 1ms 延迟避开）。
#[test]
fn egui_background_event_after_idle_paints_once_without_waiting_a_frame() {
    let mut sim = EframeSim::new();
    let mut app = sim_app(&sim);
    sim.settle(&mut app);

    let sent = Instant::now();
    app.app_event_tx.send(visible_change_event()).unwrap();
    sim.run_for(&mut app, Duration::from_millis(400));

    let frames = sim.frames_since(sent);
    assert_eq!(frames.len(), 1, "一个事件应只画一帧：{frames:?}");
    let latency = frames[0].painted_at.duration_since(sent);
    assert!(
        latency < TEST_FRAME / 2,
        "空闲后的事件不应等一个帧间隔：{latency:?} sent={:?} frame={:?} prev={:?}",
        sent.elapsed(),
        frames[0],
        sim.frames
            .iter()
            .rev()
            .nth(1)
            .map(|frame| sent.saturating_duration_since(frame.painted_at))
    );
}

/// 后台事件洪流：全部消费，完整绘制不超过帧率上限，也不被洪流拖慢。
#[test]
fn egui_background_event_flood_is_capped_at_max_frame_rate() {
    let mut sim = EframeSim::new();
    let mut app = sim_app(&sim);
    sim.settle(&mut app);

    let sender = app.app_event_tx.clone();
    let sent = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let producer = {
        let (sent, stop) = (sent.clone(), stop.clone());
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if sender.send(visible_change_event()).is_err() {
                    break;
                }
                sent.fetch_add(1, Ordering::Relaxed);
                thread::sleep(Duration::from_micros(200));
            }
        })
    };
    let before = handled_events(&app);
    let since = Instant::now();
    sim.run_for(&mut app, Duration::from_millis(1000));
    stop.store(true, Ordering::Relaxed);
    producer.join().unwrap();
    // 收尾：让最后一批事件被消费。
    sim.run_for(&mut app, TEST_FRAME * 3);

    let frames = sim.frames_since(since);
    let in_window = frames
        .iter()
        .filter(|frame| frame.started.duration_since(since) < Duration::from_millis(1000))
        .count();
    assert!(
        (14..=22).contains(&in_window),
        "1s 内应约 {TEST_FPS} 帧：{in_window}"
    );
    assert_paint_gaps_respect_frame_interval(&frames);
    let handled = handled_events(&app) - before;
    assert_eq!(
        handled as usize,
        sent.load(Ordering::Relaxed),
        "洪流里的事件必须全部消费"
    );
}

/// eframe 被输入提前唤醒（鼠标移动按显示器频率到来）：仍不超过帧率上限；
/// 等帧期间到达的后台事件赶在本帧绘制前被消费。
#[test]
fn egui_early_input_wakeups_wait_for_frame_slot_and_consume_events_meanwhile() {
    let mut sim = EframeSim::new();
    let mut app = sim_app(&sim);
    sim.settle(&mut app);

    let since = Instant::now();
    let end = since + Duration::from_millis(600);
    let mut x = 10.0;
    while Instant::now() < end {
        x += 1.0;
        sim.window_input(egui::Event::PointerMoved(egui::pos2(x, 100.0)));
        sim.run_for(&mut app, Duration::from_millis(5));
    }
    let frames = sim.frames_since(since);
    assert_paint_gaps_respect_frame_interval(&frames);
    assert!(
        frames
            .iter()
            .any(|frame| frame.painted_at > frame.started + Duration::from_millis(5)),
        "输入风暴下应出现提前唤醒后等帧时间片的情况"
    );
    assert!(frames.len() <= 14, "600ms 内最多约 12 帧：{}", frames.len());

    // 刚画完一帧后立刻被输入唤醒：update 等帧时间片；等待中发出的事件在本帧消费。
    sim.window_input(egui::Event::PointerMoved(egui::pos2(1.0, 1.0)));
    sim.run_for(&mut app, Duration::from_millis(1));
    let sender = app.app_event_tx.clone();
    let worker = thread::spawn(move || {
        thread::sleep(Duration::from_millis(10));
        sender.send(visible_change_event()).unwrap();
    });
    let before = handled_events(&app);
    sim.window_input(egui::Event::PointerMoved(egui::pos2(2.0, 2.0)));
    let frame_start = Instant::now();
    sim.run_frame(&mut app);
    worker.join().unwrap();
    assert!(
        frame_start.elapsed() >= TEST_FRAME - Duration::from_millis(10),
        "提前唤醒的 update 应等到帧时间片"
    );
    assert_eq!(
        handled_events(&app) - before,
        1,
        "等待期间到达的事件应在本帧绘制前消费"
    );
}

/// egui multipass：request_discard 让同一帧调用两次 update，第二遍不再等帧时间、不消费事件。
#[test]
fn egui_multipass_second_pass_does_not_wait_for_frame_slot() {
    let mut sim = EframeSim::new();
    let mut app = sim_app(&sim);
    sim.settle(&mut app);

    let batches_before = app.event_loop.as_ref().unwrap().stats().batches;
    sim.discard_next_frame = true;
    sim.run_frame(&mut app);
    let frame = sim.frames.last().unwrap().clone();
    assert_eq!(frame.passes.len(), 2, "request_discard 应触发第二遍");
    assert!(
        frame.passes[1] < TEST_FRAME / 2,
        "第二遍不应再等一个帧间隔：{frame:?}"
    );
    assert_eq!(
        app.event_loop.as_ref().unwrap().stats().batches - batches_before,
        3,
        "两遍 logic 各一批 + 第一遍 ui 等帧一批；第二遍 ui 不等帧"
    );
}

/// handler 在绘制前请求的渲染由本帧满足，不额外安排下一帧。
#[test]
fn egui_render_requests_before_paint_do_not_schedule_extra_frame() {
    let mut sim = EframeSim::new();
    let mut app = sim_app(&sim);
    sim.settle(&mut app);

    for _ in 0..5 {
        app.app_event_tx.send(visible_change_event()).unwrap();
    }
    let since = Instant::now();
    sim.run_for(&mut app, Duration::from_millis(400));
    assert_eq!(
        sim.frames_since(since).len(),
        1,
        "一批事件的渲染请求合并成一帧"
    );
    assert_eq!(sim.dropped_outdated, 0);
}

/// 到期事件按实例移除 Toast，例如旧提示消失时新提示仍在。
#[test]
fn expired_toasts_are_removed_by_event_not_by_paint() {
    let ctx = egui::Context::default();
    let mut app = GsdvGuiApp::from(InitialGuiData {
        active_workspace: 0,
        workspaces: Vec::new(),
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
    });
    app.ctl.push_global_layer(AppLayer::Toast(Toast {
        message: "old".into(),
        level: gsdv_core::workspace::model::ToastLevel::Info,
        created_at: Instant::now() - shared::notifications::TOAST_LIFETIME,
    }));
    app.ctl.push_toast("fresh", ToastLevel::Info);
    assert_eq!(app.ctl.next_toast_expiration_delay(), Some(Duration::ZERO));

    app.drain_app_events(&ctx, Instant::now(), Duration::from_millis(50));

    let messages: Vec<_> = app
        .ctl
        .toasts()
        .map(|(_, toast)| toast.message.as_str())
        .collect();
    assert_eq!(messages, ["fresh"]);
    assert!(app.ctl.next_toast_expiration_delay().unwrap() > Duration::from_secs(3));
}

/// 窗口隐藏（只跑 logic）：业务截止时间（toast 过期）照样按时触发，且不按帧率空转。
#[test]
fn egui_hidden_window_still_runs_business_deadlines_without_spinning() {
    let mut sim = EframeSim::new();
    let mut app = sim_app(&sim);
    sim.settle(&mut app);

    sim.hidden = true;
    app.ctl.push_global_layer(AppLayer::Toast(Toast {
        message: "expiring".into(),
        level: gsdv_core::workspace::model::ToastLevel::Info,
        created_at: Instant::now() - shared::notifications::TOAST_LIFETIME
            + Duration::from_millis(200),
    }));
    // 隐藏状态下的唤醒：让 eframe 跑一次 logic，登记截止时间。
    app.app_event_tx.send(visible_change_event()).unwrap();
    sim.run_for(&mut app, Duration::from_millis(700));

    assert!(
        app.ctl.toasts().next().is_none(),
        "隐藏时 toast 也应按时过期"
    );
    assert!(
        sim.logic_only_calls <= 6,
        "隐藏时不应按帧率空转：logic 调用 {} 次",
        sim.logic_only_calls
    );
}

/// 输入标记在 logic 开头重置：logic 里消费的 UI 命令设置的标记要留到本帧绘制，
/// 不能被随后的 ui（begin_ui）清掉。
#[test]
fn input_suppression_set_by_logic_events_survives_until_paint() {
    let mut sim = EframeSim::new();
    let mut app = sim_app(&sim);
    sim.settle(&mut app);
    assert!(!app.suppress_default_agent_input);

    app.app_event_tx
        .send(AppEvent::InputUiCommand(UiCommand::CloseTopLayer))
        .unwrap();
    sim.run_frame(&mut app);
    assert!(
        app.suppress_default_agent_input,
        "本帧 logic 消费的命令设置的抑制标记被清掉了"
    );

    // 下一帧开头重置。
    sim.run_frame(&mut app);
    assert!(!app.suppress_default_agent_input);
}

/// store 防抖与写入在途时的唤醒节奏：防抖期间不画，到点后（写入还在途、又标脏）按帧率醒来，
/// 写入结束后回到空闲。节奏只由 `next_update_delay` 决定。
#[test]
fn egui_store_debounce_and_in_flight_write_wake_cadence() {
    let mut sim = EframeSim::new();
    let mut app = sim_app(&sim);
    sim.settle(&mut app);

    // 一次写入在途（不会真的启动保存），期间又有状态标脏。
    let dirty_at = Instant::now();
    app.ctl.workspace_store_save_pending = true;
    app.ctl.workspace.workspace_store_dirty_at = Some(dirty_at);
    app.app_event_tx.send(visible_change_event()).unwrap();
    sim.run_for(&mut app, Duration::from_millis(450));

    let frames = sim.frames_since(dirty_at);
    let debounce = gsdv_core::workspace::controller::lifecycle::WORKSPACE_STORE_SAVE_DEBOUNCE;
    // 第一帧是事件本身；第二帧要等到防抖到点。
    assert!(frames.len() >= 2, "防抖到点后没有醒来：{frames:?}");
    let second = frames[1].painted_at.duration_since(dirty_at);
    assert!(
        second >= debounce - Duration::from_millis(2),
        "防抖期间提前醒来：{second:?}"
    );
    assert!(
        second < debounce + TEST_FRAME,
        "防抖到点后没有及时醒来：{second:?}"
    );
    // 到点后写入仍在途：每帧都按帧率醒来，既不更快也不停下。
    let in_flight = &frames[1..];
    assert_paint_gaps_respect_frame_interval(in_flight);
    for pair in in_flight.windows(2) {
        let gap = pair[1].painted_at.duration_since(pair[0].painted_at);
        assert!(gap < TEST_FRAME * 2, "写入在途时唤醒间隔过长：{gap:?}");
    }

    // 写入结束且没有新的脏标记：回到空闲。
    app.ctl.workspace_store_save_pending = false;
    app.ctl.workspace.workspace_store_dirty_at = None;
    sim.run_for(&mut app, TEST_FRAME * 2);
    let since = Instant::now();
    sim.run_for(&mut app, Duration::from_millis(400));
    assert!(sim.frames_since(since).is_empty(), "写入结束后仍在重绘");
}
