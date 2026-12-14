use super::*;
/// Shared navigation operations for a workspace event loop.
impl WorkspaceController {
    /// 定位当前工作区的业务状态。例如 A / Preview -> A 的索引。
    pub fn active_workspace(&self) -> usize {
        self.workspace
            .slot_index(self.router.current().workspace)
            .unwrap_or(0)
    }
    /// Stable id of the workspace on screen. Example: A / Preview -> A's id.
    pub fn active_workspace_id(&self) -> WorkspaceId {
        self.router.current().workspace
    }
    /// 切换当前布局。例如工作区 A 进入 Spotlight，退出时仍显示同一工作区。
    pub fn set_spotlight_route(&mut self, enabled: bool) {
        let current = *self.router.current();
        self.router.replace(AppRoute {
            spotlight: enabled,
            ..current
        });
    }
    /// Whether the NMK view of the active workspace is on screen.
    ///
    /// The desktop (no page) always shows it; the terminal only on its Agents page outside
    /// spotlight. Example: TUI on Directory -> false.
    pub fn nmk_view_visible(&self) -> bool {
        let route = self.router.current();
        match route.page {
            None => true,
            Some(page) => {
                page == Page::Agents
                    && !route.spotlight
                    && self
                        .current_workspace()
                        .is_some_and(|ws| ws.nmk.mode.is_nmk())
            }
        }
    }
    /// Resume the active workspace's NMK agents when its view is visible.
    ///
    /// Example: TUI switches back from the workspace terminal to Agents -> agents resume.
    pub fn enter_nmk_workspace(&mut self) {
        if self.nmk_view_visible() {
            let active = self.active_workspace();
            self.workspace.resume_nmk_workspace(active);
        }
    }
    /// Route to a workspace's last page, keeping the current layout and terminal page.
    ///
    /// Example: TUI on Directory switches to B -> B / Editor on Directory.
    pub fn remembered_workspace_route(&self, index: usize) -> AppRoute {
        let current = self.router.current();
        AppRoute {
            spotlight: current.spotlight,
            page: current.page,
            ..AppRoute::remembered(index, &self.workspace.slots)
        }
    }
    /// 访问工作区上次停留的页面；`nav` 决定是否写入历史。
    ///
    /// 例：A / Editor + `(B, Nav::Push)` -> B / Editor，Back 回到 A；`Nav::Replace` 时 Back 不经过 A。
    pub fn activate_workspace_route(&mut self, index: usize, nav: Nav) {
        if index < self.workspace.slots.len() {
            let route = self.remembered_workspace_route(index);
            match nav {
                Nav::Push => self.router.push(route),
                Nav::Replace => self.router.replace(route),
            };
            self.enter_nmk_workspace();
            // 切回工作区时它的 NMK 全局视图可能又可见了。
            self.wake_overviews();
        }
    }
    /// 更新工作区页面。后台工作区只记住下次打开的位置，例如 B 的文档刚加载完毕。
    pub fn replace_workspace_page(&mut self, index: usize, mode: CenterMode) {
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        workspace.center_mode = mode;
        let ws = self.workspace.slots[index].id;
        if self.router.current().workspace == ws {
            let current = *self.router.current();
            self.router.replace(AppRoute {
                workspace: ws,
                mode,
                ..current
            });
        }
    }
    /// 原地切换工作台内容，例如 Preview -> Editor。
    pub fn set_workspace_mode(&mut self, index: usize, mode: CenterMode) {
        self.replace_workspace_page(index, mode);
    }
    /// 将历史目的地投影到工作区的恢复记录，并派发导航副作用。例如 B -> A / Preview。
    pub fn navigate_history(&mut self, forward: bool) {
        let old_workspace = self.active_workspace_id();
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
            let target = self.router.current().workspace;
            if target == old_workspace
                || !self.focus_filter_enabled
                || self
                    .workspace
                    .slots
                    .iter()
                    .find(|slot| slot.id == target)
                    .is_some_and(|slot| slot.data.focused)
            {
                break;
            }
            skipped += 1;
        }
        let page = *self.router.current();
        if let Some(slot) = self
            .workspace
            .slots
            .iter_mut()
            .find(|slot| slot.id == page.workspace)
        {
            slot.data.center_mode = page.mode;
        }
        if old_workspace != page.workspace {
            self.enter_nmk_workspace();
            self.mark_extra_tools_scan_due();
            self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
        }
        self.persist_workspaces();
    }
    /// 工作区移除后删掉历史和记录里属于它的项；其余按 id 记录，无需前移。
    ///
    /// 适用场景：slot 已从 rail 位置 `position` 移除。例：关闭 B（位置 1）-> 历史回落到 A。
    pub fn forget_closed_workspace(&mut self, closed: WorkspaceId, position: usize) {
        if self
            .pending_workflow_agent_binding
            .as_ref()
            .is_some_and(|(ws, _)| *ws == closed)
        {
            self.pending_workflow_agent_binding = None;
        }
        let neighbor = position
            .saturating_sub(1)
            .min(self.workspace.slots.len().saturating_sub(1));
        let fallback = self.remembered_workspace_route(neighbor);
        self.router
            .retain_mut(fallback, |page| page.workspace != closed);
        if self
            .notification_return_context
            .is_some_and(|ctx| ctx.workspace == closed)
        {
            self.notification_return_context = None;
        }
    }
}

/// 路由切换时历史怎么记。
///
/// 例：用户点选 -> `Push`（可后退）；Spotlight 等级模式跟随首位 -> `Replace`（不写历史）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    /// 新增一条历史。
    Push,
    /// 替换当前历史项。
    Replace,
}
