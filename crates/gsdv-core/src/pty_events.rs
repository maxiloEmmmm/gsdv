//! Fan out PTY events to the terminal session, its subscribers and the visible frontend.
use alacritty_terminal::event::{Event as PtyEvent, EventListener};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{mpsc::UnboundedSender, watch};

const TERMINAL_WAKEUP_FORWARD_INTERVAL: Duration = Duration::from_millis(100);
const TERMINAL_REPAINT_FORWARD_INTERVAL: Duration = Duration::from_millis(200);
const TERMINAL_TITLE_FORWARD_INTERVAL: Duration = Duration::from_millis(500);

/// 将 alacritty 终端事件轻量转发到 UI 线程。
#[derive(Clone)]
pub struct TerminalEventProxy {
    /// 终端唯一 id，用于多终端路由。
    id: u64,
    /// 终端内部事件通道，只能由 terminal runtime 独立消费。
    tx: UnboundedSender<(u64, PtyEvent)>,
    /// Wake the attached frontend after a visible terminal changes.
    wake: Arc<dyn Fn() + Send + Sync>,
    /// 当前终端是否允许 PTY 输出唤醒 repaint。
    ///
    /// repaint 只是唤醒 app update；状态变化由 terminal runtime 投 AppEvent。
    repaint_enabled: Arc<AtomicBool>,
    /// 独立于桌面 UI 节流的 Web terminal 输出变化信号。
    remote_output_tx: watch::Sender<u64>,
    /// 本机字符界面直接消费的 terminal 输出变化信号。
    tui_output_tx: watch::Sender<u64>,
    /// 高频 PTY 通知节流的毫秒起点。
    throttle_origin: Instant,
    /// 下一次允许转发 Wakeup 的毫秒刻度。
    next_wakeup_forward_ms: Arc<AtomicU64>,
    /// 下一次允许转发 repaint-only 事件的毫秒刻度。
    next_repaint_forward_ms: Arc<AtomicU64>,
    /// 下一次允许转发 title 状态事件的毫秒刻度。
    next_title_forward_ms: Arc<AtomicU64>,
    /// NMK consumes native OSC titles as turn state.
    preserve_titles: bool,
}

impl EventListener for TerminalEventProxy {
    fn send_event(&self, event: PtyEvent) {
        if matches!(event, PtyEvent::Wakeup) {
            crate::perf_log::count("terminal.proxy.wakeup");
            if self.tui_output_tx.receiver_count() > 0 {
                self.tui_output_tx
                    .send_modify(|sequence| *sequence = sequence.wrapping_add(1));
            }
            if self.remote_output_tx.receiver_count() > 0 {
                // Web terminal 自己在 WebSocket 层合帧；没有具体 Agent 订阅时
                // receiver_count 为零，不能为未使用的 Web 功能制造任何工作。
                self.remote_output_tx
                    .send_modify(|sequence| *sequence = sequence.wrapping_add(1));
            }
            if !self.forward_due(
                &self.next_wakeup_forward_ms,
                TERMINAL_WAKEUP_FORWARD_INTERVAL,
            ) {
                crate::perf_log::count("terminal.proxy.wakeup_coalesced");
                return;
            }
            // 触发条件：PTY 读线程解析到新的终端内容。
            // 不能只 repaint：watchdog 需要看到输出事件本身。
            // 防止后台 Agent 正常输出时被误判为卡死。
            let _ = self.tx.send((self.id, event));
            if self.repaint_enabled.load(Ordering::Relaxed) {
                (self.wake)();
            }
            return;
        }
        if matches!(
            event,
            PtyEvent::MouseCursorDirty | PtyEvent::CursorBlinkingChange
        ) {
            crate::perf_log::count("terminal.proxy.repaint_only");
            if !self.forward_due(
                &self.next_repaint_forward_ms,
                TERMINAL_REPAINT_FORWARD_INTERVAL,
            ) {
                crate::perf_log::count("terminal.proxy.repaint_only_coalesced");
                return;
            }
            let _ = self.tx.send((self.id, event));
            if self.repaint_enabled.load(Ordering::Relaxed) {
                (self.wake)();
            }
            return;
        }
        if matches!(event, PtyEvent::Title(_) | PtyEvent::ResetTitle) {
            crate::perf_log::count("terminal.proxy.title");
            // A fast turn may complete within one title interval. Dropping its final
            // Ready would leave a background NMK node permanently busy.
            if !self.preserve_titles
                && !self.forward_due(&self.next_title_forward_ms, TERMINAL_TITLE_FORWARD_INTERVAL)
            {
                crate::perf_log::count("terminal.proxy.title_coalesced");
                return;
            }
            let _ = self.tx.send((self.id, event));
            if self.repaint_enabled.load(Ordering::Relaxed) {
                (self.wake)();
            }
            return;
        }
        crate::perf_log::count("terminal.proxy.other");
        let _ = self.tx.send((self.id, event));
        if self.repaint_enabled.load(Ordering::Relaxed) {
            (self.wake)();
        }
    }
}

impl TerminalEventProxy {
    /// Connect one PTY to its output subscribers, e.g. wake the desktop after a visible cursor moves.
    pub fn new(
        id: u64,
        tx: UnboundedSender<(u64, PtyEvent)>,
        wake: Arc<dyn Fn() + Send + Sync>,
        repaint_enabled: Arc<AtomicBool>,
        remote_output_tx: watch::Sender<u64>,
        tui_output_tx: watch::Sender<u64>,
        preserve_titles: bool,
    ) -> Self {
        let throttle_origin = Instant::now();
        Self {
            id,
            tx,
            wake,
            repaint_enabled,
            remote_output_tx,
            tui_output_tx,
            throttle_origin,
            next_wakeup_forward_ms: Arc::new(AtomicU64::new(0)),
            next_repaint_forward_ms: Arc::new(AtomicU64::new(0)),
            next_title_forward_ms: Arc::new(AtomicU64::new(0)),
            preserve_titles,
        }
    }

    /// 判断高频 PTY 通知是否到达转发时间片。
    fn forward_due(&self, next_forward_ms: &AtomicU64, interval: Duration) -> bool {
        let now_ms = terminal_elapsed_millis(self.throttle_origin);
        let current = next_forward_ms.load(Ordering::Acquire);
        if current > now_ms {
            return false;
        }
        next_forward_ms.store(
            now_ms.saturating_add(terminal_duration_millis(interval)),
            Ordering::Release,
        );
        true
    }
}

/// 计算 terminal 节流起点到现在经过的毫秒数。
fn terminal_elapsed_millis(origin: Instant) -> u64 {
    origin.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

/// 将 terminal 节流间隔转成至少 1ms 的毫秒数。
fn terminal_duration_millis(duration: Duration) -> u64 {
    (duration.as_millis().min(u128::from(u64::MAX)) as u64).max(1)
}
