//! App 根路由与各工作区上次显示的页面。绘制从根路由分发，切页在 drain 中完成。

use super::*;

/// 一条完整的桌面导航位置。例如工作区 1 的 Reviewer，退出后显示 Preview。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct AppRoute {
    /// 对应工作区及其并行存储的运行状态。
    pub(super) workspace_index: usize,
    /// 工作台或全屏 Reviewer。
    pub(super) route: Route,
    /// 工作台页面；在 Reviewer 中保留就地关闭时的返回页。
    mode: CenterMode,
    /// 当前原生终端主视图，例如同一工作区的 Directory 或 Helix。
    pub(super) tui_page: Option<tui_runtime::TuiMainView>,
    /// 专注布局随历史位置恢复，并随工作区选择保留。
    pub(super) spotlight: bool,
}

impl AppRoute {
    /// 从工作区上次访问位置恢复目的地。例如点击 B -> B / Editor。
    pub(super) fn remembered(index: usize, workspaces: &[WorkspaceViewData]) -> Self {
        let workspace = workspaces.get(index);
        Self {
            workspace_index: index,
            tui_page: None,
            spotlight: false,
            route: workspace.map_or(Route::Workspace, |ws| ws.route),
            mode: workspace.map_or(CenterMode::Agent, |ws| ws.center_mode),
        }
    }

    /// 获取渲染工作台使用的页面。例如 A / Preview -> Preview。
    pub(super) fn center_mode(&self) -> CenterMode {
        self.mode
    }
}

impl GsdvGuiApp {
    /// 定位当前工作区的业务状态。例如 A / Reviewer -> A 的索引。
    pub(super) fn active_workspace(&self) -> usize {
        self.router.current().workspace_index
    }

    /// 恢复目标工作区的桌面页面，同时保留当前前端的布局。例如在专注列表中切到 B。
    pub(super) fn remembered_workspace_route(&self, index: usize) -> AppRoute {
        AppRoute {
            tui_page: self.router.current().tui_page,
            spotlight: self.router.current().spotlight,
            ..AppRoute::remembered(index, &self.workspaces)
        }
    }

    /// 提供字符前端当前页面，例如 TUI 启动后的第一个目的地为 Agents。
    pub(super) fn tui_page(&self) -> tui_runtime::TuiMainView {
        self.router.current().tui_page.unwrap_or_default()
    }

    /// 从输入事件切换终端页面。例如 Directory -> Helix 形成两个可访问的位置。
    pub(super) fn set_tui_page(&mut self, page: tui_runtime::TuiMainView) {
        let current = *self.router.current();
        let next = AppRoute {
            tui_page: Some(page),
            ..current
        };
        if current.tui_page.is_none() {
            // 启动终端时第一个位置就是 Agents，消除未初始化的前端位置。
            self.router.replace(next);
        } else {
            self.router.push(next);
        }
        self.enter_nmk_workspace();
    }

    /// 切换当前布局。例如工作区 A 进入 Spotlight，退出时仍显示同一工作区。
    pub(super) fn set_spotlight_route(&mut self, enabled: bool) {
        let current = *self.router.current();
        self.router.replace(AppRoute {
            spotlight: enabled,
            ..current
        });
    }

    /// 访问工作区上次停留的页面。例如 A / Editor -> B / Reviewer。
    pub(super) fn activate_workspace_route(&mut self, index: usize) {
        if index < self.workspaces.len() {
            self.router.push(self.remembered_workspace_route(index));
            self.enter_nmk_workspace();
        }
    }

    /// 更新工作区页面。后台工作区只记住下次打开的位置，例如 B 的文档刚加载完毕。
    pub(super) fn replace_workspace_page(&mut self, index: usize, route: Route, mode: CenterMode) {
        let Some(workspace) = self.workspaces.get_mut(index) else {
            return;
        };
        workspace.route = route;
        workspace.center_mode = mode;
        if self.router.current().workspace_index == index {
            self.router.replace(AppRoute {
                workspace_index: index,
                route,
                mode,
                ..*self.router.current()
            });
        }
    }

    /// 原地切换工作台内容，例如 Preview -> Editor。
    pub(super) fn set_workspace_mode(&mut self, index: usize, mode: CenterMode) {
        if let Some(workspace) = self.workspaces.get(index) {
            self.replace_workspace_page(index, workspace.route, mode);
        }
    }

    /// 将历史目的地投影到工作区的恢复记录，并派发导航副作用。例如 B -> A / Reviewer。
    pub(super) fn navigate_history(&mut self, forward: bool) {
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
                || self.workspaces.get(target).is_some_and(|ws| ws.focused)
            {
                break;
            }
            skipped += 1;
        }
        let page = *self.router.current();
        if let Some(workspace) = self.workspaces.get_mut(page.workspace_index) {
            workspace.route = page.route;
            workspace.center_mode = page.mode;
        }
        if old_workspace != page.workspace_index {
            self.enter_nmk_workspace();
            self.clear_agent_input_translation_state();
            self.mark_extra_tools_scan_due();
            self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
        }
        if page.route == Route::Reviewer {
            self.ensure_active_reviewer();
        }
        self.persist_workspaces();
    }

    /// 进入当前工作区的全屏审查页，例如 A / Preview -> A / Reviewer。
    pub(super) fn open_reviewer_route(&mut self) {
        let page = *self.router.current();
        if let Some(workspace) = self.workspaces.get_mut(page.workspace_index) {
            workspace.route = Route::Reviewer;
            self.router.push(AppRoute {
                route: Route::Reviewer,
                ..page
            });
            self.persist_workspaces();
            self.ensure_active_reviewer();
        }
    }

    /// 就地关闭审查页，例如从 B 切回 A / Reviewer 后关闭 -> A 的工作台。
    pub(super) fn exit_reviewer_route(&mut self) {
        let page = *self.router.current();
        if page.route != Route::Reviewer {
            return;
        }
        let target = AppRoute {
            route: Route::Workspace,
            ..page
        };
        if self.router.previous() == Some(&target) {
            self.navigate_history(false);
        } else {
            self.replace_workspace_page(page.workspace_index, target.route, target.mode);
            self.persist_workspaces();
        }
    }

    /// 工作区移除后修正导航历史。例如关闭 B 后旧索引 2 的 C 移至 1。
    pub(super) fn forget_closed_workspace(&mut self, closed: usize) {
        let neighbor = closed
            .saturating_sub(1)
            .min(self.workspaces.len().saturating_sub(1));
        let fallback = self.remembered_workspace_route(neighbor);
        self.router.retain_mut(fallback, |page| {
            if page.workspace_index == closed {
                return false;
            }
            if page.workspace_index > closed {
                page.workspace_index -= 1
            }
            true
        });
        self.notification_return_context =
            self.notification_return_context.take().and_then(|mut ctx| {
                if ctx.workspace_index == closed {
                    return None;
                }
                if ctx.workspace_index > closed {
                    ctx.workspace_index -= 1
                }
                Some(ctx)
            });
    }
}
