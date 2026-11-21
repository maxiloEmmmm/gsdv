//! egui / eframe 接入（feature `egui`，egui 0.37，对应 eframe 0.37 的 `App::logic` / `App::ui`）。
//!
//! eframe 每次唤醒都会完整绘制（跳过绘制会闪屏），所以不能用 [`Runtime::run`]；
//! 这里把循环拆到 eframe 的两个回调里：
//!
//! - [`EguiFrames::logic`]（`App::logic`）：消费已排队事件，不等待。窗口隐藏时 eframe 只调这个，
//!   状态照样推进；只按定时器 / 唤醒点安排下一次唤醒，不会因"待渲染"空转。
//! - [`EguiFrames::begin_ui`]（`App::ui` 开头）：帧没到点（被输入、egui 自己的动画提前唤醒）时
//!   一边等帧时间一边消费事件，代替 sleep；multipass 的第二遍直接返回 `None`。
//! - [`EguiFrames::end_ui`]（`App::ui` 结尾）：记录帧时间，经 [`RepaintGate`] 安排下一次唤醒。
//!
//! 封装了 egui / eframe 0.37 的几条内部逻辑：
//! - 零延迟的 `request_repaint_after` 会连画两帧（`outstanding = 1`）：闸门的请求至少 1ms。
//! - 有输入的帧 egui 自己会再请求一次立即重绘：由 `begin_ui` 的帧上限兜住。
//! - `request_discard` 让同一帧调用多遍 `ui`：只在第一遍（`current_pass_index() == 0`）等帧。
//! - 跨线程重绘请求落后 2 遍以上会被 eframe 当作过期丢弃（multipass 帧前几遍里发出的请求）：
//!   eframe 每遍都先调 `logic`，这些事件在下一遍就被消费；此外每帧开始清空闸门的已排队标记，
//!   `end_ui` 发现队列里还有事件就重新请求，作为第二层保险。
//!
//! 另有 [`keep_focus`]：每帧保持焦点又不打断输入法组字（egui 0.37 每次 `request_focus`
//! 都会打断，中文输入只剩空格）。
//!
//! ```no_run
//! # use uiloop::{Config, Ctx, Handler, Runtime};
//! # enum Event { Tick }
//! # struct State;
//! # impl Handler<Event> for State { fn handle(&mut self, _: Event, _: &mut Ctx<'_, Event>) {} }
//! struct MyApp { runtime: Runtime<Event>, frames: uiloop::egui::EguiFrames, state: State }
//!
//! // 创建（拿到 egui::Context 后 attach）：
//! # fn create(ctx: &egui::Context) -> MyApp {
//! let (runtime, frames) = uiloop::egui::runtime::<Event>(Config::default());
//! frames.attach(ctx);
//! MyApp { runtime, frames, state: State }
//! # }
//!
//! // eframe::App：
//! # impl MyApp {
//! fn logic(&mut self, _ctx: &egui::Context) {
//!     self.frames.logic(&mut self.runtime, &mut self.state);
//! }
//! fn ui(&mut self, ui: &mut egui::Ui) {
//!     self.frames.begin_ui(&mut self.runtime, ui.ctx(), &mut self.state);
//!     // ……读取 self.state 绘制……
//!     self.frames.end_ui(&mut self.runtime, false);
//! }
//! # }
//! ```

use crate::{Config, FrameStep, Handler, Runtime};
use ::egui::Context;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// 闸门请求的最小延迟：避开 egui 对零延迟请求"连画两帧"。
const MIN_REPAINT_DELAY_MS: u64 = 1;

/// 创建事件循环和 egui 帧驱动：任何线程投递事件后都经 [`RepaintGate`] 唤醒 egui。
///
/// 在拿到 `egui::Context` 后调用 [`EguiFrames::attach`]；之前投递的事件只入队。
pub fn runtime<E>(config: Config) -> (Runtime<E>, EguiFrames) {
    let frames = EguiFrames {
        gate: RepaintGate::new(),
    };
    let gate = frames.gate.clone();
    let runtime = Runtime::with_waker(config, move || {
        gate.request_repaint();
    });
    (runtime, frames)
}

/// eframe 回调里驱动事件循环（见模块文档）。可克隆，克隆共享同一个闸门。
#[derive(Clone)]
pub struct EguiFrames {
    gate: RepaintGate,
}

impl EguiFrames {
    /// 设置唤醒目标；只有第一次调用生效。返回是否是这次设置的。
    pub fn attach(&self, ctx: &Context) -> bool {
        self.gate.attach(ctx)
    }

    /// 重绘闸门：交给其它只需要"唤醒 egui"的生产者（例如终端输出通知）。
    pub fn gate(&self) -> &RepaintGate {
        &self.gate
    }

    /// `App::logic`：不等待地消费已排队事件（预算取 `event_budget`），返回处理数。
    ///
    /// 窗口隐藏时 eframe 只调这个；这里只按定时器 / 唤醒点安排下一次唤醒。
    pub fn logic<E>(&self, runtime: &mut Runtime<E>, handler: &mut impl Handler<E>) -> usize {
        let handled = runtime.drain(handler, runtime.config().event_budget);
        if let Some(delay) = runtime.next_deadline() {
            self.gate.request_repaint_after(delay);
        }
        if runtime.has_pending_events() {
            // 预算用完还有积压：下一个时间片再来。
            self.gate.request_repaint();
        }
        handled
    }

