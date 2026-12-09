//! 示意图动画的时钟（GUI 与终端共用）：过渡的起止、循环动效（边流动、呼吸、涟漪）的相位、下一帧唤醒时间。
//!
//! 宿主把 [`next_frame`] 的结果交给 egui `request_repaint_after` / uiloop `wake_at`；返回 `None` 时不再唤醒
//! （闲时零开销）。循环动效只在可见时推进：宿主在图不可见、面板收起、窗口失焦时传 `visible = false`。
//!
//! 示例：过渡进行中 -> `next_frame(now, Some(&tr), false, true) == Some(now + TWEEN_INTERVAL)`；
//! 没有过渡、有流动但不可见 -> `None`。

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// 过渡的帧间隔（60 fps；实际出帧受 uiloop `max_frame_rate` / 终端 `--fps` 限制）。
pub const TWEEN_INTERVAL: Duration = Duration::from_millis(16);
/// 循环动效的帧间隔（30 fps：流动 40 px/s 时每帧 1.3 px，观感连续，功耗减半）。
pub const LOOP_INTERVAL: Duration = Duration::from_millis(33);
/// 循环时间的回绕周期（毫秒）：`f32` 在这个量级的精度仍 < 1 ms；所有循环周期都应整除它或不在意回绕跳变。
pub const LOOP_WRAP_MS: f64 = 3_600_000.0;

/// 进程级循环时间（毫秒，回绕到 [`LOOP_WRAP_MS`]）：所有图共用一个原点，流动相位一致，重建场景不跳相位。
///
/// 示例：两次调用相隔 100 ms -> 差约 100.0。
pub fn loop_ms(now: Instant) -> f32 {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let epoch = *EPOCH.get_or_init(|| now);
    (now.saturating_duration_since(epoch).as_secs_f64() * 1000.0 % LOOP_WRAP_MS) as f32
}

/// [`PINNED_PROGRESS`] 没有钉住时的值（`f32` 的一个 NaN 位型，[`pin_progress`] 存的进度不会是它）。
const UNPINNED: u32 = u32::MAX;

/// 进程级的动画进度钉（`f32` 位型，0..=1；[`UNPINNED`] = 按真实时间）。
static PINNED_PROGRESS: AtomicU32 = AtomicU32::new(UNPINNED);

/// 测试 / 调试：把进程里所有动画（示意图过渡、eguichart 图表动画）的进度钉在 `progress`（0..=1，按各自
/// 总时长换算）；`None` 恢复真实时间。只给调试通道用（例如 gsdv 截图命令 `anim:pin 0.5`），正常运行从不调用。
/// 循环动效（流动、呼吸）的相位不受影响。
///
/// 示例：`pin_progress(Some(0.5))` -> 总时长 800 ms 的过渡停在 400 ms；`pin_progress(Some(7.0))` -> 钉在 1.0。
pub fn pin_progress(progress: Option<f32>) {
    let bits = progress
        .filter(|p| p.is_finite())
        .map_or(UNPINNED, |p| p.clamp(0.0, 1.0).to_bits());
    PINNED_PROGRESS.store(bits, Ordering::Relaxed);
}

/// 当前钉住的进度（[`pin_progress`]）；没有钉住时为 `None`。
///
/// 示例：`pin_progress(Some(0.25))` 之后 -> `Some(0.25)`；`pin_progress(None)` 之后 -> `None`。
pub fn pinned_progress() -> Option<f32> {
    let bits = PINNED_PROGRESS.load(Ordering::Relaxed);
    (bits != UNPINNED).then(|| f32::from_bits(bits))
}

/// 一次进行中的过渡。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition {
    /// 开始时刻。
    pub start: Instant,
    /// 总时长（毫秒，[`vizshape::tween::Tween::total`]）。
    pub total_ms: f32,
}

impl Transition {
    /// 开始一次过渡。示例：`Transition::new(now, 500.0)`。
    pub fn new(start: Instant, total_ms: f32) -> Transition {
        Transition { start, total_ms }
    }

    /// 已经过的毫秒数（传给 [`vizshape::tween::Tween::frame_into`] / GPU 插值）；进度被 [`pin_progress`]
    /// 钉住时是钉住的那一刻。
    ///
    /// 示例：开始后 250 ms -> `250.0`；`total 800`、钉在 0.5 -> `400.0`。
    pub fn elapsed_ms(&self, now: Instant) -> f32 {
        if let Some(progress) = pinned_progress() {
            return progress * self.total_ms;
        }
        (now.saturating_duration_since(self.start).as_secs_f64() * 1000.0) as f32
    }

    /// 是否已结束。示例：`total 500`，开始后 600 ms -> `true`。
    pub fn done(&self, now: Instant) -> bool {
        self.elapsed_ms(now) >= self.total_ms
    }
}

/// 下一帧的唤醒时间：过渡没结束 → `now + TWEEN_INTERVAL`；否则有循环动效且可见 → `now + LOOP_INTERVAL`；
/// 否则 `None`。
///
/// 示例：`next_frame(now, None, true, false) -> None`；`next_frame(now, None, true, true) -> Some(now + 33ms)`。
pub fn next_frame(
    now: Instant,
    transition: Option<&Transition>,
    looping: bool,
    visible: bool,
) -> Option<Instant> {
    if !visible {
        return None;
    }
    if transition.is_some_and(|t| !t.done(now)) {
        return Some(now + TWEEN_INTERVAL);
    }
    looping.then(|| now + LOOP_INTERVAL)
}

#[cfg(test)]
#[path = "anim_clock_test.rs"]
mod tests;
