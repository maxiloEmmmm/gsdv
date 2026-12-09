use super::*;
/// Shared navigation operations for a workspace event loop.
pub trait NavigationActions: WorkspaceHost {
    /// 定位当前工作区的业务状态。例如 A / Preview -> A 的索引。
    fn active_workspace(&self) -> usize {
        self.router.current().workspace_index
    }
    /// 切换当前布局。例如工作区 A 进入 Spotlight，退出时仍显示同一工作区。
    fn set_spotlight_route(&mut self, enabled: bool) {
        let current = *self.router.current();
        self.router.replace(AppRoute {
            spotlight: enabled,
            ..current
        });
    }
    /// 访问工作区上次停留的页面。例如 A / Editor -> B / Editor。
    fn activate_workspace_route(&mut self, index: usize) {
        if index < self.workspace.workspaces.len() {
            let route = self.remembered_workspace_route(index);
            self.router.push(route);
            self.enter_nmk_workspace();
        }
    }
    /// 更新工作区页面。后台工作区只记住下次打开的位置，例如 B 的文档刚加载完毕。
    fn replace_workspace_page(&mut self, index: usize, mode: CenterMode) {
        let Some(workspace) = self.workspace.workspaces.get_mut(index) else {
            return;
        };
        workspace.center_mode = mode;
        if self.router.current().workspace_index == index {
            let current = *self.router.current();
            self.router.replace(AppRoute {
                workspace_index: index,
                mode,
                ..current
            });
        }
    }
    /// 原地切换工作台内容，例如 Preview -> Editor。
    fn set_workspace_mode(&mut self, index: usize, mode: CenterMode) {
        self.replace_workspace_page(index, mode);
    }
    /// 将历史目的地投影到工作区的恢复记录，并派发导航副作用。例如 B -> A / Preview。
    fn navigate_history(&mut self, forward: bool) {
        let old_workspace = self.active_workspace();
        // 聚焦过滤生效时跳过 rail 隐藏的工作区；找不到目的地则还原游标。
        let mut skipped = 0;
        loop {
            let moved = if forward {
                self.router.forward()
            } else {
                self.router.back()
            };
            if !moved {
                for _ in 0..skipped {
                    if forward {
                        self.router.back();
                    } else {
                        self.router.forward();
                    }
                }
                return;
            }
            let target = self.router.current().workspace_index;
            if target == old_workspace
                || !self.focus_filter_enabled
                || self
                    .workspace
                    .workspaces
                    .get(target)
                    .is_some_and(|ws| ws.focused)
            {
                break;
            }
            skipped += 1;
        }
        let page = *self.router.current();
        if let Some(workspace) = self.workspace.workspaces.get_mut(page.workspace_index) {
            workspace.center_mode = page.mode;
        }
        if old_workspace != page.workspace_index {
            self.enter_nmk_workspace();
            self.mark_extra_tools_scan_due();
            self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
        }
        self.persist_workspaces();
    }
    /// 工作区移除后修正导航历史和按下标记录的状态。例如关闭 B 后旧索引 2 的 C 移至 1。
    fn forget_closed_workspace(&mut self, closed: usize) {
        self.fs_watch_dirty.forget_closed_workspace(closed);
        self.pending_workflow_agent_binding = self
            .pending_workflow_agent_binding
            .take()
            .and_then(|(index, binding)| Some((index_after_close(index, closed)?, binding)));
        let neighbor = closed
            .saturating_sub(1)
            .min(self.workspace.workspaces.len().saturating_sub(1));
        let fallback = self.remembered_workspace_route(neighbor);
        self.router.retain_mut(fallback, |page| {
            let Some(index) = index_after_close(page.workspace_index, closed) else {
                return false;
            };
            page.workspace_index = index;
            true
        });
        self.notification_return_context =
            self.notification_return_context.take().and_then(|mut ctx| {
                ctx.workspace_index = index_after_close(ctx.workspace_index, closed)?;
                Some(ctx)
            });
    }
}
impl<H: WorkspaceHost> NavigationActions for H {}

/// 关闭 `closed` 后某个 workspace 下标的新值；被关闭的返回 None。
///
/// 适用场景：按下标记录的状态随关闭前移。示例：(2, 1) -> Some(1)；(1, 1) -> None；(0, 1) -> Some(0)。
pub fn index_after_close(index: usize, closed: usize) -> Option<usize> {
    match index.cmp(&closed) {
        std::cmp::Ordering::Less => Some(index),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(index - 1),
    }
}
