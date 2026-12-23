use super::*;
/// Creates a stable-enough Agent column id for persisted UI layout.
pub fn new_agent_column_id(index: usize) -> String {
    let now = crate::file_sink::now_ms();
    format!("col-{now:x}-{index:x}")
}

/// Shared workspaces operations for a workspace event loop.
impl WorkspaceController {
    /// Toggles one workspace's focus marker and keeps the active workspace visible.
    ///
    /// 适用场景：workspace rail 右键菜单。例：`focused=false -> true`。
    pub fn toggle_workspace_focus(&mut self, index: usize) {
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        workspace.focused = !workspace.focused;
        self.ensure_active_workspace_visible();
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Toggles the rail focus filter and selects the first focused workspace when needed.
    ///
    /// 适用场景：rail 底部 switch。例：开启过滤且当前未聚焦 -> 切换到首个聚焦项。
    pub fn toggle_workspace_focus_filter(&mut self) {
        self.focus_filter_enabled = !self.focus_filter_enabled;
        self.ensure_active_workspace_visible();
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Ensures the active workspace remains reachable under the current focus filter.
    ///
    /// 适用场景：开启过滤或取消当前聚焦标记。例：当前项隐藏 -> 首个聚焦项。
    pub fn ensure_active_workspace_visible(&mut self) {
        if !self.focus_filter_enabled {
            return;
        }
        if self
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.data)
            .is_some_and(|workspace| workspace.focused)
        {
            return;
        }
        if let Some(index) = self
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|workspace| workspace.focused)
        {
            self.switch_workspace(index);
        }
    }
    /// Apply an add-workspace task result: switch to an open one or append the new workspace.
    ///
    /// Example: `New("/r/b")` with one open workspace -> b appended at index 1 and shown.
    pub fn apply_workspace_add_result(&mut self, result: Result<WorkspaceAddTaskResult, String>) {
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                self.set_active_app_dialog(Some(AppDialog::Message {
                    title: i18n::text(self.app_language, "Add Workspace Failed").to_string(),
                    message: error,
                }));
                return;
            }
        };
        match result {
            WorkspaceAddTaskResult::Existing { ws, path } => {
                let runtime = &self.workspace;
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
                if let Some(index) = self.workspace.slot_index_by_path(&workspace.path) {
                    self.switch_workspace(index);
                    return;
                }
                if let Some(write) = self.pending_closed_ledgers.remove(&workspace.path) {
                    workspace.nmk_ledger = crate::nmk_ledger::LedgerFile::reopened(write);
                }
                self.workspace.slots.push(WorkspaceSlot::new(*workspace));
            }
        }
        let ws = self.workspace.slots[self.workspace.slots.len() - 1].id;
        self.push_effect(Effect::WorkspaceOpened(ws));
        self.overlays
            .retain(|_, entry| entry.owner.is_some() || entry.layer.kind() != LayerKind::App);
        let index = self.workspace.slots.len() - 1;
        self.workspace.restore_nmk_mode(index);
        if index == 0 {
            // 从空窗口打开首个工作区时，用它替换启动占位页。
            let route = self.remembered_workspace_route(index);
            self.router.replace(route);
        } else {
            self.activate_workspace_route(index, Nav::Push);
        }
        self.ensure_active_workspace_visible();
        self.mark_extra_tools_scan_due();
        self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
        self.persist_workspaces();
    }
    /// Remove a workspace once its sidecars are deleted; a failure only reports.
    ///
    /// Example: close the middle of three (rail position 1) -> slot removed, frontends told
    /// `WorkspaceClosed { position: 1 }`.
    pub fn close_workspace_done(&mut self, ws: WorkspaceId, result: Result<(), String>) {
        if let Err(error) = result {
            self.set_active_app_dialog(Some(AppDialog::Message {
                title: i18n::text(self.app_language, "Close Workspace Failed").to_string(),
                message: error,
            }));
            return;
        }
        // 找不到说明已经关闭。
        let Some(index) = self.workspace.slot_index(ws) else {
            return;
        };
        let workspace_path = self.workspace.slots[index].data.path.clone();
        self.forget_workspace_overlays(index, &workspace_path);
        self.workspace.nmk_let_go(index);
        let mut closed = self.workspace.slots.remove(index);
        if let Some(write) = closed.data.nmk_ledger.unsaved() {
            self.pending_closed_ledgers
                .insert(closed.data.path.clone(), write);
        }
        // 历史 sidecar 已随关闭删除；shell 在 drop 时不能再写回。
        if let Some(host) = closed.terminals.workspace.as_mut() {
            host.discard_history();
        }
        // Live Panel：丢弃面板与连接，停止 md 轮询（否则重新打开时旧面板复活）。
        self.close_workspace_panels(&workspace_path);
        self.forget_closed_workspace(ws, index);
        self.ensure_active_workspace_visible();
        self.mark_extra_tools_scan_due();
        self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
        self.persist_workspaces();
        self.push_effect(Effect::WorkspaceClosed {
            ws,
            position: index,
        });
    }
    /// Drop runtime state that cannot follow a workspace to a new root.
    ///
    /// Example: Agent running in `/repo/a`, switch to `/repo/b` -> no terminal host; frontends
    /// drop their derived state through `WorkspaceReset`.
    pub fn reset_workspace_runtime_for_directory_change(&mut self, index: usize) {
        let Some(slot) = self.workspace.slots.get_mut(index) else {
            return;
        };
        slot.reset_for_directory_change();
        let ws = slot.id;
        self.push_effect(Effect::WorkspaceReset(ws));
    }
    /// 应用本地 workspace 目录切换后台任务结果。
    ///
    /// 适用场景：目录选择器返回后只切换当前 workspace root。
    /// 例：`Changed(index=1)` -> index 1 保留 Agent 身份并换成新 path。
    pub fn apply_workspace_directory_change_result(
        &mut self,
        result: Result<WorkspaceDirectoryChangeTaskResult, String>,
    ) {
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                self.set_active_app_dialog(Some(AppDialog::Message {
                    title: i18n::text(self.app_language, "Change Workspace Directory Failed")
                        .to_string(),
                    message: error,
                }));
                return;
            }
        };
        match result {
            WorkspaceDirectoryChangeTaskResult::Unchanged { ws, old_path } => {
                if let Some(index) = self
                    .workspace
                    .slot_index(ws)
                    .filter(|&index| self.workspace.slots[index].data.path == old_path)
                {
                    self.switch_workspace(index);
                }
            }
            WorkspaceDirectoryChangeTaskResult::Existing { ws, path } => {
                if let Some(index) = self
                    .workspace
                    .slot_index(ws)
                    .filter(|&index| self.workspace.slots[index].data.path == path)
                    .or_else(|| self.workspace.slot_index_by_path(&path))
                {
                    self.switch_workspace(index);
                }
            }
            WorkspaceDirectoryChangeTaskResult::Changed {
                ws,
                old_path,
                directory,
            } => {
                let Some(index) = self
                    .workspace
                    .slot_index(ws)
                    .filter(|&index| self.workspace.slots[index].data.path == old_path)
                    .or_else(|| self.workspace.slot_index_by_path(&old_path))
                else {
                    return;
                };
                if let Some(existing_index) = self
                    .workspace
                    .slots
                    .iter()
                    .map(|slot| &slot.data)
                    .enumerate()
                    .find_map(|(existing_index, current)| {
                        (existing_index != index && current.path == directory.path)
                            .then_some(existing_index)
                    })
                {
                    self.switch_workspace(existing_index);
                    return;
                }
                self.overlays
                    .retain(|_, entry| entry.owner.as_ref() != Some(&old_path));
                self.apply_workspace_directory_fields(index, *directory);
                self.reset_workspace_runtime_for_directory_change(index);
                self.workspace.restore_nmk_mode(index);
                self.activate_workspace_route(index, Nav::Push);
                self.mark_extra_tools_scan_due();
                self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
                // 同一 id 换了 root，路由不变：显式检查新目录建立版本戳。
                self.queue_app_event(AppEvent::CheckFiles {
                    ws: self.workspace.slots[index].id,
                    mode: FileCheckMode::Stat,
                });
                self.persist_workspaces();
                self.request_app_repaint();
            }
        }
    }
    /// 将新目录的派生字段写入当前 workspace。
    ///
    /// 适用场景：workspace 身份不变，只换 root 和目录扫描结果。
    /// 例：`/repo/a -> /repo/b` 保留 session，但 outline 来自 `/repo/b`。
    pub fn apply_workspace_directory_fields(
        &mut self,
        index: usize,
        directory_workspace: WorkspaceViewData,
    ) {
        let state_parts = &mut *self;
        let Some(workspace) = state_parts
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        // 触发条件：用户对现有 workspace 执行“切换目录”。
        // 不能直接替换对象：workspace 身份、memo、Agent 布局和 session 要保留。
        // 防止副作用：避免切目录后所有 Agent tab 消失或 session 丢失。
        workspace.name = directory_workspace.name;
        // The ledger belongs to the directory: the old one keeps its unsaved change for the
        // writer, the new one is the directory's own.
        let next = state_parts
            .pending_closed_ledgers
            .remove(&directory_workspace.path)
            .map(crate::nmk_ledger::LedgerFile::reopened)
            .unwrap_or(directory_workspace.nmk_ledger);
        let previous = std::mem::replace(&mut workspace.nmk_ledger, next);
        if let Some(write) = previous.unsaved() {
            state_parts
                .pending_closed_ledgers
                .insert(workspace.path.clone(), write);
        }
        workspace.nmk_settings = directory_workspace.nmk_settings;
        workspace.path = directory_workspace.path;
        workspace.selected_file = directory_workspace.selected_file;
        workspace.outline = directory_workspace.outline;
        workspace.outline_favorites = directory_workspace.outline_favorites;
        workspace.recent_markdowns = directory_workspace.recent_markdowns;
    }
    /// Unfold every row and column of the Agent grid of workspace `index`. Example: two folded
    /// columns -> all three show.
    pub fn expand_all_agents(&mut self, index: usize) {
        if let Some(slot) = self.workspace.slots.get_mut(index) {
            panegrid::expand_all(&mut slot.data.agent_rows);
        }
        self.normalize_agent_focus(index);
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Opens the destructive close confirmation for a workspace.
    pub fn request_close_workspace(&mut self, index: usize) {
        if index >= self.workspace.slots.len() {
            return;
        }
        self.set_active_app_dialog(Some(AppDialog::CloseWorkspace { index }));
    }
    /// 确认关闭 workspace 后派发 sidecar 删除任务。
    pub fn close_workspace(&mut self, index: usize) {
        if index >= self.workspace.slots.len() {
            return;
        }
        let workspace_path = self.workspace.slots[index].data.path.clone();
        self.set_active_app_dialog(Some(AppDialog::Message {
            title: i18n::text(self.app_language, "Close Workspace").to_string(),
            message: i18n::text(self.app_language, "Closing workspace...").to_string(),
        }));
        let ws = self.workspace.slots[index].id;
        self.spawn_workspace_close_sidecar_delete_task(ws, workspace_path);
    }
    pub fn switch_workspace(&mut self, index: usize) {
        if index < self.workspace.slots.len() && index != self.active_workspace() {
            self.activate_workspace_route(index, Nav::Push);
            self.mark_extra_tools_scan_due();
            self.queue_app_event(AppEvent::SyncTerminalEventRepaintFlags);
            self.persist_workspaces();
        }
    }
    /// Adds a named subagent to a workspace column and selects it.
    ///
    /// Example: `add_subagent(0, "col-1", NewAgentSpec::from_form("reviewer", ..))` -> new tab focused.
    pub fn add_subagent(&mut self, index: usize, column_id: String, spec: NewAgentSpec) {
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        let subagent = data::new_subagent(
            &workspace.path,
            spec.name,
            spec.kind,
            spec.model,
            spec.model_provider,
            spec.effort,
            spec.fast_mode,
            spec.work_dir,
            spec.helix_work_dir,
            spec.session_id,
        );
        let slot = AgentSlotId::Subagent(subagent.id.clone());
        let column_slot = slot.to_column_slot();
        workspace.subagents.push(subagent);
        let mut next_focus = None;
        if let Some((row_index, column_index, column)) = workspace
            .agent_rows
            .iter_mut()
            .enumerate()
            .find_map(|(row_index, row)| {
                row.columns
                    .iter_mut()
                    .enumerate()
                    .find(|(_, column)| column.id == column_id)
                    .map(|(column_index, column)| (row_index, column_index, column))
            })
        {
            column.tabs.push(column_slot.clone());
            column.active_slot = column_slot;
            next_focus = Some(data::AgentFocusViewData {
                row_index,
                column_index,
            });
        } else if let Some(column) = workspace
            .agent_rows
            .first_mut()
            .and_then(|row| row.columns.first_mut())
        {
            column.tabs.push(column_slot.clone());
            column.active_slot = column_slot;
            next_focus = Some(data::AgentFocusViewData {
                row_index: 0,
                column_index: 0,
            });
        }
        workspace.agent_focus = next_focus;
        if let Some(active) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.agent_slot)
        {
            *active = slot.clone();
        }
        if let Some(states) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.busy_watchdogs)
        {
            states.entry(slot).or_default();
        }
        self.persist_workspaces();
        self.spawn_terminal_host_for_workspace(index, TerminalSurfaceKind::Agent);
    }
    /// Adds a visible Agent column to one row and returns its stable id.
    pub fn add_agent_column(&mut self, index: usize, row_index: usize) -> Option<String> {
        let workspace = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)?;
        let row = workspace.agent_rows.get_mut(row_index)?;
        let id = new_agent_column_id(row.columns.len());
        row.columns.push(data::AgentColumnViewData {
            id: id.clone(),
            tabs: Vec::new(),
            active_slot: data::AgentColumnSlot::Main,
            width_weight: 1.0,
            collapsed: false,
        });
        data::normalize_agent_column_widths(&mut row.columns);
        self.persist_workspaces();
        Some(id)
    }
    /// Adds a visible Agent row below the given row and returns its first column id.
    pub fn add_agent_row(&mut self, index: usize, after_row: usize) -> Option<String> {
        let workspace = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)?;
        let id = new_agent_column_id(0);
        let insert_at = (after_row + 1).min(workspace.agent_rows.len());
        workspace.agent_rows.insert(
            insert_at,
            data::AgentRowViewData {
                columns: vec![data::AgentColumnViewData {
                    id: id.clone(),
                    tabs: Vec::new(),
                    active_slot: data::AgentColumnSlot::Main,
                    width_weight: 1.0,
                    collapsed: false,
                }],
                height_weight: 1.0,
                collapsed: false,
            },
        );
        data::normalize_agent_row_heights(&mut workspace.agent_rows);
        self.persist_workspaces();
        Some(id)
    }
    /// Removes a non-primary Agent column and deletes all subagents inside it.
    pub fn remove_agent_column(&mut self, index: usize, column_id: &str) {
        let Some((row_index, column_index, slots)) = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .and_then(|workspace| {
                workspace
                    .agent_rows
                    .iter()
                    .enumerate()
                    .find_map(|(row_index, row)| {
                        row.columns
                            .iter()
                            .enumerate()
                            .find(|(_, column)| column.id == column_id)
                            .map(|(column_index, column)| {
                                (row_index, column_index, column.tabs.clone())
                            })
                    })
            })
        else {
            return;
        };
        if row_index == 0 && column_index == 0 {
            return;
        }
        for slot in slots {
            if let data::AgentColumnSlot::Subagent(id) = slot {
                self.remove_subagent(index, &id);
            }
        }
        if let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        {
            if let Some(row) = workspace.agent_rows.get_mut(row_index) {
                row.columns.retain(|column| column.id != column_id);
                data::normalize_agent_column_widths(&mut row.columns);
            }
            workspace.agent_rows.retain(|row| !row.columns.is_empty());
            workspace.agent_focus =
                data::normalize_agent_focus_for_rows(workspace.agent_focus, &workspace.agent_rows);
        }
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Removes a non-primary Agent row and deletes all subagents inside it.
    pub fn remove_agent_row(&mut self, index: usize, row_index: usize) {
        if row_index == 0 {
            return;
        }
        let Some(slots) = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .and_then(|workspace| workspace.agent_rows.get(row_index))
            .map(|row| {
                row.columns
                    .iter()
                    .flat_map(|column| column.tabs.iter().cloned())
                    .collect::<Vec<_>>()
            })
        else {
            return;
        };
        for slot in slots {
            if let data::AgentColumnSlot::Subagent(id) = slot {
                self.remove_subagent(index, &id);
            }
        }
        if let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
            && row_index < workspace.agent_rows.len()
        {
            workspace.agent_rows.remove(row_index);
            data::normalize_agent_row_heights(&mut workspace.agent_rows);
            workspace.agent_focus =
                data::normalize_agent_focus_for_rows(workspace.agent_focus, &workspace.agent_rows);
        }
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Removes one subagent and shuts down its terminal host.
    pub fn remove_subagent(&mut self, index: usize, id: &str) {
        let slot = AgentSlotId::Subagent(id.to_string());
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        let before = workspace.subagents.len();
        workspace.subagents.retain(|subagent| subagent.id != id);
        if workspace.subagents.len() == before {
            return;
        }
        let column_slot = slot.to_column_slot();
        for row in &mut workspace.agent_rows {
            for column in &mut row.columns {
                column.tabs.retain(|tab| tab != &column_slot);
                if column.active_slot == column_slot {
                    column.active_slot = column
                        .tabs
                        .first()
                        .cloned()
                        .unwrap_or(data::AgentColumnSlot::Main);
                }
            }
        }
        if self.workspace.slots.get(index).map(|slot| &slot.agent_slot) == Some(&slot)
            && let Some(active) = self
                .workspace
                .slots
                .get_mut(index)
                .map(|slot| &mut slot.agent_slot)
        {
            *active = AgentSlotId::Main;
        }
        if let Some(hosts) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
            && let Some(mut agent) = hosts.agents.remove(&slot)
            && let Some(host) = agent.host.as_mut()
        {
            host.request_graceful_exit();
        }
        if let Some(states) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.busy_watchdogs)
        {
            states.remove(&slot);
        }
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Renames one non-primary Agent tab and persists its sidecar state.
    pub fn rename_subagent(&mut self, index: usize, id: &str, name: String) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        let Some(subagent) = workspace
            .subagents
            .iter_mut()
            .find(|subagent| subagent.id == id)
        else {
            return;
        };
        if subagent.name == name {
            return;
        }
        subagent.name = name.to_string();
        let slot = AgentSlotId::Subagent(id.to_string());
        self.persist_agent_slot_change(index, &slot);
        self.request_app_repaint();
    }
    /// Moves one subagent one tab to the left inside its Agent column.
    pub fn move_subagent_left(&mut self, index: usize, column_id: &str, id: &str) {
        let Some(current) = self.column_subagent_index(index, column_id, id) else {
            return;
        };
        if current
            <= self
                .column_first_movable_index(index, column_id)
                .unwrap_or(0)
        {
            return;
        }
        self.move_subagent_to_position(index, column_id, id, current - 1);
    }
    /// Moves one subagent one tab to the right inside its Agent column.
    pub fn move_subagent_right(&mut self, index: usize, column_id: &str, id: &str) {
        let Some(current) = self.column_subagent_index(index, column_id, id) else {
            return;
        };
        self.move_subagent_to_position(index, column_id, id, current + 1);
    }
    /// Moves one subagent to the first subagent tab inside its Agent column.
    pub fn move_subagent_to_head(&mut self, index: usize, column_id: &str, id: &str) {
        self.move_subagent_to_position(index, column_id, id, 0);
    }
    /// Moves one subagent to the last subagent tab inside its Agent column.
    pub fn move_subagent_to_tail(&mut self, index: usize, column_id: &str, id: &str) {
        let Some(column) = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .and_then(|workspace| {
                workspace
                    .agent_rows
                    .iter()
                    .find_map(|row| row.columns.iter().find(|column| column.id == column_id))
            })
        else {
            return;
        };
        let Some(target) = column.tabs.len().checked_sub(1) else {
            return;
        };
        self.move_subagent_to_position(index, column_id, id, target);
    }
    /// Moves one subagent to a neighboring column in the same Agent row.
    ///
    /// Example: row 0 col 1 with `direction = -1` -> append to row 0 col 0.
    pub fn move_subagent_to_adjacent_column(
        &mut self,
        index: usize,
        row_index: usize,
        column_index: usize,
        id: &str,
        direction: isize,
    ) {
        let Some(target_column_index) = column_index.checked_add_signed(direction) else {
            return;
        };
        self.move_subagent_to_grid_cell(
            index,
            row_index,
            column_index,
            row_index,
            target_column_index,
            id,
        );
    }
    /// Moves one subagent to the first column of a neighboring Agent row.
    ///
    /// Example: row 2 col 3 with `direction = -1` -> append to row 1 col 0.
    pub fn move_subagent_to_adjacent_row(
        &mut self,
        index: usize,
        row_index: usize,
        column_index: usize,
        id: &str,
        direction: isize,
    ) {
        let Some(target_row_index) = row_index.checked_add_signed(direction) else {
            return;
        };
        self.move_subagent_to_grid_cell(index, row_index, column_index, target_row_index, 0, id);
    }
    /// Moves one subagent from the source workspace to another workspace.
    pub fn move_subagent_to_workspace(
        &mut self,
        source_index: usize,
        id: &str,
        target_index: usize,
    ) {
        if source_index == target_index
            || source_index >= self.workspace.slots.len()
            || target_index >= self.workspace.slots.len()
        {
            return;
        }
        if self.workspace.slots[target_index]
            .data
            .subagents
            .iter()
            .any(|subagent| subagent.id == id)
        {
            self.push_toast(
                i18n::text(
                    self.app_language,
                    "Subagent already exists in target workspace",
                ),
                ToastLevel::Warning,
            );
            return;
        }

        let Some(source_position) = self.subagent_index(source_index, id) else {
            return;
        };
        let slot = AgentSlotId::Subagent(id.to_string());
        let column_slot = slot.to_column_slot();
        let subagent = self.workspace.slots[source_index]
            .data
            .subagents
            .remove(source_position);
        self.workspace.slots[target_index]
            .data
            .subagents
            .push(subagent);
        for row in &mut self.workspace.slots[source_index].data.agent_rows {
            for column in &mut row.columns {
                column.tabs.retain(|tab| tab != &column_slot);
                if column.active_slot == column_slot {
                    column.active_slot = column
                        .tabs
                        .first()
                        .cloned()
                        .unwrap_or(data::AgentColumnSlot::Main);
                }
            }
        }
        if let Some(column) = self.workspace.slots[target_index]
            .data
            .agent_rows
            .first_mut()
            .and_then(|row| row.columns.first_mut())
        {
            column.tabs.push(column_slot.clone());
            column.active_slot = column_slot;
        }

        if self
            .workspace
            .slots
            .get(source_index)
            .map(|slot| &slot.agent_slot)
            == Some(&slot)
            && let Some(active) = self
                .workspace
                .slots
                .get_mut(source_index)
                .map(|slot| &mut slot.agent_slot)
        {
            *active = AgentSlotId::Main;
        }
        if let Some(active) = self
            .workspace
            .slots
            .get_mut(target_index)
            .map(|slot| &mut slot.agent_slot)
        {
            *active = slot.clone();
        }

        let busy_state = self
            .workspace
            .slots
            .get_mut(source_index)
            .map(|slot| &mut slot.busy_watchdogs)
            .and_then(|states| states.remove(&slot));
        if let Some(states) = self
            .workspace
            .slots
            .get_mut(target_index)
            .map(|slot| &mut slot.busy_watchdogs)
        {
            states.insert(slot.clone(), busy_state.unwrap_or_default());
        }

        // Trigger: moving across workspaces changes the terminal launch root.
        // Why: an already-running child process cannot change its original cwd.
        // Prevents: a moved tab showing a target workspace while the PTY still
        // executes commands in the old workspace.
        if let Some(hosts) = self
            .workspace
            .slots
            .get_mut(source_index)
            .map(|slot| &mut slot.terminals)
            && let Some(mut agent) = hosts.agents.remove(&slot)
            && let Some(host) = agent.host.as_mut()
        {
            host.request_graceful_exit();
        }
        if let Some(hosts) = self
            .workspace
            .slots
            .get_mut(target_index)
            .map(|slot| &mut slot.terminals)
        {
            hosts.agents.remove(&slot);
        }

        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Moves one subagent tab between two Agent grid cells.
    ///
    /// Example: source row 0 col 0 and target row 1 col 0 -> target gets the
    /// subagent as its last tab and active slot.
    pub fn move_subagent_to_grid_cell(
        &mut self,
        index: usize,
        source_row_index: usize,
        source_column_index: usize,
        target_row_index: usize,
        target_column_index: usize,
        id: &str,
    ) {
        if source_row_index == target_row_index && source_column_index == target_column_index {
            return;
        }
        let slot = data::AgentColumnSlot::Subagent(id.to_string());
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        if workspace
            .agent_rows
            .get(target_row_index)
            .and_then(|row| row.columns.get(target_column_index))
            .is_none()
        {
            return;
        }
        let Some(source_column) = workspace
            .agent_rows
            .get_mut(source_row_index)
            .and_then(|row| row.columns.get_mut(source_column_index))
        else {
            return;
        };
        let Some(source_tab_index) = source_column.tabs.iter().position(|tab| tab == &slot) else {
            return;
        };
        source_column.tabs.remove(source_tab_index);
        if source_column.active_slot == slot {
            source_column.active_slot = source_column
                .tabs
                .first()
                .cloned()
                .unwrap_or(data::AgentColumnSlot::Main);
        }

        let Some(target_column) = workspace
            .agent_rows
            .get_mut(target_row_index)
            .and_then(|row| row.columns.get_mut(target_column_index))
        else {
            return;
        };
        target_column.tabs.retain(|tab| tab != &slot);
        target_column.tabs.push(slot.clone());
        target_column.active_slot = slot.clone();
        workspace.agent_focus = Some(data::AgentFocusViewData {
            row_index: target_row_index,
            column_index: target_column_index,
        });
        if let Some(active) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.agent_slot)
        {
            *active = AgentSlotId::from_column_slot(&slot);
        }
        self.persist_workspaces();
        self.request_app_repaint();
        self.port.request_repaint();
    }
    /// Returns the current subagent index inside one workspace.
    pub fn subagent_index(&self, index: usize, id: &str) -> Option<usize> {
        self.workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)?
            .subagents
            .iter()
            .position(|subagent| subagent.id == id)
    }
    /// Returns the current subagent tab index inside one Agent column.
    pub fn column_subagent_index(&self, index: usize, column_id: &str, id: &str) -> Option<usize> {
        let slot = data::AgentColumnSlot::Subagent(id.to_string());
        self.workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)?
            .agent_rows
            .iter()
            .find_map(|row| row.columns.iter().find(|column| column.id == column_id))?
            .tabs
            .iter()
            .position(|tab| tab == &slot)
    }
    /// Reorders one subagent inside an Agent column and persists the sidecar.
    pub fn move_subagent_to_position(
        &mut self,
        index: usize,
        column_id: &str,
        id: &str,
        target: usize,
    ) {
        let first_movable = self
            .column_first_movable_index(index, column_id)
            .unwrap_or(0);
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        let slot = data::AgentColumnSlot::Subagent(id.to_string());
        let Some(column) = workspace
            .agent_rows
            .iter_mut()
            .find_map(|row| row.columns.iter_mut().find(|column| column.id == column_id))
        else {
            return;
        };
        let Some(current) = column.tabs.iter().position(|tab| tab == &slot) else {
            return;
        };
        let Some(last) = column.tabs.len().checked_sub(1) else {
            return;
        };
        let target = target.max(first_movable).min(last);
        if current == target {
            return;
        }
        let tab = column.tabs.remove(current);
        column.tabs.insert(target, tab);
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Returns the first movable tab index for one Agent column.
    pub fn column_first_movable_index(&self, index: usize, column_id: &str) -> Option<usize> {
        self.workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)?
            .agent_rows
            .iter()
            .enumerate()
            .find_map(|(row_index, row)| {
                row.columns
                    .iter()
                    .position(|column| column.id == column_id)
                    .map(|column_index| usize::from(row_index == 0 && column_index == 0))
            })
    }
    /// Sets focus to a visible Agent grid cell and routes keyboard input there.
    pub fn set_agent_focus(&mut self, index: usize, row_index: usize, column_index: usize) {
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        if workspace
            .agent_rows
            .get(row_index)
            .is_none_or(|row| row.collapsed)
            || workspace
                .agent_rows
                .get(row_index)
                .and_then(|row| row.columns.get(column_index))
                .is_none_or(|column| column.collapsed)
        {
            return;
        }
        workspace.agent_focus = Some(data::AgentFocusViewData {
            row_index,
            column_index,
        });
        let slot = workspace.agent_rows[row_index].columns[column_index]
            .active_slot
            .clone();
        if let Some(active) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.agent_slot)
        {
            *active = AgentSlotId::from_column_slot(&slot);
        }
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Normalizes focus after a row or column becomes folded or removed.
    pub fn normalize_agent_focus(&mut self, index: usize) {
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        workspace.agent_focus =
            data::normalize_agent_focus_for_rows(workspace.agent_focus, &workspace.agent_rows);
        if let Some(focus) = workspace.agent_focus
            && let Some(slot) = workspace
                .agent_rows
                .get(focus.row_index)
                .and_then(|row| row.columns.get(focus.column_index))
                .map(|column| AgentSlotId::from_column_slot(&column.active_slot))
            && let Some(active) = self
                .workspace
                .slots
                .get_mut(index)
                .map(|slot| &mut slot.agent_slot)
        {
            *active = slot;
        }
    }
    /// Updates one Agent column folded state and repairs focus.
    pub fn set_agent_column_collapsed(
        &mut self,
        index: usize,
        row_index: usize,
        column_index: usize,
        collapsed: bool,
    ) {
        if let Some(column) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
            .and_then(|workspace| workspace.agent_rows.get_mut(row_index))
            .and_then(|row| row.columns.get_mut(column_index))
        {
            column.collapsed = collapsed;
        }
        self.normalize_agent_focus(index);
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Folds every column except one inside the selected row.
    pub fn collapse_other_agent_columns(
        &mut self,
        index: usize,
        row_index: usize,
        column_index: usize,
    ) {
        if let Some(row) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
            .and_then(|workspace| workspace.agent_rows.get_mut(row_index))
        {
            panegrid::collapse_other_columns(&mut row.columns, column_index);
        }
        self.normalize_agent_focus(index);
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Equalizes Agent column width weights inside one row.
    ///
    /// 适用场景：用户从 Agent 右键菜单恢复当前 row 的列宽。例：3 列 -> 1:1:1。
    pub fn equalize_agent_columns(&mut self, index: usize, row_index: usize) {
        if let Some(row) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
            .and_then(|workspace| workspace.agent_rows.get_mut(row_index))
        {
            panegrid::equalize_columns(&mut row.columns);
        }
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Updates one Agent row folded state and repairs focus.
    pub fn set_agent_row_collapsed(&mut self, index: usize, row_index: usize, collapsed: bool) {
        if let Some(row) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
            .and_then(|workspace| workspace.agent_rows.get_mut(row_index))
        {
            row.collapsed = collapsed;
        }
        self.normalize_agent_focus(index);
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Folds every Agent row except the selected one.
    pub fn collapse_other_agent_rows(&mut self, index: usize, row_index: usize) {
        if let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        {
            panegrid::collapse_other_rows(&mut workspace.agent_rows, row_index);
        }
        self.normalize_agent_focus(index);
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// Equalizes Agent row height weights inside one workspace.
    ///
    /// 适用场景：用户从 Agent 右键菜单恢复多 row 高度。例：2 行 -> 1:1。
    pub fn equalize_agent_rows(&mut self, index: usize) {
        if let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        {
            panegrid::equalize_rows(&mut workspace.agent_rows);
        }
        self.persist_workspaces();
        self.request_app_repaint();
    }
    /// 标记 workspace metadata 和 subagent sidecar 需要异步保存。
    pub fn persist_workspaces(&mut self) {
        self.workspace.mark_workspace_store_dirty();
    }
}
