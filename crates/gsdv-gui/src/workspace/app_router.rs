//! App 根路由与各工作区上次显示的页面。绘制从根路由分发，切页在 drain 中完成。

use super::*;

impl GsdvGuiApp {
    /// 恢复目标工作区的桌面页面，同时保留当前前端的布局。例如在专注列表中切到 B。
    pub(super) fn remembered_workspace_route(&self, index: usize) -> AppRoute {
        AppRoute {
            spotlight: self.common.router.current().spotlight,
            ..AppRoute::remembered(index, &self.common.workspace.workspaces)
        }
    }
}

pub(super) use shared::navigation::*;
