use super::*;
/// toast 显示时长。
pub const TOAST_LIFETIME: Duration = Duration::from_secs(4);

/// Shared notifications operations for a workspace event loop.
pub trait NotificationsActions: WorkspaceHost {
    /// 遍历所有全局提示，例如按打开顺序取得「已保存」及其超时关闭标识。
    fn toasts(&self) -> impl DoubleEndedIterator<Item = (uiloop::OverlayId, &Toast)> {
        self.overlays
            .iter()
            .filter_map(|(id, entry)| match &entry.layer {
                AppLayer::Toast(toast) => Some((id, toast)),
                _ => None,
            })
    }
    /// 提交提示给 drain，例如保存按钮点击后显示「已保存」。
    fn push_toast(&self, message: impl Into<String>, level: ToastLevel) {
        self.queue_app_event(AppEvent::ShowToast(message.into(), level));
    }
    fn close_notifications_without_restore(&mut self) {
        self.set_layer(LayerKind::Notifications, None);
        self.notification_return_context = None;
    }
    fn close_notifications_restoring_route(&mut self) {
        self.set_layer(LayerKind::Notifications, None);
        let Some(context) = self.notification_return_context.take() else {
            return;
        };
        self.restore_notification_return_context(context);
    }
    fn restore_notification_return_context(&mut self, context: NotificationReturnContext) {
        if context.workspace_index >= self.workspace.workspaces.len() {
            return;
        }
        self.activate_workspace_route(context.workspace_index);
        self.replace_workspace_page(context.workspace_index, context.center_mode);
        if let Some(workspace) = self.workspace.workspaces.get_mut(context.workspace_index) {
            workspace.previous_center_mode = context.previous_center_mode;
        }
        // 有新抽屉时保留它的实例和栈位置；仅在旧抽屉被临时收起时恢复。
        if !self.workspace_terminal_drawer_is_open() && !self.helix_drawer_is_open() {
            if context.workspace_terminal_open {
                self.set_layer(LayerKind::Terminal, Some(AppLayer::Terminal));
            } else if context.helix_open {
                self.set_layer(LayerKind::Helix, Some(AppLayer::Helix));
            }
        }
        self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
        self.persist_workspaces();
    }
    fn push_notification_line(&mut self, line: impl Into<String>) {
        self.notifications.push_line(line);
    }
    /// 保留番茄钟生命周期入口，但不再写入通知栏。
    fn push_pomodoro_notification(&mut self, _message: impl AsRef<str>) {
        // 触发条件：番茄钟状态机会频繁经过休息和返回工作阶段。
        // 不能继续走通知栏：外置工具输出需要保持可扫描。
        // 防止回归：哈基米提示刷屏挤掉脚本执行结果。
    }
}
impl<H: WorkspaceHost> NotificationsActions for H {}
