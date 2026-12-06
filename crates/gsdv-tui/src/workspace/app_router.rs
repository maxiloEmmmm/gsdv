//! App 根路由与各工作区上次显示的页面。绘制从根路由分发，切页在 drain 中完成。

use super::*;

impl WorkspaceApp {
    /// 恢复目标工作区的桌面页面，同时保留当前前端的布局。例如在专注列表中切到 B。
    pub(super) fn remembered_workspace_route(&self, index: usize) -> AppRoute {
        AppRoute {
            page: self.common.router.current().page,
            spotlight: self.common.router.current().spotlight,
            ..AppRoute::remembered(index, &self.common.workspace.workspaces)
        }
    }

    /// 提供字符前端当前页面，例如 TUI 启动后的第一个目的地为 Agents。
    pub(super) fn tui_page(&self) -> tui_runtime::TuiMainView {
        self.common.router.current().page.unwrap_or_default()
    }

    /// 从输入事件切换终端页面。例如 Directory -> Helix 形成两个可访问的位置。
    pub(super) fn set_tui_page(&mut self, page: tui_runtime::TuiMainView) {
        let current = *self.common.router.current();
        let next = AppRoute {
            page: Some(page),
            ..current
        };
        if current.page.is_none() {
            // 启动终端时第一个位置就是 Agents，消除未初始化的前端位置。
            self.common.router.replace(next);
        } else {
            self.common.router.push(next);
        }
        self.enter_nmk_workspace();
    }
}

pub(super) use shared::navigation::*;
