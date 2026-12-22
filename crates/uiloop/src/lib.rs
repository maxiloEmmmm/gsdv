//! uiloop：与 UI 框架无关的单线程状态事件循环。
//!
//! 模型：
//! - **状态单线程**：应用状态只在循环线程里读写，没有锁、没有竞争。
//! - **一切变化都是事件**：异步任务、后台线程、键盘鼠标监听、PTY 输出……都只通过
//!   [`Sender`] 投递事件，从不直接修改状态。
//! - **处理函数只改状态**：[`Handler::handle`] 里只能修改内存状态、派发异步工作、
//!   请求渲染或安排定时器；不能阻塞、不能等待结果——结果回来时是新的事件。
//!   文件 IO、外部命令、阻塞网络请求、等锁、重计算都要派到后台，见 [`Handler`] 的规则；
//!   违规可以用 [`Stats::slow_handler_calls`] 发现。
//! - **渲染由处理函数决定**：需要更新画面时调用 [`Ctx::mark_render_dirty`]；
//!   一批里请求再多次也只合并成一次。
//! - **fps 上限**：有待渲染时，距上一帧满一个帧间隔才渲染；没到点就继续处理事件，
//!   等待超时设成"到下一帧的剩余时间"。疯狂"事件 + 渲染请求"也最多每秒 fps 次渲染。
//!
//! 每轮：
//! ```text
//! 等待：事件 / 最近定时器或唤醒点到点 / （有待渲染时）下一帧到点
//! batch_start
//! 在预算内（默认 200ms）消费事件，队列空了、预算用完、或有待渲染且帧到点就停
//! batch_end
//! 有待渲染且到了帧时间：render 一次
//! ```
//!
//! 三种用法：
//! - [`Runtime::run`]：接管主循环（crossterm/TUI 等）。
//! - [`Runtime::step`]：由外部框架驱动、但可以跳过绘制的场景，每次唤醒调一次，
//!   按返回的 [`Step::next_wakeup`] 安排下一次唤醒。
//! - [`Runtime::begin_frame`] / [`Runtime::end_frame`]：外部框架每次唤醒都**必须**
//!   绘制的场景（eframe 的 `update`：跳过绘制会闪屏）。帧还没到点时，
//!   `begin_frame` 一边等帧时间一边继续消费事件（代替 sleep），到点返回由调用方绘制。

#![warn(missing_docs)]

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

/// 循环参数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    /// 每轮消费事件的时间上限；超过后先去渲染，剩余事件留到下一轮。
    pub event_budget: Duration,
    /// 渲染频率上限；0 表示不限（每批有请求就渲染）。
    pub max_frame_rate: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            event_budget: Duration::from_millis(200),
            max_frame_rate: 60,
        }
    }
}

impl Config {
    /// 帧间隔；fps 为 0 时为零。
    pub fn frame_interval(&self) -> Duration {
        if self.max_frame_rate == 0 {
            Duration::ZERO
        } else {
            Duration::from_secs_f64(1.0 / f64::from(self.max_frame_rate))
        }
    }
}

