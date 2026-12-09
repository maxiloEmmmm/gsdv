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
        if self.has_pending_settings_side_effects() {
            self.queue_app_event(AppEvent::Workspace(
                WorkspaceEvent::ProcessPendingSettingsSideEffects,
            ));
        }
        if self
            .common
            .workspace
            .slots
            .iter()
            .any(|slot| slot.memo_save_pending)
        {
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::ProcessPendingMemoSaves));
        }
        if self
            .next_fs_watch_dirty_delay()
            .is_some_and(|delay| delay.is_zero())
        {
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::ProcessFsWatchDirty));
        }
        if self
            .next_pending_agent_theme_restart_delay()
            .is_some_and(|delay| delay.is_zero())
        {
            self.queue_app_event(AppEvent::Workspace(
                WorkspaceEvent::FinishPendingAgentThemeRestarts,
            ));
        }
        if self
            .next_agent_busy_watchdog_delay()
            .is_some_and(|delay| delay.is_zero())
        {
            self.queue_app_event(AppEvent::Workspace(
                WorkspaceEvent::ProcessAgentBusyWatchdogs,
            ));
        }
        if self.pomodoro_state_event_due() {
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::ProcessPomodoroState));
        }
        if self.extra_tools_event_due() {
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::ProcessExtraTools));
        }
        let now = Instant::now();
        for (id, _) in self.toasts().take_while(|(_, toast)| {
            now.duration_since(toast.created_at) >= app_notifications::TOAST_LIFETIME
        }) {
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::ExpireToast(id)));
        }
    }

    /// 消费单个 AppEvent，只允许轻量改状态或派发后台任务。
    ///
    /// 禁止在这里做阻塞 IO、重 CPU、递归扫描或等待后台结果。
    /// 需要慢操作时只能 spawn，完成后再投递新的 AppEvent。
    /// 这里的 match 是业务路由边界，不是第二套事件循环。
    pub(super) fn handle_app_event(&mut self, ctx: &FrontendWake, event: AppEvent) {
        if let AppEvent::Workspace(event) = event {
            self.handle_workspace_event(ctx, event);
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
                owner: chart_watch::ChartWatchOwner::Markdown { .. },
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
                    .common
                    .workspace
                    .slots
                    .iter_mut()
                    .find(|slot| slot.id == ws)
                    .map(|slot| &mut slot.document)
                    && document.loading_path.as_ref().map_or_else(
                        // 文件监视器在后台读盘期间，用户可能刚输入了新的修改。
                        || document.path.as_ref() == Some(&path) && !document.is_dirty(),
                        |loading| loading == &path,
                    )
                {
                    document.markdown_outline_collapsed = markdown_outline_collapsed;
                    document.path = Some(path.clone());
                    document.absolute_path = Some(absolute.clone());
                    document.loading_path = None;
                    match result {
                        Ok(loaded) => {
                            document.text = loaded.text.clone();
                            document.saved_text = loaded.text;
                            document.markdown_outline_entries = loaded.outline_entries;
                            document.load_error = None;
                        }
                        Err(error) => {
                            document.text.clear();
                            document.saved_text.clear();
                            document.markdown_outline_entries.clear();
                            document.load_error =
                                Some(format!("Failed to read {}: {error}", absolute.display()));
                        }
                    }
                    document.markdown_preview_heading_offsets.clear();
                    document.markdown_preview_max_scroll_y = 0.0;
                    document.markdown_editor_max_scroll_y = 0.0;
                    document.invalidate_dirty();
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
