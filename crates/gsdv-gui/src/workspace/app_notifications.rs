//! 通知抽屉、toast 和外置工具输出入口。
//!
//! 本模块只管理通知相关 UI 状态；脚本执行输出通过 AppEvent::Workspace(WorkspaceEvent::Notification)
//! 回到唯一事件队列。

use super::*;

impl GsdvGuiApp {
    pub(super) fn open_notifications(&mut self) {
        if self.ctl.layer(LayerKind::Notifications).is_none() {
            self.ctl.notification_return_context = self.capture_notification_return_context();
            self.ctl
                .set_layer(LayerKind::Notifications, Some(AppLayer::Notifications));
        }
        self.ctl.notifications.scroll_to_bottom = true;
    }

    pub(super) fn toggle_notifications(&mut self) {
        if self.ctl.layer(LayerKind::Notifications).is_some() {
            self.ctl.close_notifications_restoring_route();
        } else {
            self.open_notifications();
        }
    }

    pub(super) fn capture_notification_return_context(&self) -> Option<NotificationReturnContext> {
        let workspace = self.ctl.current_workspace()?;
        Some(NotificationReturnContext {
            workspace: self.ctl.active_workspace_id(),
            center_mode: workspace.center_mode,
            previous_center_mode: workspace.previous_center_mode,
            workspace_terminal_open: self.ctl.workspace_terminal_drawer_is_open(),
            helix_open: self.ctl.helix_drawer_is_open(),
        })
    }

    /// 从右下角展示最近四条有效提示，例如保存成功后在确认框之上展示消息。
    pub(super) fn toast_overlay(&self, ctx: &egui::Context) {
        let now = Instant::now();
        let mut visible = self
            .ctl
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

pub(super) use shared::notifications::*;