/// 事件处理：持有全部状态，只在循环线程里被访问。
///
/// # 规则
///
/// 所有回调都在循环线程上同步执行，**不能阻塞**：一阻塞，输入、定时器和渲染就一起停住，
/// 事件预算也打断不了正在执行的回调。
///
/// - 只允许：读写内存状态、[`Ctx::mark_render_dirty`]、定时器、[`Ctx::quit`]，
///   以及把工作派到后台并带上 [`Ctx::sender`]。
/// - 禁止：文件读写和目录扫描、`std::process::Command` 等同步外部调用、阻塞的网络请求、
///   `block_on`、等待 channel / 锁 / `JoinHandle`、`thread::sleep`、重 CPU 计算。
/// - 慢工作的结果完成后作为新事件投递回来（示例见 crate README 的"处理函数规则"）。
///
/// 单次超过 [`SLOW_HANDLER_CALL`] 的回调计入 [`Stats::slow_handler_calls`]。
pub trait Handler<E> {
    /// 处理一个事件：只能修改状态、派发异步工作、请求渲染、安排定时器；不能阻塞。
    fn handle(&mut self, event: E, ctx: &mut Ctx<'_, E>);

    /// 每批开始（等待结束后、消费事件前）调用一次。
    ///
    /// 适合把"到期检查"转成事件投递，投递的事件在本批内就会被消费。只能做轻量工作，不能阻塞。
    fn batch_start(&mut self, _ctx: &mut Ctx<'_, E>) {}

    /// 每批事件消费完（渲染判断前）调用一次。
    ///
    /// 适合整理派生状态、决定是否 [`Ctx::mark_render_dirty`]、用 [`Ctx::wake_at`]
    /// 安排下一个业务截止时间。只能做轻量工作。
    fn batch_end(&mut self, _ctx: &mut Ctx<'_, E>) {}

    /// 事件的名字，写进 [`Runtime::pulse`]：循环卡住时说得出卡在哪种事件上。不能带事件内容。
    ///
    /// 示例：`Event::Input(_)` -> `&"Input"`。
    fn event_name(&self, _event: &E) -> &'static &'static str {
        &"event"
    }
}

/// 自己负责渲染的应用（[`Runtime::run`] / [`Runtime::step`] 使用）。
pub trait App<E>: Handler<E> {
    /// 渲染一帧：读取已准备好的状态。不能阻塞，也不要在这里加载数据或做重计算。
    fn render(&mut self, ctx: &mut Ctx<'_, E>);
}

/// 唤醒钩子：每次投递事件后调用（例如 egui 的 `request_repaint`）。
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// 事件发送端：可克隆、可跨线程。
pub struct Sender<E> {
    tx: mpsc::Sender<E>,
    waker: Option<Waker>,
}

impl<E> Clone for Sender<E> {
    fn clone(&self) -> Self {
        Self {
            tx: self.tx.clone(),
            waker: self.waker.clone(),
        }
    }
}

/// 循环已结束，事件无法投递。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closed;

impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("event loop closed")
    }
}

impl std::error::Error for Closed {}

impl<E> Sender<E> {
    /// 投递一个事件。
    pub fn send(&self, event: E) -> Result<(), Closed> {
        self.tx.send(event).map_err(|_| Closed)?;
        if let Some(waker) = &self.waker {
            waker();
        }
        Ok(())
    }

    /// 为高频信号创建合并器：未被处理前重复触发只投递一次。
    pub fn coalescer(&self, make: impl Fn() -> E + Send + Sync + 'static) -> Coalescer<E> {
        Coalescer {
            sender: self.clone(),
            pending: Arc::new(AtomicBool::new(false)),
            make: Arc::new(make),
        }
    }
}

/// 高频信号合并器（例如 PTY 输出通知）。
///
/// 生产者调用 [`Coalescer::trigger`]；处理该事件时调用 [`Coalescer::reset`]，之后的触发才会再次投递。
pub struct Coalescer<E> {
    sender: Sender<E>,
    pending: Arc<AtomicBool>,
    make: Arc<dyn Fn() -> E + Send + Sync>,
}

impl<E> Clone for Coalescer<E> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
            pending: self.pending.clone(),
            make: self.make.clone(),
        }
    }
}

impl<E> Coalescer<E> {
    /// 触发；已有未处理的事件时不重复投递。返回是否真的投递了。
    pub fn trigger(&self) -> bool {
        if self.pending.swap(true, AtomicOrdering::AcqRel) {
            return false;
        }
        if self.sender.send((self.make)()).is_err() {
            self.pending.store(false, AtomicOrdering::Release);
            return false;
        }
        true
    }

    /// 在处理该事件时调用（应在读取最新数据之前调用，避免漏掉之后的触发）。
    pub fn reset(&self) {
        self.pending.store(false, AtomicOrdering::Release);
    }
}

/// 处理函数与渲染函数可用的上下文。
pub struct Ctx<'a, E> {
    sender: &'a Sender<E>,
    timers: &'a mut Timers<E>,
    wake: &'a mut Option<Instant>,
    render_requested: &'a mut bool,
    frame_skipped: bool,
    quit: &'a mut bool,
    now: Instant,
}

