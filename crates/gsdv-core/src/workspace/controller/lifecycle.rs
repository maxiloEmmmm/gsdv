use super::*;

pub const WORKSPACE_RAIL_WIDTH: f32 = 152.0;

pub const COMPACT_WORKSPACE_RAIL_WIDTH: f32 = 36.0;

/// Outline 折叠后与 Agent col 相同的恢复条宽度。
pub const COLLAPSED_OUTLINE_WIDTH: f32 = 28.0;

pub const RAIL_EDGE_INSET: f32 = 2.0;

pub const BOTTOM_BAR_HEIGHT: f32 = 22.0;

pub const AGENT_THEME_RESTART_DELAY: Duration = Duration::from_millis(900);

pub const EXTRA_TOOLS_SCAN_INTERVAL: Duration = Duration::from_secs(5);

pub const WORKSPACE_STORE_SAVE_DEBOUNCE: Duration = Duration::from_millis(120);

pub const WORKSPACE_STORE_RETRY_DELAY: Duration = Duration::from_secs(2);

pub const AGENT_BUSY_AUTO_GO_INPUT: &[u8] = b"go\r";

pub const AGENT_QUICK_REPLIES: [&str; 9] = [
    "ok",
    "next",
    "go",
    "hi?",
    "showMeCode",
    "showMeFiles-Lines",
    "WDYT?",
    "markItDone",
    "markItDoneAndNext",
];

pub const MARKDOWN_OUTLINE_WIDTH_FRACTION: f32 = 0.20;

pub const MARKDOWN_OUTLINE_SCROLL_TOP_PADDING: f32 = 48.0;

pub const RECENT_MARKDOWN_LIMIT: usize = 200;

pub const MARKDOWN_DIFF_HISTORY_LIMIT: usize = 2000;

pub const MARKDOWN_NAME_SUGGESTIONS: &[&str] = &["AGENTS.md", "README.md", "PLAN.md", "TODO.md"];

pub const APP_NAME: &str = "gsdv";

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub const APP_COPYRIGHT: &str = "Copyright 2026 gsdv contributors.";

pub const APP_DESCRIPTION: &str =
    "Single-process egui workspace for Markdown projects, embedded agents, and terminal surfaces.";

pub const POMODORO_MEOW_INTERVAL: Duration = Duration::from_millis(1450);

pub const POMODORO_ANIMATION_FRAME: Duration = Duration::from_millis(33);

pub const POMODORO_RETURN_TO_WORK_DURATION: Duration = Duration::from_millis(3_000);

pub const POMODORO_RETURN_QUESTION_RAMP: Duration = Duration::from_millis(1_200);

pub const POMODORO_RETURN_QUESTION_COUNT: usize = 5;

pub const POMODORO_REST_QUIET_DURATION: Duration = Duration::from_secs(10);

pub const POMODORO_REST_QUIET_QUESTION_COUNT: usize = 5;

pub const POMODORO_PEEK_ORBIT_TEXT: &str = "差不多到时间咯";

pub const POMODORO_GRAVITY_LENS_RADIUS: f32 = 260.0;

/// AppEvent 唯一队列的发送端。

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MarkdownOutlinePanelResult {
    /// Requested scroll target from a heading click.
    pub scroll_target: Option<f32>,
    /// Whether the collapse button was clicked.
    pub collapse_outline: bool,
}

/// 记录存在的定时唤醒候选，适用于定位 UI 空转来源。
pub fn count_next_update_candidate(label: &'static str, duration: Option<Duration>) {
    if duration.is_some() {
        crate::perf_log::count(label);
    }
}

