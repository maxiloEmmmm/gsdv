use super::*;
/// 番茄钟的两种窗口表现，例如 TUI 工作末段提醒到期后弹出全屏休息层。
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum PomodoroOverlay {
    /// 工作末段在桌面上显示不抢焦点的预警。
    Warning,
    /// 进入休息后显示动画，TUI 对应同一实例的全屏休息提示。
    Rest,
}

/// Shared pomodoro operations for a workspace event loop.
pub trait PomodoroActions: WorkspaceHost {
    /// 计算阶段所需的窗口表现。例如越过工作预警点 -> Warning，关闭功能 -> None。
    fn desired_pomodoro_overlay(&self) -> Option<PomodoroOverlay> {
        if !self.runtime_settings.pomodoro_enabled {
            return None;
        }
        if self.pomodoro.phase != PomodoroPhase::Working {
            return Some(PomodoroOverlay::Rest);
        }
        (pomodoro_work_progress(&self.runtime_settings, self.pomodoro.phase_started_at)
            >= pomodoro_warning_progress(&self.runtime_settings))
        .then_some(PomodoroOverlay::Warning)
    }
    /// 从栈中读取当前显示的表现。例如工作区切换后仍返回同一个 Rest 实例。
    fn current_pomodoro_overlay(&self) -> Option<PomodoroOverlay> {
        match self.layer(LayerKind::Pomodoro) {
            Some(AppLayer::Pomodoro(overlay)) => Some(*overlay),
            _ => None,
        }
    }
    /// 在 drain 中根据阶段调整全局实例。例如预警到期 -> 新休息层覆盖期间打开的 TUI 菜单。
    fn sync_pomodoro_overlay(&mut self) {
        let desired = self.desired_pomodoro_overlay();
        if desired != self.current_pomodoro_overlay() {
            self.set_layer(LayerKind::Pomodoro, desired.map(AppLayer::Pomodoro));
            self.request_app_repaint();
        }
    }
}
impl<H: WorkspaceHost> PomodoroActions for H {}