impl<E> Ctx<'_, E> {
    /// 请求渲染；一批内多次请求只渲染一次，并受 fps 上限约束。
    pub fn mark_render_dirty(&mut self) {
        *self.render_requested = true;
    }

    /// 在 [`App::render`] 里调用：这次检查后发现没有可画的内容，没有产生画面。
    ///
    /// 被跳过的渲染不占用帧时间片——紧接着到来的真实变化不必再等一个帧间隔。
    /// 适用于"可能有变化"的渲染请求（例如终端输出通知，实际 damage 为空）。
    pub fn skip_frame(&mut self) {
        self.frame_skipped = true;
    }

    /// 发送端（交给异步任务，完成后投递结果事件）。
    pub fn sender(&self) -> Sender<E> {
        self.sender.clone()
    }

    /// 在 `delay` 之后投递事件。
    pub fn schedule_after(&mut self, delay: Duration, event: E) {
        self.timers.push(self.now + delay, event);
    }

    /// 在指定时刻投递事件。
    pub fn schedule_at(&mut self, at: Instant, event: E) {
        self.timers.push(at, event);
    }

    /// 最迟在 `at` 唤醒循环跑一批（不带事件）。
    ///
    /// 多次调用只保留最早的时刻，不会堆积；适合"每批重新计算下一个截止时间"。
    /// 到点后 [`Handler::batch_start`] 负责把到期的工作转成事件。
    pub fn wake_at(&mut self, at: Instant) {
        merge_wake(self.wake, at);
    }

    /// 最迟在 `delay` 之后唤醒循环，见 [`Ctx::wake_at`]。
    pub fn wake_after(&mut self, delay: Duration) {
        merge_wake(self.wake, self.now + delay);
    }

    /// 本批开始的时刻。
    pub fn now(&self) -> Instant {
        self.now
    }

    /// 结束循环（[`Runtime::run`] 在本轮结束后返回）。
    pub fn quit(&mut self) {
        *self.quit = true;
    }
}

fn merge_wake(slot: &mut Option<Instant>, at: Instant) {
    if slot.is_none_or(|current| at < current) {
        *slot = Some(at);
    }
}

/// 统计。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// 处理的事件数（含定时器事件）。
    pub events: u64,
    /// 批次数。
    pub batches: u64,
    /// 渲染次数（外部帧模式下是 [`Runtime::end_frame`] 次数）。
    pub renders: u64,
    /// 因预算用完而提前结束的批次数。
    pub budget_breaks: u64,
    /// 因 fps 上限而推迟的渲染次数。
    pub deferred_renders: u64,
    /// render 里调用 [`Ctx::skip_frame`]、没有产生画面的次数（不占帧时间片）。
    pub skipped_renders: u64,
    /// 外部帧模式下，为等帧时间而在 `begin_frame` 里等待的次数（等待期间仍消费事件）。
    pub frame_waits: u64,
    /// [`Handler`] 回调（`handle` / `batch_start` / `batch_end`）单次耗时超过
    /// [`SLOW_HANDLER_CALL`] 的次数。不为 0 说明有处理函数在阻塞循环，见 [`Handler`] 的规则。
    pub slow_handler_calls: u64,
    /// [`Handler`] 回调单次耗时的最大值。
    pub longest_handler_call: Duration,
}

/// 慢处理阈值：[`Handler`] 回调单次超过它就计入 [`Stats::slow_handler_calls`]。
///
/// 取 60Hz 的一帧：处理函数卡这么久，就已经能让输入和渲染掉帧。
pub const SLOW_HANDLER_CALL: Duration = Duration::from_millis(16);

impl Stats {
    /// 记录一次 [`Handler`] 回调：`start` 为开始时刻，返回结束时刻，供调用方当作"现在"复用，
    /// 这样计时不额外读时钟。
    fn record_handler_call(&mut self, start: Instant) -> Instant {
        let end = Instant::now();
        let took = end.saturating_duration_since(start);
        if took > SLOW_HANDLER_CALL {
            self.slow_handler_calls += 1;
        }
        if took > self.longest_handler_call {
            self.longest_handler_call = took;
        }
        end
    }
}

