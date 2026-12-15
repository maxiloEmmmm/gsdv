//! 只在画面可见时按固定间隔推进的动画帧时钟。

use std::time::{Duration, Instant};

/// 一个可见动画的帧计数与节拍：每种节奏各持有一个，互不加速。
///
/// 适用场景：Busy 旋转（250ms）与 NMK 标题流光（100ms）。示例：interval=100ms，持续可见 1s -> 约 10 帧。
#[derive(Debug)]
pub(super) struct AnimationClock {
    /// 相邻两帧的间隔。
    interval: Duration,
    /// 当前帧号，绘制时取模选画面。
    frame: usize,
    /// 上次推进的时间；动画不可见时为空。
    last_at: Option<Instant>,
}

impl AnimationClock {
    /// 创建停表状态的时钟。
    ///
    /// 适用场景：TUI 状态初始化。示例：`new(250ms)` -> frame 0、未运行。
    pub(super) const fn new(interval: Duration) -> Self {
        Self {
            interval,
            frame: 0,
            last_at: None,
        }
    }

    /// 当前帧号。
    ///
    /// 适用场景：绘制时选旋转字形或流光相位。示例：推进 3 次 -> 3。
    pub(super) fn frame(&self) -> usize {
        self.frame
    }

    /// 可见且到期时推进一帧并返回 true；不可见时停表。
    ///
    /// 适用场景：每批事件结束。示例：刚变为可见 -> true；距上次 40ms（间隔 100ms）-> false；不可见 -> false。
    pub(super) fn advance(&mut self, visible: bool) -> bool {
        if !visible {
            self.last_at = None;
            return false;
        }
        let now = Instant::now();
        if self
            .last_at
            .is_some_and(|last| now.saturating_duration_since(last) < self.interval)
        {
            return false;
        }
        self.last_at = Some(now);
        self.frame = self.frame.wrapping_add(1);
        true
    }

    /// 下一帧的等待时间；不可见时为空。
    ///
    /// 适用场景：交给 uiloop 安排唤醒。示例：30ms 前推进、间隔 100ms -> 70ms；尚未运行 -> 0。
    pub(super) fn next_delay(&self, visible: bool) -> Option<Duration> {
        visible.then(|| {
            self.last_at.map_or(Duration::ZERO, |last| {
                self.interval.saturating_sub(last.elapsed())
            })
        })
    }
}