    /// `App::ui` 开头：第一遍时等到帧时间片（期间继续消费事件），返回本帧前的处理情况；
    /// multipass 的后续遍返回 `None`（不等待、不消费）。
    pub fn begin_ui<E>(
        &self,
        runtime: &mut Runtime<E>,
        ctx: &Context,
        handler: &mut impl Handler<E>,
    ) -> Option<FrameStep> {
        if ctx.current_pass_index() > 0 {
            return None;
        }
        let step = runtime.begin_frame(handler);
        self.gate.frame_started(runtime.config().frame_interval());
        Some(step)
    }

    /// `App::ui` 结尾：记录帧，安排下一次唤醒。每一遍都可以调用。
    ///
    /// `render_again`：绘制过程中又需要下一帧（动画、绘制时状态又变了）。
    pub fn end_ui<E>(&self, runtime: &mut Runtime<E>, render_again: bool) {
        if let Some(delay) = runtime.end_frame(render_again) {
            self.gate.request_repaint_after(delay);
        }
        if runtime.has_pending_events() {
            // 绘制期间到达的事件：第二层保险，不依赖它们自己的唤醒请求是否被 eframe 接受。
            self.gate.request_repaint();
        }
    }
}

/// 跨线程重绘闸门：把多路唤醒合并到同一个帧时间片上。
///
/// 唤醒只是"需要再跑一次"的信号，不承载业务语义。可克隆，克隆共享状态。
#[derive(Clone)]
pub struct RepaintGate {
    inner: Arc<GateInner>,
}

struct GateInner {
    /// 原子毫秒刻度的起点。
    origin: Instant,
    ctx: OnceLock<Context>,
    /// 最近一帧开始绘制的刻度（+1，0 表示还没有帧）。
    last_frame_ms: AtomicU64,
    /// 帧间隔毫秒。
    interval_ms: AtomicU64,
    /// 已向 egui 请求、尚未到期的最早唤醒刻度；0 表示没有。
    pending_ms: AtomicU64,
}

impl Default for RepaintGate {
    fn default() -> Self {
        Self::new()
    }
}

impl RepaintGate {
    /// 创建未接入 Context 的闸门。
    pub fn new() -> Self {
        Self {
            inner: Arc::new(GateInner {
                origin: Instant::now(),
                ctx: OnceLock::new(),
                last_frame_ms: AtomicU64::new(0),
                interval_ms: AtomicU64::new(0),
                pending_ms: AtomicU64::new(0),
            }),
        }
    }

    /// 设置唤醒目标；只有第一次调用生效。
    pub fn attach(&self, ctx: &Context) -> bool {
        self.inner.ctx.set(ctx.clone()).is_ok()
    }

    /// 是否已接入 Context。
    pub fn is_attached(&self) -> bool {
        self.inner.ctx.get().is_some()
    }

    /// 一帧开始绘制：记录帧时间与帧间隔，清空已排队标记（之前的请求可能被当作过期丢弃，
    /// 本帧结束时会按需重新请求）。
    pub fn frame_started(&self, frame_interval: Duration) {
        let inner = &self.inner;
        inner
            .interval_ms
            .store(millis(frame_interval), Ordering::Release);
        inner
            .last_frame_ms
            .store(self.now_ms().saturating_add(1), Ordering::Release);
        inner.pending_ms.store(0, Ordering::Release);
    }

    /// 有新事件：在下一个帧时间片唤醒（空闲已久就是现在）。返回是否真的发出了请求。
    pub fn request_repaint(&self) -> bool {
        self.request_repaint_after(Duration::ZERO)
    }

    /// 至少 `delay` 之后、且不早于下一个帧时间片唤醒。已有更早的请求时合并。
    pub fn request_repaint_after(&self, delay: Duration) -> bool {
        let inner = &self.inner;
        let Some(ctx) = inner.ctx.get() else {
            return false;
        };
        let now = self.now_ms();
        let slot = match inner.last_frame_ms.load(Ordering::Acquire) {
            0 => 0,
            last => (last - 1).saturating_add(inner.interval_ms.load(Ordering::Acquire)),
        };
        let deadline = now
            .saturating_add(millis(delay).max(MIN_REPAINT_DELAY_MS))
            .max(slot);
        let mut current = inner.pending_ms.load(Ordering::Acquire);
        loop {
            if current != 0 && current > now && current <= deadline {
                return false;
            }
            match inner.pending_ms.compare_exchange(
                current,
                deadline,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(next) => current = next,
            }
        }
        ctx.request_repaint_after(Duration::from_millis(deadline - now));
        true
    }

    fn now_ms(&self) -> u64 {
        millis(self.inner.origin.elapsed())
    }
}

fn millis(duration: Duration) -> u64 {
    duration.as_millis().min(u128::from(u64::MAX)) as u64
}

/// 保持键盘焦点：只在控件没有焦点时才请求。
///
/// egui 0.37 起 `request_focus` 无条件调用 `Memory::interrupt_ime`，控件本来就有焦点也一样；
/// egui-winit 收到 `IMEOutput::should_interrupt_composition` 后会关开一次系统输入法。
/// 每帧 `request_focus`（终端、一直要保持焦点的输入框常这么写）就会每帧清掉正在组的
/// 拼音，中文输入法按空格选字时只剩一个空格上屏。需要"保持焦点"时用这个函数代替。
pub fn keep_focus(response: &::egui::Response) {
    if !response.has_focus() {
        response.request_focus();
    }
}

#[cfg(test)]
#[path = "egui_tests.rs"]
mod tests;
