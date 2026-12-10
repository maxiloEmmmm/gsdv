//! AppEvent 唯一队列和事件处理。
//!
//! 本模块是 UI 状态变更的核心通道：只能 drain `AppEvent`、修改内存
//! 中的渲染状态，或者派发后台任务；不能在这里做阻塞 IO 或长计算。

use super::*;

impl WorkspaceApp {
    /// 把本帧到期信号转换成 AppEvent，避免 update 分散消费多路状态。
    ///
    /// 这里只允许做轻量到期判断和事件入队。
    /// 不能在这里直接改业务状态，也不能 drain 子系统队列。
    pub(super) fn enqueue_update_events(&self) {
        if self.ctl.has_pending_settings_side_effects() {
            self.queue_frontend_event(AppEvent::Workspace(
                WorkspaceEvent::ProcessPendingSettingsSideEffects,
            ));
        }
        if self
            .ctl
            .workspace
            .slots
            .iter()
            .any(|slot| slot.memo_save_pending)
        {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::ProcessPendingMemoSaves));
        }
        if self
            .ctl
            .next_pending_agent_theme_restart_delay()
            .is_some_and(|delay| delay.is_zero())
        {
            self.queue_frontend_event(AppEvent::Workspace(
                WorkspaceEvent::FinishPendingAgentThemeRestarts,
            ));
        }
        if self
            .ctl
            .next_agent_busy_watchdog_delay()
            .is_some_and(|delay| delay.is_zero())
        {
            self.queue_frontend_event(AppEvent::Workspace(
                WorkspaceEvent::ProcessAgentBusyWatchdogs,
            ));
        }
        if self.ctl.pomodoro_state_event_due() {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::ProcessPomodoroState));
        }
        if self.ctl.extra_tools_event_due() {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::ProcessExtraTools));
        }
        let now = Instant::now();
        for (id, _) in self.ctl.toasts().take_while(|(_, toast)| {
            now.duration_since(toast.created_at) >= app_notifications::TOAST_LIFETIME
        }) {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::ExpireToast(id)));
        }
    }

    /// 消费单个 AppEvent，只允许轻量改状态或派发后台任务。
    ///
    /// 禁止在这里做阻塞 IO、重 CPU、递归扫描或等待后台结果。
    /// 需要慢操作时只能 spawn，完成后再投递新的 AppEvent。
    /// 这里的 match 是业务路由边界，不是第二套事件循环。
    pub(super) fn handle_app_event(&mut self, ctx: &FrontendWake, event: AppEvent) {
        if let AppEvent::Workspace(event) = event {
            self.ctl.handle_workspace_event(event);
            return;
        }
        match event {
            AppEvent::FrontendWake => ctx.reset(),

            // TUI 循环在这里之前已经消费；GUI 不产生，直接忽略。
            AppEvent::TuiInput(_)
            | AppEvent::TuiTerminalOutput
            | AppEvent::TuiChartBuilt(_)
            | AppEvent::TuiDiagramBuilt(_)
            | AppEvent::TuiDirectory(_) => {}

            AppEvent::ChartFilesChanged {
                owner: chart_deps::ChartDepOwner::Markdown { .. },
                ..
            } => {}
            // TUI 工作台的块由 TUI 循环消费（GUI 不登记）。
            AppEvent::DocumentLoaded {
                ws,
                path,
                absolute,
                markdown_outline_collapsed,
                result,
            } => {
                if let Some(document) = self
                    .ctl
                    .workspace
                    .slots
                    .iter_mut()
                    .find(|slot| slot.id == ws)
                    .map(|slot| &mut slot.document)
                    && let shared::DocumentLoad::Loaded { text, .. } =
                        document.finish_load(path, absolute, markdown_outline_collapsed, result)
                {
                    document.text = text;
                }
            }

            AppEvent::TuiAction(action) => {
                self.apply_tui_action(ctx, action);
            }

            _ => unreachable!("workspace event already consumed"),
        }
    }
}

pub(super) use shared::dispatch::*;
