//! 限帧：把多路变化合并到固定 FPS 节拍上。

use std::time::{Duration, Instant};

/// 空闲时的输入轮询间隔。
pub const IDLE_POLL_INTERVAL: Duration = Duration::from_millis(20);

/// 帧节拍器。
///
/// 适用场景：主循环里决定何时拉取子终端更新、何时绘制。示例：`FramePacer::new(30)`。
#[derive(Debug, Clone)]
pub struct FramePacer {
    interval: Duration,
    last_frame: Option<Instant>,
}

impl FramePacer {
    /// 以每秒 `fps` 帧为上限创建节拍器。
    pub fn new(fps: u16) -> Self {
        Self {
            interval: Duration::from_secs_f64(1.0 / f64::from(fps.max(1))),
            last_frame: None,
        }
    }

    /// 帧间隔。
    pub fn interval(&self) -> Duration {
        self.interval
    }

    /// 本帧是否允许输出。
    pub fn frame_due(&self) -> bool {
        self.last_frame
            .is_none_or(|last| last.elapsed() >= self.interval)
    }

    /// 距下一帧的剩余时间。
    pub fn until_next_frame(&self) -> Duration {
        self.last_frame
            .map(|last| self.interval.saturating_sub(last.elapsed()))
            .unwrap_or(Duration::ZERO)
    }

    /// 记录一帧已输出。
    pub fn mark_presented(&mut self) {
        self.last_frame = Some(Instant::now());
    }

    /// 输入轮询超时：有待画内容时等到下一帧；没有时在下一帧到期时醒来拉取更新，到期后退回空闲轮询。
    pub fn poll_timeout(&self, dirty: bool) -> Duration {
        poll_timeout(dirty, self.until_next_frame())
    }
}

/// [`FramePacer::poll_timeout`] 的纯函数版本。
///
/// 示例：不 dirty、距下一帧 5ms -> 5ms；不 dirty、已到期 -> 空闲间隔（不能忙等）。
pub fn poll_timeout(dirty: bool, until_next_frame: Duration) -> Duration {
    if dirty || !until_next_frame.is_zero() {
        until_next_frame.min(IDLE_POLL_INTERVAL)
    } else {
        IDLE_POLL_INTERVAL
    }
}

#[cfg(test)]
#[path = "pacing_test.rs"]
mod tests;