/// 一次 [`Runtime::step`] 的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// 本批处理的事件数。
    pub handled: usize,
    /// 本次是否渲染。
    pub rendered: bool,
    /// 队列里还有没处理的事件（预算用完）。
    pub more_pending: bool,
    /// 外部驱动时，最迟何时需要再调用一次 `step`（`None` 表示等事件即可）。
    pub next_wakeup: Option<Duration>,
    /// 应用请求了退出。
    pub quit: bool,
}

/// 一次 [`Runtime::begin_frame`] 的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameStep {
    /// 本帧前处理的事件数。
    pub handled: usize,
    /// 为了等帧时间而等待了多久（等待期间仍在消费事件）。
    pub waited: Duration,
    /// 队列里还有没处理的事件（预算用完）；[`Runtime::end_frame`] 会据此安排尽快再来一帧。
    pub more_pending: bool,
    /// 应用请求了退出。
    pub quit: bool,
}

/// 事件循环。
pub struct Runtime<E> {
    config: Config,
    rx: Queue<E>,
    sender: Sender<E>,
    timers: Timers<E>,
    wake: Option<Instant>,
    render_dirty: bool,
    last_render: Option<Instant>,
    frame_more_pending: bool,
    /// 外部帧模式：begin_frame 返回（开始绘制）的时刻，end_frame 用它作为帧时间。
    frame_began: Option<Instant>,
    stats: Stats,
    quit: bool,
    /// 正在做的事：回调、绘制；等事件时空闲。
    pulse: Arc<Pulse>,
}

impl<E> Runtime<E> {
    /// 创建循环。
    pub fn new(config: Config) -> Self {
        Self::build(config, None)
    }

    /// 创建循环，并在每次投递事件后调用 `waker`（外部框架驱动时用于唤醒）。
    pub fn with_waker(config: Config, waker: impl Fn() + Send + Sync + 'static) -> Self {
        Self::build(config, Some(Arc::new(waker)))
    }

