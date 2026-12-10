use super::*;
#[derive(Debug, Clone)]
/// 全局番茄钟的非持久计时；动画时钟归前端。
pub struct PomodoroState {
    /// 当前番茄钟阶段。
    pub phase: PomodoroPhase,
    /// 当前阶段开始时间。
    pub phase_started_at: Instant,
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
    /// 为新的 app 会话创建工作阶段的计时。
    ///
    /// 适用场景：controller 构造时。示例：`new(t0)` -> Working，`phase_started_at == t0`。
    pub fn new(now: Instant) -> Self {
        Self {
            phase: PomodoroPhase::Working,
            phase_started_at: now,
        }
    }

    /// 休息结束或菜单手动触发后进入工作阶段。
    ///
    /// 适用场景：休息完成后的输入或菜单「开始工作」。示例：ReturningToWork -> Working。
    pub fn start_working(&mut self, now: Instant) {
        self.phase = PomodoroPhase::Working;
        self.phase_started_at = now;
    }

    /// 休息期间检测到输入后进入等待安静阶段。
    ///
    /// 适用场景：休息中按键。示例：Resting -> WaitingForRestQuiet。
    pub fn wait_for_rest_quiet(&mut self, now: Instant) {
        self.phase = PomodoroPhase::WaitingForRestQuiet;
        self.phase_started_at = now;
    }

    /// 开始回到工作前的短退场动画。
    ///
    /// 适用场景：ReadyToWork 时收到输入。示例：ReadyToWork -> ReturningToWork。
    pub fn start_returning_to_work(&mut self, now: Instant) {
        self.phase = PomodoroPhase::ReturningToWork;
        self.phase_started_at = now;
    }

    /// 连续安静后正式开始休息倒计时。示例：WaitingForRestQuiet -> Resting。
    pub fn start_resting(&mut self, now: Instant) {
        self.phase = PomodoroPhase::Resting;
        self.phase_started_at = now;
    }

    /// 标记休息已完成并等待用户输入。示例：Resting 到时 -> ReadyToWork。
    pub fn wait_for_work_input(&mut self, now: Instant) {
        self.phase = PomodoroPhase::ReadyToWork;
        self.phase_started_at = now;
    }
}
