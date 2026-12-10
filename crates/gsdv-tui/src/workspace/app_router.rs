//! App 根路由与各工作区上次显示的页面。绘制从根路由分发，切页在 drain 中完成。

use super::*;

impl WorkspaceApp {
    /// 提供字符前端当前页面，例如 TUI 启动后的第一个目的地为 Agents。
    pub(super) fn tui_page(&self) -> Page {
        self.common.router.current().page.unwrap_or_default()
    }

    /// 从输入事件切换终端页面。例如 Directory -> Helix 形成两个可访问的位置。
    pub(super) fn set_tui_page(&mut self, page: Page) {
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