    fn build(config: Config, waker: Option<Waker>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            config,
            rx: Queue { rx, peeked: None },
            sender: Sender { tx, waker },
            timers: Timers::default(),
            wake: None,
            render_dirty: false,
            last_render: None,
            frame_more_pending: false,
            frame_began: None,
            stats: Stats::default(),
            quit: false,
            pulse: Arc::default(),
        }
    }

    /// 循环线程的心跳：别的线程据此看出循环卡在哪件事上、卡了多久。
    ///
    /// 示例：处理函数睡了 6 秒 -> `runtime.pulse().busy()` 的 `lasted` 是 6 秒。
    pub fn pulse(&self) -> Arc<Pulse> {
        self.pulse.clone()
    }

    /// 发送端。
    pub fn sender(&self) -> Sender<E> {
        self.sender.clone()
    }

    /// 统计。
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// 队列里是否还有没处理的事件（不消费，不改变顺序）。
    ///
    /// 适用于外部框架在一帧结束时确认"不会有事件滞留到下一次偶然唤醒"。
    pub fn has_pending_events(&mut self) -> bool {
        self.rx.has_pending()
    }

    /// 距最近的定时器或唤醒点的时间（不含"待渲染"）；`None` 表示没有。
    ///
    /// 适用于只推进状态、不绘制的场合（例如窗口隐藏时）安排唤醒：不会因为待渲染而按帧率空转。
    pub fn next_deadline(&self) -> Option<Duration> {
        let now = Instant::now();
        let timer = self.timers.next_at();
        match (timer, self.wake) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
        .map(|at| at.saturating_duration_since(now))
    }

    /// 最近一帧开始渲染的时刻（诊断与测试用）。
    pub fn last_frame_at(&self) -> Option<Instant> {
        self.last_render
    }

    /// 当前参数。
    pub fn config(&self) -> Config {
        self.config
    }

    /// 运行中修改参数（例如用户改了帧率上限）；下一轮生效。
    pub fn set_config(&mut self, config: Config) {
        self.config = config;
    }

    /// 在循环开始前安排定时器或请求首帧渲染。
    pub fn mark_render_dirty(&mut self) {
        self.render_dirty = true;
    }

    /// 最迟在 `at` 唤醒循环，见 [`Ctx::wake_at`]。
    pub fn wake_at(&mut self, at: Instant) {
        merge_wake(&mut self.wake, at);
    }

    /// 接管主循环，直到应用调用 [`Ctx::quit`]。
    pub fn run(&mut self, app: &mut impl App<E>) -> Stats {
        loop {
            let wait = self.wait_hint(Instant::now());
            let step = self.step_waiting(app, wait);
            if step.quit {
                return self.stats;
            }
        }
    }

    /// 外部驱动的一步：不阻塞，处理已排队/到期的事件，到帧时间且有请求就渲染。
    pub fn step(&mut self, app: &mut impl App<E>) -> Step {
        self.step_waiting(app, Some(Duration::ZERO))
    }

    /// 不等待、不渲染地跑一批：`batch_start`、到期定时器、在 `budget` 内消费已排队事件、
    /// `batch_end`。返回处理的事件数。适用于测试或只需推进状态的场合。
    pub fn drain(&mut self, app: &mut impl Handler<E>, budget: Duration) -> usize {
        let started = Instant::now();
        let mut handled = 0;
        let mut render_requested = false;
        let mut ctx = Ctx {
            sender: &self.sender,
            timers: &mut self.timers,
            wake: &mut self.wake,
            render_requested: &mut render_requested,
            frame_skipped: false,
            quit: &mut self.quit,
            now: started,
        };
        if ctx.wake.is_some_and(|at| at <= started) {
            *ctx.wake = None;
        }
        self.pulse.begin(&"batch_start", started);
        app.batch_start(&mut ctx);
        let mut now = self.stats.record_handler_call(started);
        while let Some(event) = ctx.timers.pop_due(started) {
            self.pulse.begin(app.event_name(&event), now);
            app.handle(event, &mut ctx);
            now = self.stats.record_handler_call(now);
            handled += 1;
        }
        while now.saturating_duration_since(started) < budget {
            match self.rx.try_recv() {
                Ok(event) => {
                    self.pulse.begin(app.event_name(&event), now);
                    app.handle(event, &mut ctx);
                    now = self.stats.record_handler_call(now);
                    handled += 1;
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        ctx.now = Instant::now();
        self.pulse.begin(&"batch_end", ctx.now);
        app.batch_end(&mut ctx);
        self.stats.record_handler_call(ctx.now);
        self.pulse.idle();
        self.render_dirty |= render_requested;
        self.stats.events += handled as u64;
        self.stats.batches += 1;
        handled
    }

    /// 外部框架即将绘制一帧（每次唤醒都必须绘制，例如 eframe 的 `update`）。
    ///
    /// - 先跑 [`Handler::batch_start`]、到期定时器和已排队事件。
    /// - 帧已到点：只消费已排队的事件，最多 `min(event_budget, 帧间隔)`，然后返回。
    /// - 帧没到点：一边等帧时间一边消费新到的事件（不 sleep），到点返回。
    ///   这样外部框架被提前唤醒（鼠标移动、框架自己的重绘请求）也不会突破 fps 上限，
    ///   等待期间到达的事件还能赶上本帧。
    ///
    /// 调用方随后绘制，并调用 [`Runtime::end_frame`]。
    pub fn begin_frame(&mut self, app: &mut impl Handler<E>) -> FrameStep {
        let started = Instant::now();
        let interval = self.config.frame_interval();
        let due_at = self
            .last_render
            .map_or(started, |last| (last + interval).max(started));
        // 帧已到点时只给积压事件一个小预算，帧没到点时一直消费到帧时间。
        let stop_at = if due_at <= started {
            let backlog = if interval.is_zero() {
                self.config.event_budget
            } else {
                self.config.event_budget.min(interval)
            };
            started + backlog
        } else {
            due_at
        };

        let mut handled = 0;
        let mut more_pending = false;
        let mut render_requested = false;
        {
            let mut ctx = Ctx {
                sender: &self.sender,
                timers: &mut self.timers,
                wake: &mut self.wake,
                render_requested: &mut render_requested,
                frame_skipped: false,
                quit: &mut self.quit,
                now: started,
            };
            if ctx.wake.is_some_and(|at| at <= started) {
                *ctx.wake = None;
            }
            self.pulse.begin(&"batch_start", started);
            app.batch_start(&mut ctx);
            // 最近一次读到的时钟：每个回调结束时读一次，下一轮直接复用。
            let mut now = self.stats.record_handler_call(started);
            loop {
                ctx.now = now;
                let timers_due = now;
                while let Some(event) = ctx.timers.pop_due(timers_due) {
                    self.pulse.begin(app.event_name(&event), now);
                    app.handle(event, &mut ctx);
                    now = self.stats.record_handler_call(now);
                    handled += 1;
                }
                if *ctx.quit {
                    break;
                }
                match self.rx.try_recv() {
                    Ok(event) => {
                        self.pulse.begin(app.event_name(&event), now);
                        app.handle(event, &mut ctx);
                        now = self.stats.record_handler_call(now);
                        handled += 1;
                        if now >= stop_at {
                            more_pending = true;
                            self.stats.budget_breaks += 1;
                            break;
                        }
                    }
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => {
                        now = Instant::now();
                        if now >= due_at {
                            break;
                        }
                        // 帧没到点：等新事件或最近定时器，代替 sleep。
                        let timer = ctx.timers.next_at().unwrap_or(due_at);
                        let until = due_at.min(timer);
                        if until <= now {
                            continue;
                        }
                        if handled == 0 {
                            self.stats.frame_waits += 1;
                        }
                        self.pulse.idle();
                        match self.rx.recv_timeout(until - now) {
                            Ok(event) => {
                                let start = Instant::now();
                                ctx.now = start;
                                self.pulse.begin(app.event_name(&event), start);
                                app.handle(event, &mut ctx);
                                now = self.stats.record_handler_call(start);
                                handled += 1;
                            }
                            Err(RecvTimeoutError::Timeout) => now = Instant::now(),
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    }
                }
            }
            ctx.now = Instant::now();
            self.pulse.begin(&"batch_end", ctx.now);
            app.batch_end(&mut ctx);
            self.stats.record_handler_call(ctx.now);
        }
        // 帧马上就要画，本批的渲染请求由这一帧满足。
        let _ = render_requested;
        self.stats.events += handled as u64;
        self.stats.batches += 1;
        self.frame_more_pending = more_pending;
        let began = Instant::now();
        self.frame_began = Some(began);
        // 调用方现在开始绘制，到 end_frame 为止。
        self.pulse.begin(&"draw", began);
        FrameStep {
            handled,
            waited: began
                .saturating_duration_since(started)
                .min(due_at.saturating_duration_since(started)),
            more_pending,
            quit: self.quit,
        }
    }

    /// 外部框架已绘制完一帧：记录帧时间，返回最迟何时需要再唤醒（`None` 表示等事件即可）。
    ///
    /// 帧时间取 `begin_frame` 返回（开始绘制）的时刻，帧间隔不包含绘制耗时。
    /// 没有对应 `begin_frame` 的调用（例如 egui 同一帧的第二遍）不移动帧时间。
    ///
    /// `render_again`：绘制过程中又请求了渲染（例如动画、绘制时状态又变了），下一帧到点再画。
    pub fn end_frame(&mut self, render_again: bool) -> Option<Duration> {
        let now = Instant::now();
        self.pulse.idle();
        if let Some(began) = self.frame_began.take() {
            self.last_render = Some(began);
            self.stats.renders += 1;
        }
        self.render_dirty = render_again;
        if std::mem::take(&mut self.frame_more_pending) {
            // 预算用完还有积压：下一帧到点就来（帧上限仍由 begin_frame 保证）。
            self.render_dirty = true;
        }
        self.wait_hint(now)
    }

    /// 距下一次必须醒来的时间：最近定时器 / 唤醒点，或（有待渲染时）下一帧；`None` 表示只等事件。
    fn wait_hint(&self, now: Instant) -> Option<Duration> {
        let timer = self.timers.next_at();
        let wake = match (timer, self.wake) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
        .map(|at| at.saturating_duration_since(now));
        let frame = self.render_dirty.then(|| self.until_next_frame(now));
        match (wake, frame) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn until_next_frame(&self, now: Instant) -> Duration {
        self.last_render
            .map(|last| (last + self.config.frame_interval()).saturating_duration_since(now))
            .unwrap_or(Duration::ZERO)
    }

    /// 一轮：最多等待 `wait`（`None` 为一直等事件），然后在预算内消费事件，必要时渲染。
    fn step_waiting(&mut self, app: &mut impl App<E>, wait: Option<Duration>) -> Step {
        // 等待第一个事件（或超时：定时器 / 唤醒点 / 帧到点）。
        let mut first = None;
        match wait {
            Some(timeout) if timeout.is_zero() => {}
            Some(timeout) => match self.rx.recv_timeout(timeout) {
                Ok(event) => first = Some(event),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
            },
            None => {
                if let Ok(event) = self.rx.recv() {
                    first = Some(event);
                }
            }
        }

        let started = Instant::now();
        let mut handled = 0;
        let more_pending;
        let mut render_requested = false;
        {
            let mut ctx = Ctx {
                sender: &self.sender,
                timers: &mut self.timers,
                wake: &mut self.wake,
                render_requested: &mut render_requested,
                frame_skipped: false,
                quit: &mut self.quit,
                now: started,
            };
            if ctx.wake.is_some_and(|at| at <= started) {
                *ctx.wake = None;
            }
            self.pulse.begin(&"batch_start", started);
            app.batch_start(&mut ctx);
            // 最近一次读到的时钟：每个回调结束时读一次，下一轮直接复用。
            let mut now = self.stats.record_handler_call(started);
            // 先处理到期的定时器。
            while let Some(event) = ctx.timers.pop_due(started) {
                self.pulse.begin(app.event_name(&event), now);
                app.handle(event, &mut ctx);
                now = self.stats.record_handler_call(now);
                handled += 1;
            }
            if let Some(event) = first {
                self.pulse.begin(app.event_name(&event), now);
                app.handle(event, &mut ctx);
                now = self.stats.record_handler_call(now);
                handled += 1;
            }
            // 预算内尽量消费；停止条件：队列空了、预算用完，或已有待渲染且帧到点。
            // 最后一条保证事件洪流里也按内部帧率出帧，预算只约束"没有渲染需要时"连续处理多久。
            let budget_end = started + self.config.event_budget;
            let frame_due_at = self
                .last_render
                .map(|last| last + self.config.frame_interval());
            loop {
                if now >= budget_end {
                    more_pending = true;
                    self.stats.budget_breaks += 1;
                    break;
                }
                // 不限帧率时一批结束才渲染；有上限时帧到点就先去渲染。
                if self.config.max_frame_rate > 0
                    && (self.render_dirty || *ctx.render_requested)
                    && frame_due_at.is_none_or(|due| now >= due)
                {
                    more_pending = true;
                    break;
                }
                match self.rx.try_recv() {
                    Ok(event) => {
                        self.pulse.begin(app.event_name(&event), now);
                        app.handle(event, &mut ctx);
                        now = self.stats.record_handler_call(now);
                        handled += 1;
                    }
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => {
                        more_pending = false;
                        break;
                    }
                }
            }
            ctx.now = Instant::now();
            self.pulse.begin(&"batch_end", ctx.now);
            app.batch_end(&mut ctx);
            self.stats.record_handler_call(ctx.now);
        }
        self.stats.events += handled as u64;
        self.stats.batches += 1;
        self.render_dirty |= render_requested;

        // 有待渲染且到了帧时间才渲染；否则推迟到下一帧。
        let now = Instant::now();
        let mut rendered = false;
        if self.render_dirty {
            if self.until_next_frame(now).is_zero() {
                self.render_dirty = false;
                let previous_render = self.last_render.replace(now);
                let mut render_again = false;
                let mut ctx = Ctx {
                    sender: &self.sender,
                    timers: &mut self.timers,
                    wake: &mut self.wake,
                    render_requested: &mut render_again,
                    frame_skipped: false,
                    quit: &mut self.quit,
                    now,
                };
                self.pulse.begin(&"draw", now);
                app.render(&mut ctx);
                let skipped = ctx.frame_skipped;
                // 渲染里再请求渲染（例如动画）：下一帧再画。
                self.render_dirty = render_again;
                if skipped {
                    // 没有产生画面：不占用帧时间片。
                    self.last_render = previous_render;
                    self.stats.skipped_renders += 1;
                } else {
                    self.stats.renders += 1;
                    rendered = true;
                }
            } else if render_requested {
                self.stats.deferred_renders += 1;
            }
        }

        self.pulse.idle();
        let next_wakeup = if more_pending {
            Some(Duration::ZERO)
        } else {
            self.wait_hint(Instant::now())
        };
        Step {
            handled,
            rendered,
            more_pending,
            next_wakeup,
            quit: self.quit,
        }
    }
}

/// 事件队列：在 `Receiver` 上多一个预取位，用于 [`Runtime::has_pending_events`]。
///
/// 预取的事件总是最先被取出，顺序不变。
struct Queue<E> {
    rx: Receiver<E>,
    peeked: Option<E>,
}

impl<E> Queue<E> {
    fn try_recv(&mut self) -> Result<E, TryRecvError> {
        match self.peeked.take() {
            Some(event) => Ok(event),
            None => self.rx.try_recv(),
        }
    }

    fn recv_timeout(&mut self, timeout: Duration) -> Result<E, RecvTimeoutError> {
        match self.peeked.take() {
            Some(event) => Ok(event),
            None => self.rx.recv_timeout(timeout),
        }
    }

    fn recv(&mut self) -> Result<E, mpsc::RecvError> {
        match self.peeked.take() {
            Some(event) => Ok(event),
            None => self.rx.recv(),
        }
    }

    fn has_pending(&mut self) -> bool {
        if self.peeked.is_none() {
            self.peeked = self.rx.try_recv().ok();
        }
        self.peeked.is_some()
    }
}

/// 定时器堆。
struct Timers<E> {
    heap: BinaryHeap<Timer<E>>,
    sequence: u64,
}

impl<E> Default for Timers<E> {
    fn default() -> Self {
        Self {
            heap: BinaryHeap::new(),
            sequence: 0,
        }
    }
}

impl<E> Timers<E> {
    fn push(&mut self, at: Instant, event: E) {
        self.sequence += 1;
        self.heap.push(Timer {
            at,
            sequence: self.sequence,
            event,
        });
    }

    fn next_at(&self) -> Option<Instant> {
        self.heap.peek().map(|timer| timer.at)
    }

    fn pop_due(&mut self, now: Instant) -> Option<E> {
        if self.heap.peek().is_some_and(|timer| timer.at <= now) {
            self.heap.pop().map(|timer| timer.event)
        } else {
            None
        }
    }
}

struct Timer<E> {
    at: Instant,
    sequence: u64,
    event: E,
}

impl<E> PartialEq for Timer<E> {
    fn eq(&self, other: &Self) -> bool {
        self.at == other.at && self.sequence == other.sequence
    }
}

impl<E> Eq for Timer<E> {}

impl<E> PartialOrd for Timer<E> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<E> Ord for Timer<E> {
    // BinaryHeap 是最大堆：反转比较，使最早到期（同刻先安排）的在堆顶。
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .at
            .cmp(&self.at)
            .then_with(|| other.sequence.cmp(&self.sequence))
    }
}

#[cfg(feature = "crossterm")]
pub mod crossterm;
#[cfg(feature = "egui")]
pub mod egui;
pub mod overlay;
pub use overlay::{OverlayId, OverlayStack};
pub mod pulse;
pub use pulse::{Busy, Pulse};
pub mod router;
pub use router::Router;

#[cfg(test)]
mod tests;
