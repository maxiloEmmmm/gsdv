//! uiloop：与 UI 框架无关的单线程状态事件循环。
//!
//! 模型：
//! - **状态单线程**：应用状态只在循环线程里读写，没有锁、没有竞争。
//! - **一切变化都是事件**：异步任务、后台线程、键盘鼠标监听、PTY 输出……都只通过
//!   [`Sender`] 投递事件，从不直接修改状态。
//! - **处理函数只改状态**：[`App::handle`] 里只能修改内存状态、派发异步工作、
//!   请求渲染或安排定时器；不能阻塞、不能等待结果——结果回来时是新的事件。
//! - **渲染由处理函数决定**：需要更新画面时调用 [`Ctx::mark_render_dirty`]；
//!   一批里请求再多次也只合并成一次。
//! - **fps 上限**：有待渲染时，距上一帧满一个帧间隔才渲染；没到点就继续处理事件，
//!   等待超时设成"到下一帧的剩余时间"。疯狂"事件 + 渲染请求"也最多每秒 fps 次渲染。
//!
//! 每轮：
//! ```text
//! 等待：事件 / 最近定时器到点 / （有待渲染时）下一帧到点
//! 在预算内（默认 200ms）消费事件，队列空了或预算用完就停
//! 有待渲染且到了帧时间：render 一次
//! ```
//!
//! 两种用法：
//! - [`Runtime::run`]：接管主循环（crossterm/TUI 等）。
//! - [`Runtime::step`]：由外部框架驱动（egui 等），每次 update 调一次，
//!   按返回的 [`Step::next_wakeup`] 安排下一次唤醒。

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

/// 应用：持有全部状态，只在循环线程里被访问。
pub trait App<E> {
    /// 处理一个事件：只能修改状态、派发异步工作、请求渲染、安排定时器。
    fn handle(&mut self, event: E, ctx: &mut Ctx<'_, E>);

    /// 渲染一帧：读取已准备好的状态。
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
    render_requested: &'a mut bool,
    quit: &'a mut bool,
    now: Instant,
}

impl<E> Ctx<'_, E> {
    /// 请求渲染；一批内多次请求只渲染一次，并受 fps 上限约束。
    pub fn mark_render_dirty(&mut self) {
        *self.render_requested = true;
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

    /// 本批开始的时刻。
    pub fn now(&self) -> Instant {
        self.now
    }

    /// 结束循环（[`Runtime::run`] 在本轮结束后返回）。
    pub fn quit(&mut self) {
        *self.quit = true;
    }
}

/// 统计。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// 处理的事件数（含定时器事件）。
    pub events: u64,
    /// 批次数。
    pub batches: u64,
    /// 渲染次数。
    pub renders: u64,
    /// 因预算用完而提前结束的批次数。
    pub budget_breaks: u64,
    /// 因 fps 上限而推迟的渲染次数。
    pub deferred_renders: u64,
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

/// 事件循环。
pub struct Runtime<E> {
    config: Config,
    rx: Receiver<E>,
    sender: Sender<E>,
    timers: Timers<E>,
    render_dirty: bool,
    last_render: Option<Instant>,
    stats: Stats,
    quit: bool,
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
            rx,
            sender: Sender { tx, waker },
            timers: Timers::default(),
            render_dirty: false,
            last_render: None,
            stats: Stats::default(),
            quit: false,
        }
    }

    /// 发送端。
    pub fn sender(&self) -> Sender<E> {
        self.sender.clone()
    }

    /// 统计。
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// 在循环开始前安排定时器或请求首帧渲染。
    pub fn mark_render_dirty(&mut self) {
        self.render_dirty = true;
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

    /// 距下一次必须醒来的时间：最近定时器，或（有待渲染时）下一帧；`None` 表示只等事件。
    fn wait_hint(&self, now: Instant) -> Option<Duration> {
        let timer = self
            .timers
            .next_at()
            .map(|at| at.saturating_duration_since(now));
        let frame = self.render_dirty.then(|| self.until_next_frame(now));
        match (timer, frame) {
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
        // 等待第一个事件（或超时：定时器 / 帧到点）。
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
                render_requested: &mut render_requested,
                quit: &mut self.quit,
                now: started,
            };
            // 先处理到期的定时器。
            while let Some(event) = ctx.timers.pop_due(started) {
                app.handle(event, &mut ctx);
                handled += 1;
            }
            if let Some(event) = first {
                app.handle(event, &mut ctx);
                handled += 1;
            }
            // 预算内尽量消费；停止条件：队列空了、预算用完，或已有待渲染且帧到点。
            // 最后一条保证事件洪流里也按内部帧率出帧，预算只约束"没有渲染需要时"连续处理多久。
            let budget_end = started + self.config.event_budget;
            let frame_due_at = self
                .last_render
                .map(|last| last + self.config.frame_interval());
            loop {
                let now = Instant::now();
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
                        app.handle(event, &mut ctx);
                        handled += 1;
                    }
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => {
                        more_pending = false;
                        break;
                    }
                }
            }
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
                self.last_render = Some(now);
                let mut render_again = false;
                let mut ctx = Ctx {
                    sender: &self.sender,
                    timers: &mut self.timers,
                    render_requested: &mut render_again,
                    quit: &mut self.quit,
                    now,
                };
                app.render(&mut ctx);
                // 渲染里再请求渲染（例如动画）：下一帧再画。
                self.render_dirty = render_again;
                self.stats.renders += 1;
                rendered = true;
            } else if render_requested {
                self.stats.deferred_renders += 1;
            }
        }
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

#[cfg(test)]
mod tests;
