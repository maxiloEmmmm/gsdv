//! 通知抽屉、toast 和 reviewer script 输出入口。
//!
//! 本模块只管理通知相关 UI 状态；脚本执行输出通过 AppEvent::Notification
//! 回到唯一事件队列。

use super::*;
use std::thread;

/// toast 显示时长。
pub(super) const TOAST_LIFETIME: Duration = Duration::from_secs(4);

impl GsdvGuiApp {
    /// 遍历所有全局提示，例如按打开顺序取得「已保存」及其超时关闭标识。
    pub(super) fn toasts(&self) -> impl DoubleEndedIterator<Item = (uiloop::OverlayId, &Toast)> {
        self.overlays
            .iter()
            .filter_map(|(id, entry)| match &entry.layer {
                AppLayer::Toast(toast) => Some((id, toast)),
                _ => None,
            })
    }

    /// 提交提示给 drain，例如保存按钮点击后显示「已保存」。
    pub(super) fn push_toast(&self, message: impl Into<String>, color: Color32) {
        self.queue_app_event(AppEvent::ShowToast(message.into(), color));
    }

    pub(super) fn open_notifications(&mut self) {
        if self.layer(LayerKind::Notifications).is_none() {
            self.notification_return_context = self.capture_notification_return_context();
            self.set_layer(LayerKind::Notifications, Some(AppLayer::Notifications));
        }
        self.notifications.scroll_to_bottom = true;
    }

    pub(super) fn toggle_notifications(&mut self) {
        if self.layer(LayerKind::Notifications).is_some() {
            self.close_notifications_restoring_route();
        } else {
            self.open_notifications();
        }
    }

    pub(super) fn close_notifications_without_restore(&mut self) {
        self.set_layer(LayerKind::Notifications, None);
        self.notification_return_context = None;
    }

    pub(super) fn close_notifications_restoring_route(&mut self) {
        self.set_layer(LayerKind::Notifications, None);
        let Some(context) = self.notification_return_context.take() else {
            return;
        };
        self.restore_notification_return_context(context);
    }

    pub(super) fn capture_notification_return_context(&self) -> Option<NotificationReturnContext> {
        let workspace = self.current_workspace()?;
        Some(NotificationReturnContext {
            workspace_index: self.active_workspace(),
            route: workspace.route,
            center_mode: workspace.center_mode,
            previous_center_mode: workspace.previous_center_mode,
            workspace_terminal_open: self.workspace_terminal_drawer_is_open(),
            reviewer_helix_open: self.reviewer_helix_drawer_is_open(),
        })
    }

    pub(super) fn restore_notification_return_context(
        &mut self,
        context: NotificationReturnContext,
    ) {
        if context.workspace_index >= self.workspaces.len() {
            return;
        }
        self.activate_workspace_route(context.workspace_index);
        self.replace_workspace_page(context.workspace_index, context.route, context.center_mode);
        if let Some(workspace) = self.workspaces.get_mut(context.workspace_index) {
            workspace.previous_center_mode = context.previous_center_mode;
        }
        // 有新抽屉时保留它的实例和栈位置；仅在旧抽屉被临时收起时恢复。
        if !self.workspace_terminal_drawer_is_open() && !self.reviewer_helix_drawer_is_open() {
            if context.workspace_terminal_open {
                self.set_layer(LayerKind::Terminal, Some(AppLayer::Terminal));
            } else if context.reviewer_helix_open {
                self.set_layer(LayerKind::Helix, Some(AppLayer::Helix));
            }
        }
        self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
        self.persist_workspaces();
    }

    pub(super) fn push_notification_line(&mut self, line: impl Into<String>) {
        self.notifications.push_line(line);
    }

    /// 保留番茄钟生命周期入口，但不再写入通知栏。
    pub(super) fn push_pomodoro_notification(&mut self, _message: impl AsRef<str>) {
        // 触发条件：番茄钟状态机会频繁经过休息和返回工作阶段。
        // 不能继续走通知栏：外置工具和 reviewer 输出需要保持可扫描。
        // 防止回归：哈基米提示刷屏挤掉脚本执行结果。
    }

    pub(super) fn run_reviewer_script(&mut self, request: ReviewerScriptRunRequest) {
        let Some(workspace) = self.current_workspace() else {
            self.push_toast(
                i18n::text(self.app_language, "No active workspace for reviewer script"),
                theme::warning(),
            );
            return;
        };
        let project_dir = workspace.path.clone();
        let ReviewerScriptRunRequest { script, target } = request;
        let repo_name = target.repo.unwrap_or_default();
        let script_label = script.label;
        let script_path = script.path;
        let target_label = target.label;
        let target_root = target.root;
        let network_settings = self.network_settings.clone();
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();

        self.open_notifications();
        self.push_notification_line(reviewer_script_reason_line(
            &script_label,
            &target_label,
            &target_root,
        ));
        self.push_toast(
            i18n::text(self.app_language, "Started {script} for {target}")
                .replace("{script}", &script_label)
                .replace("{target}", &target_label),
            theme::success(),
        );

        thread::spawn(move || {
            run_reviewer_script_process(
                tx,
                repaint_ctx,
                repaint_controller,
                script_label,
                script_path,
                target_label,
                target_root,
                project_dir,
                repo_name,
                network_settings,
            );
        });
    }

    pub(super) fn handle_reviewer_script_request(&mut self, request: ReviewerScriptRunRequest) {
        if reviewer_script_requires_confirm(&request.script) {
            self.set_active_reviewer_dialog(Some(ReviewerDialog::ScriptConfirm { request }));
        } else {
            self.run_reviewer_script(request);
        }
    }

    /// 从右下角展示最近四条有效提示，例如保存成功后在确认框之上展示消息。
    pub(super) fn toast_overlay(&self, ctx: &egui::Context) {
        let now = Instant::now();
        let mut visible = self
            .toasts()
            .rev()
            .take_while(|(_, toast)| now.duration_since(toast.created_at) < TOAST_LIFETIME)
            .take(4)
            .peekable();
        if visible.peek().is_none() {
            return;
        }
        egui::Area::new(egui::Id::unique("toast-overlay"))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-24.0, -56.0))
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    for (_, toast) in visible {
                        toast_card(ui, toast);
                        ui.add_space(8.0);
                    }
                });
            });
    }
}
