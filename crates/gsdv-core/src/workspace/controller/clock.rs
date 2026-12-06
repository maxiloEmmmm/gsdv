use super::*;
#[derive(Debug, Clone)]
/// 全局番茄钟的非持久计时和动画状态。
pub struct PomodoroState {
    /// 当前番茄钟阶段。
    pub phase: PomodoroPhase,
    /// 当前阶段开始时间。
    pub phase_started_at: Instant,

    /// 上次动画时间，用于按真实帧间隔移动。
    pub last_animation_at: Instant,
    /// 冷静期问号动画的起始时间。
    pub rest_quiet_animation_started_at: Instant,

    /// 下一次飘出提示文本的时间。
    pub next_meow_at: Instant,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// 当前窗口会话里的番茄钟生命周期。
pub enum PomodoroPhase {
    /// 工作计时正在进行。
    Working,
    /// 休息前仍有输入，等待用户连续安静。
    WaitingForRestQuiet,
    /// 休息计时正在进行，哈基米可以移动。
    Resting,
    /// 休息完成，哈基米等待任意输入后退场。
    ReadyToWork,
    /// 已看到用户输入，哈基米播放短退场动画。
    ReturningToWork,
}

impl PomodoroState {
    /// 连续安静后正式开始休息倒计时。
    pub fn start_resting(&mut self, now: Instant) {
        self.phase = PomodoroPhase::Resting;
        self.phase_started_at = now;
        self.last_animation_at = now;
        self.rest_quiet_animation_started_at = now;
        self.next_meow_at = now;
    }

    /// 标记休息已完成并等待用户输入。
    pub fn wait_for_work_input(&mut self, now: Instant) {
        self.phase = PomodoroPhase::ReadyToWork;
        self.phase_started_at = now;
        self.last_animation_at = now;
        self.rest_quiet_animation_started_at = now;
    }
}

/// Native animation state exposes the phase clock to the workspace controller.
pub trait PomodoroClock: std::ops::DerefMut<Target = PomodoroState> {
    fn start_working(&mut self, now: Instant);
    fn start_returning_to_work(&mut self, now: Instant);
    fn wait_for_rest_quiet(&mut self, now: Instant);
}