/// Shared lifecycle operations for a workspace event loop.
pub trait LifecycleActions: WorkspaceHost {
    fn current_workspace(&self) -> Option<&WorkspaceViewData> {
        self.workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.data)
    }
    fn current_workspace_mut(&mut self) -> Option<&mut WorkspaceViewData> {
        let active_index = self.active_workspace();
        self.workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.data)
    }
    /// Returns the configured lower bound between application-driven frames.
    fn max_repaint_interval(&self) -> Duration {
        max_frame_rate_interval(self.runtime_settings.max_frame_rate)
    }
    /// 请求一次完整 UI repaint，适用于可见状态已经变脏的场景。
    fn request_app_repaint(&mut self) {
        crate::perf_log::count("app.request_repaint");
        self.mark_render_dirty();
    }
    /// 通过无参 FPS 闸门请求一次 egui 唤醒。
    fn request_repaint(&self) {
        crate::perf_log::count("app.request_repaint_gate");
        let Some(ctx) = self.app_repaint_ctx.as_ref() else {
            crate::perf_log::count("app.request_repaint_no_ctx");
            return;
        };
        self.wake(ctx).request_repaint();
    }
    /// 标记完整 UI frame 已变脏，并调度下一次允许的 repaint。
    fn mark_render_dirty(&mut self) {
        crate::perf_log::count("app.mark_render_dirty");
        self.render_dirty = true;
        if !self.rendering_frame {
            self.schedule_dirty_render();
        }
    }
    /// 唤醒 UI，让 FPS 闸门决定具体 repaint 时间。
    fn schedule_dirty_render(&self) {
        crate::perf_log::count("app.schedule_dirty_render");
        self.request_repaint();
    }
    /// 最近一个业务截止时间（store debounce、watchdog、toast、番茄钟等）。
    ///
    /// GUI 与 TUI 共用：到点后由 `enqueue_update_events` 把到期项转成 AppEvent。
    fn next_update_delay(&self) -> Option<Duration> {
        let workspace_store = self.next_workspace_store_save_delay();
        count_next_update_candidate("app.next_update.workspace_store", workspace_store);
        let mut next = workspace_store;
        let busy_watchdog = self.next_agent_busy_watchdog_delay();
        count_next_update_candidate("app.next_update.busy_watchdog", busy_watchdog);
        next = min_optional_duration(next, busy_watchdog);
        let theme_restart = self.next_pending_agent_theme_restart_delay();
        count_next_update_candidate("app.next_update.theme_restart", theme_restart);
        next = min_optional_duration(next, theme_restart);
        let live_panel = self.next_live_panel_tick_delay();
        count_next_update_candidate("app.next_update.live_panel", live_panel);
        next = min_optional_duration(next, live_panel);
        let toast = self.next_toast_expiration_delay();
        count_next_update_candidate("app.next_update.toast", toast);
        next = min_optional_duration(next, toast);
        let pomodoro_state = self.next_pomodoro_state_delay();
        count_next_update_candidate("app.next_update.pomodoro_state", pomodoro_state);
        next = min_optional_duration(next, pomodoro_state);
        let pomodoro = self.next_pomodoro_delay();
        count_next_update_candidate("app.next_update.pomodoro", pomodoro);
        next = min_optional_duration(next, pomodoro);
        let extra_tools = self.next_extra_tools_delay();
        count_next_update_candidate("app.next_update.extra_tools", extra_tools);
        min_optional_duration(next, extra_tools)
    }
    /// 判断番茄钟状态机是否需要进入事件队列。
    fn pomodoro_state_event_due(&self) -> bool {
        self.desired_pomodoro_overlay() != self.current_pomodoro_overlay()
            || self
                .next_pomodoro_state_delay()
                .is_some_and(|delay| delay.is_zero())
    }
    /// 返回番茄钟状态机的最近截止时间，不包含纯动画帧。
    fn next_pomodoro_state_delay(&self) -> Option<Duration> {
        if !self.runtime_settings.pomodoro_enabled {
            return None;
        }
        let now = Instant::now();
        let elapsed = now.duration_since(self.pomodoro.phase_started_at);
        match self.pomodoro.phase {
            PomodoroPhase::Working => {
                Some(pomodoro_work_duration(&self.runtime_settings).saturating_sub(elapsed))
            }
            PomodoroPhase::WaitingForRestQuiet => {
                Some(POMODORO_REST_QUIET_DURATION.saturating_sub(elapsed))
            }
            PomodoroPhase::Resting => {
                Some(pomodoro_rest_duration(&self.runtime_settings).saturating_sub(elapsed))
            }
            PomodoroPhase::ReadyToWork => None,
            PomodoroPhase::ReturningToWork => {
                Some(POMODORO_RETURN_TO_WORK_DURATION.saturating_sub(elapsed))
            }
        }
    }
    /// 返回番茄钟计时器或动画需要的最近唤醒时间。
    fn next_pomodoro_delay(&self) -> Option<Duration> {
        if !self.runtime_settings.pomodoro_enabled {
            return None;
        }
        let now = Instant::now();
        match self.pomodoro.phase {
            PomodoroPhase::Working => {
                let total = pomodoro_work_duration(&self.runtime_settings);
                let elapsed = now.duration_since(self.pomodoro.phase_started_at);
                let peek_at = total.mul_f32(pomodoro_warning_progress(&self.runtime_settings));
                if elapsed >= peek_at {
                    Some(POMODORO_ANIMATION_FRAME)
                } else {
                    Some(peek_at.saturating_sub(elapsed))
                }
            }
            PomodoroPhase::WaitingForRestQuiet
            | PomodoroPhase::Resting
            | PomodoroPhase::ReadyToWork
            | PomodoroPhase::ReturningToWork => Some(POMODORO_ANIMATION_FRAME),
        }
    }
    /// 返回 Busy Agent 无输出自动继续的最近唤醒时间。
    fn next_agent_busy_watchdog_delay(&self) -> Option<Duration> {
        let now = Instant::now();
        let delay = agent_busy_auto_go_delay(&self.runtime_settings);
        self.workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .enumerate()
            .flat_map(|(index, workspace)| {
                agent_slots_for_workspace(workspace)
                    .into_iter()
                    .filter_map(move |slot| {
                        if self.agent_slot_activity(index, &slot) != WorkspaceActivity::Busy {
                            return None;
                        }
                        self.workspace
                            .slots
                            .get(index)
                            .map(|slot| &slot.busy_watchdogs)
                            .and_then(|states| states.get(&slot))
                            .and_then(|state| state.next_due_delay(now, delay))
                    })
            })
            .min()
    }
    /// 返回 workspace store writer 的最近合并保存时间。
    fn next_workspace_store_save_delay(&self) -> Option<Duration> {
        self.workspace.workspace_store_dirty_at.map(|dirty_at| {
            let save_at = dirty_at + WORKSPACE_STORE_SAVE_DEBOUNCE;
            save_at
                .max(self.workspace_store_retry_at.unwrap_or(save_at))
                .saturating_duration_since(Instant::now())
        })
    }
    /// 返回主题变化触发的 Agent 延迟重启最近时间。
    fn next_pending_agent_theme_restart_delay(&self) -> Option<Duration> {
        let now = Instant::now();
        self.workspace
            .slots
            .iter()
            .map(|slot| &slot.theme_restart_at)
            .filter_map(|pending| pending.map(|deadline| deadline.saturating_duration_since(now)))
            .min()
    }
    /// 安排最早提示的过期唤醒，例如两条提示剩余 1 秒、3 秒时返回 1 秒。
    fn next_toast_expiration_delay(&self) -> Option<Duration> {
        // 每个 Toast 的寿命相同，按打开顺序遍历时首项即最早到期。
        let (_, first) = self.toasts().next()?;
        Some(notifications::TOAST_LIFETIME.saturating_sub(first.created_at.elapsed()))
    }
    /// 查找活动工作区的终端抽屉，例如切换到无抽屉的工作区 -> false。
    fn workspace_terminal_drawer_is_open(&self) -> bool {
        self.layer(LayerKind::Terminal).is_some()
    }
    /// 查找活动工作区的 Helix 抽屉，例如打开 diff 的文件 -> true。
    fn helix_drawer_is_open(&self) -> bool {
        self.layer(LayerKind::Helix).is_some()
    }
}
impl<H: WorkspaceHost> LifecycleActions for H {}
