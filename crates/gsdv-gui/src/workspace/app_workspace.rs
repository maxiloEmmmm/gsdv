//! Workspace、route 和 agent slot 状态业务。
//!
//! 本模块只修改 app 内存状态并按需标记 store dirty；持久化写盘仍交给
//! store writer 合并处理。

use super::*;

impl GsdvGuiApp {
    /// Switches to the next Busy workspace and skips idle or unknown tabs.
    pub(super) fn switch_active_workspace_forward(&mut self) {
        self.switch_workspace_by_activity(true);
    }

    /// Switches to the next non-Busy workspace.
    pub(super) fn switch_inactive_workspace_forward(&mut self) {
        self.switch_workspace_by_activity(false);
    }

    /// Switches workspace by the aggregate Busy state.
    pub(super) fn switch_workspace_by_activity(&mut self, busy: bool) {
        if self.common.workspace.slots.len() <= 1 {
            return;
        }
        let candidates = self
            .common
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .enumerate()
            .filter_map(|(index, workspace)| {
                let is_busy = workspace_effective_activity(workspace) == WorkspaceActivity::Busy;
                (is_busy == busy).then_some(index)
            })
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            return;
        }
        let position = candidates
            .iter()
            .position(|index| *index == self.active_workspace());
        let next = match position {
            Some(position) => candidates.get((position + 1) % candidates.len()).copied(),
            None => candidates
                .iter()
                .copied()
                .find(|index| *index > self.active_workspace())
                .or_else(|| candidates.first().copied()),
        };
        if let Some(next) = next {
            self.switch_workspace(next);
        }
    }

    /// 消费按路径绑定的工作区操作。例：前一项已关闭，点击的工作区仍能正确切换。
    pub(super) fn handle_workspace_action(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        action: WorkspaceAction,
    ) {
        let Some(index) = self
            .common
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|workspace| workspace.path == path)
        else {
            return;
        };
        match action {
            WorkspaceAction::Switch => self.switch_workspace(index),
            WorkspaceAction::ToggleFocus => self.toggle_workspace_focus(index),
            WorkspaceAction::Close => self.request_close_workspace(index),
            WorkspaceAction::ChangeDirectory => {
                self.change_workspace_directory_from_dialog(ctx, index)
            }
            WorkspaceAction::SetMode(mode) => {
                self.set_workspace_mode(index, mode);
                self.persist_workspaces();
            }
        }
    }

    pub(super) fn add_workspace_from_dialog(&mut self, ctx: &egui::Context) {
        self.add_local_workspace_from_dialog(ctx);
    }

    /// 打开本地目录选择器并派发普通 workspace 添加任务。
    ///
    /// 适用场景：workspace rail 添加按钮。例：选中目录 -> 后台准备 workspace。
    pub(super) fn add_local_workspace_from_dialog(&mut self, ctx: &egui::Context) {
        let start_dir = self
            .current_workspace()
            .map(|workspace| workspace.path.clone())
            .or_else(|| std::env::current_dir().ok());
        let mut dialog = rfd::FileDialog::new().set_title("Add Workspace");
        if let Some(start_dir) = start_dir {
            dialog = dialog.set_directory(start_dir);
        }
        let Some(path) = dialog.pick_folder() else {
            return;
        };
        let existing_paths = self
            .common
            .workspace
            .slots
            .iter()
            .map(|slot| (slot.id, slot.data.path.clone()))
            .collect();
        self.spawn_workspace_add_task(ctx, path, self.common.default_agent_kind, existing_paths);
    }

    /// 打开目录选择器并派发本地 workspace 目录切换任务。
    ///
    /// 适用场景：保留 rail 槽位但替换 workspace root。
    /// 例：当前 `/repo/a` 选择 `/repo/b` -> index 不变，root 变成 `/repo/b`。
    pub(super) fn change_workspace_directory_from_dialog(
        &mut self,
        ctx: &egui::Context,
        index: usize,
    ) {
        let Some(workspace) = self
            .common
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
        else {
            return;
        };
        let old_path = workspace.path.clone();
        let agent_kind = workspace.agent_kind;
        let dialog = rfd::FileDialog::new()
            .set_title(i18n::text(
                self.common.app_language,
                "Change workspace directory",
            ))
            .set_directory(&old_path);
        let Some(new_path) = dialog.pick_folder() else {
            return;
        };
        let existing_paths = self
            .common
            .workspace
            .slots
            .iter()
            .map(|slot| (slot.id, slot.data.path.clone()))
            .collect();
        self.spawn_workspace_directory_change_task(
            ctx,
            self.common.workspace.slots[index].id,
            old_path,
            new_path,
            agent_kind,
            existing_paths,
        );
    }

    /// 应用添加 workspace 后台任务结果。
    pub(super) fn apply_workspace_add_result(
        &mut self,
        ctx: &egui::Context,
        result: Result<WorkspaceAddTaskResult, String>,
    ) {
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                self.set_active_app_dialog(Some(AppDialog::Message {
                    title: i18n::text(self.common.app_language, "Add Workspace Failed").to_string(),
                    message: error,
                }));
                return;
            }
        };
        match result {
            WorkspaceAddTaskResult::Existing { ws, path } => {
                let runtime = &self.common.workspace;
                if let Some(index) = runtime
                    .slot_index(ws)
                    .filter(|&index| runtime.slots[index].data.path == path)
                    .or_else(|| runtime.slot_index_by_path(&path))
                {
                    self.switch_workspace(index);
                }
                return;
            }
            WorkspaceAddTaskResult::New { mut workspace } => {
                if let Some(index) = self.common.workspace.slot_index_by_path(&workspace.path) {
                    self.switch_workspace(index);
                    return;
                }
                if let Some(recent) = self.common.pending_closed_nmk.remove(&workspace.path) {
                    workspace.nmk = Arc::unwrap_or_clone(recent);
                }
                self.common
                    .workspace
                    .slots
                    .push(shared::WorkspaceSlot::new(*workspace));
            }
        }
        self.spawn_runtime_fonts_apply_task(ctx, self.font_settings.clone());
        self.common
            .overlays
            .retain(|_, entry| entry.owner.is_some() || entry.layer.kind() != LayerKind::App);
        let index = self.common.workspace.slots.len() - 1;
        self.common.workspace.restore_nmk_mode(index);
        if index == 0 {
            // 从空窗口打开首个工作区时，用它替换启动占位页。
            self.common
                .router
                .replace(self.remembered_workspace_route(index));
            self.enter_nmk_workspace();
        } else {
            self.activate_workspace_route(index);
        }
        self.ensure_active_workspace_visible();
        self.mark_extra_tools_scan_due();
        self.queue_app_event(AppEvent::Workspace(
            WorkspaceEvent::SyncTerminalEventRepaintFlags,
        ));
        self.persist_workspaces();
    }

    /// 重置切换目录时不能跨 root 复用的 workspace 运行态。
    ///
    /// 适用场景：本地 workspace root 已变更，旧 cwd 的进程和草稿必须丢弃。
    /// 例：旧 agent 正在 `/repo/a`，切到 `/repo/b` -> drop terminal host。
    pub(super) fn reset_workspace_runtime_for_directory_change(&mut self, index: usize) {
        let Some(slot) = self.common.workspace.slots.get_mut(index) else {
            return;
        };
        let ws = slot.id;
        slot.reset_for_directory_change();
        self.outline_tree_rects.remove(&ws);
        self.docs.remove(&ws);
        self.outline_favorites_only.remove(&ws);
        self.pending_markdown_reparse.remove(&ws);
    }

    /// 应用 workspace sidecar 删除结果，并只在成功后移除 UI 状态。
    pub(super) fn apply_workspace_close_sidecar_result(
        &mut self,
        _ctx: &egui::Context,
        ws: WorkspaceId,
        result: Result<(), String>,
    ) {
        if let Err(error) = result {
            self.set_active_app_dialog(Some(AppDialog::Message {
                title: i18n::text(self.common.app_language, "Close Workspace Failed").to_string(),
                message: error,
            }));
            return;
        }
        // 找不到说明已经关闭。
        let Some(index) = self.common.workspace.slot_index(ws) else {
            return;
        };
        let workspace_path = self.common.workspace.slots[index].data.path.clone();
        self.forget_workspace_overlays(index, &workspace_path);
        let closed = self.common.workspace.slots.remove(index);
        self.common
            .pending_closed_nmk
            .insert(closed.data.path, Arc::new(closed.data.nmk));
        // Live Panel：丢弃面板与连接，停止 md 轮询（否则重新打开时旧面板复活）。
        self.close_workspace_panels(&workspace_path);
        self.outline_tree_rects.remove(&ws);
        self.docs.remove(&ws);
        self.outline_favorites_only.remove(&ws);
        self.pending_markdown_reparse.remove(&ws);
        self.pending_markdown_outline_collapse.remove(&ws);
        self.forget_closed_workspace(ws, index);
        self.enter_nmk_workspace();
        self.ensure_active_workspace_visible();
        self.mark_extra_tools_scan_due();
        self.queue_app_event(AppEvent::Workspace(
            WorkspaceEvent::SyncTerminalEventRepaintFlags,
        ));
        self.persist_workspaces();
    }

    /// Selects an Agent tab by shortcut index, preferring the focused column.
    ///
    /// Example: focused column tabs `[main, a, b]` and `slot_index = 2`
    /// selects subagent `b`; without a focused column it falls back to the
    /// workspace-level legacy mapping.
    pub(super) fn select_agent_slot_by_index(&mut self, slot_index: usize) {
        if self.select_focused_agent_column_slot_by_index(slot_index) {
            return;
        }
        self.select_workspace_agent_slot_by_index(slot_index);
    }

    /// Selects a tab inside the currently focused Agent column.
    ///
    /// Example: focused column tabs `[a, b]` and `slot_index = 1` selects `b`.
    fn select_focused_agent_column_slot_by_index(&mut self, slot_index: usize) -> bool {
        let index = self.active_workspace();
        let Some(workspace) = self
            .common
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return false;
        };
        let Some(focus) = workspace.agent_focus else {
            return false;
        };
        let Some(row) = workspace.agent_rows.get_mut(focus.row_index) else {
            return false;
        };
        if row.collapsed {
            return false;
        }
        let Some(column) = row.columns.get_mut(focus.column_index) else {
            return false;
        };
        if column.collapsed {
            return false;
        }
        let Some(column_slot) = column.tabs.get(slot_index).cloned() else {
            return false;
        };
        let slot = AgentSlotId::from_column_slot(&column_slot);
        let slot_exists = match &slot {
            AgentSlotId::Main => true,
            AgentSlotId::Subagent(id) => workspace
                .subagents
                .iter()
                .any(|subagent| &subagent.id == id),
        };
        if !slot_exists {
            return false;
        }
        column.active_slot = column_slot;
        if let Some(active) = self
            .common
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.agent_slot)
        {
            *active = slot;
        }
        self.persist_workspaces();
        self.request_app_repaint();
        true
    }

    /// Selects main or one of the first two subagents by legacy shortcut index.
    ///
    /// Example: no focused column and `slot_index = 1` selects the first
    /// workspace subagent when it exists.
    fn select_workspace_agent_slot_by_index(&mut self, slot_index: usize) {
        let Some(workspace) = self
            .common
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.data)
        else {
            return;
        };
        let slot = match slot_index {
            0 => AgentSlotId::Main,
            1 => workspace
                .subagents
                .iter()
                .find(|subagent| subagent.workflow_target.is_none())
                .map(|subagent| AgentSlotId::Subagent(subagent.id.clone()))
                .unwrap_or(AgentSlotId::Main),
            2 => workspace
                .subagents
                .iter()
                .filter(|subagent| subagent.workflow_target.is_none())
                .nth(1)
                .map(|subagent| AgentSlotId::Subagent(subagent.id.clone()))
                .unwrap_or(AgentSlotId::Main),
            _ => return,
        };
        if slot_index > 0 && slot == AgentSlotId::Main {
            return;
        }
        let active_index = self.active_workspace();
        if let Some(active) = self
            .common
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.agent_slot)
        {
            *active = slot.clone();
        }
        let column_slot = slot.to_column_slot();
        let active_index = self.active_workspace();
        if let Some(workspace) = self
            .common
            .workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.data)
            && let Some(column) = workspace
                .agent_rows
                .iter_mut()
                .flat_map(|row| row.columns.iter_mut())
                .find(|column| column.tabs.contains(&column_slot))
        {
            column.active_slot = column_slot;
        }
    }

    /// Moves Agent focus with keyboard navigation inside visible grid cells.
    ///
    /// Example: `Right` at row 0 col 0 -> focus row 0 col 1 when that column is visible.
    pub(super) fn move_agent_focus(&mut self, index: usize, direction: AgentFocusMove) {
        let Some(workspace) = self
            .common
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
        else {
            return;
        };
        let Some(focus) =
            data::normalize_agent_focus_for_rows(workspace.agent_focus, &workspace.agent_rows)
        else {
            return;
        };
        let Some(next_focus) = next_agent_focus(&workspace.agent_rows, focus, direction) else {
            return;
        };
        self.set_agent_focus(index, next_focus.row_index, next_focus.column_index);
    }
}

/// 向指定方向移动 Agent 焦点，跳过折叠的行列。
fn next_agent_focus(
    rows: &[data::AgentRowViewData],
    focus: data::AgentFocusViewData,
    direction: AgentFocusMove,
) -> Option<data::AgentFocusViewData> {
    use termframe::widgets::Direction;
    let direction = match direction {
        AgentFocusMove::Left => Direction::Left,
        AgentFocusMove::Right => Direction::Right,
        AgentFocusMove::Up => Direction::Up,
        AgentFocusMove::Down => Direction::Down,
    };
    termframe::widgets::grid::move_focus(rows, focus.into(), direction).map(Into::into)
}

pub(super) use shared::workspaces::*;
