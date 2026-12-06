//! Workspace、route 和 agent slot 状态业务。
//!
//! 本模块只修改 app 内存状态并按需标记 store dirty；持久化写盘仍交给
//! store writer 合并处理。

use super::*;

impl WorkspaceApp {
    /// 应用添加 workspace 后台任务结果。
    pub(super) fn apply_workspace_add_result(
        &mut self,
        ctx: &FrontendWake,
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
            WorkspaceAddTaskResult::Existing { index, path } => {
                if self
                    .common
                    .workspace
                    .workspaces
                    .get(index)
                    .is_some_and(|workspace| workspace.path == path)
                {
                    self.switch_workspace(index);
                } else if let Some(index) = self
                    .common
                    .workspace
                    .workspaces
                    .iter()
                    .position(|workspace| workspace.path == path)
                {
                    self.switch_workspace(index);
                }
                return;
            }
            WorkspaceAddTaskResult::New { mut workspace } => {
                if let Some(index) = self
                    .common
                    .workspace
                    .workspaces
                    .iter()
                    .position(|current| current.path == workspace.path)
                {
                    self.switch_workspace(index);
                    return;
                }
                if let Some(recent) = self.common.pending_closed_nmk.remove(&workspace.path) {
                    workspace.nmk = Arc::unwrap_or_clone(recent);
                }
                self.common.workspace.workspaces.push(*workspace);
            }
        }

        self.common
            .terminal_hosts
            .push(WorkspaceTerminalHosts::default());
        self.common.recent_agent_helix_targets.push(Vec::new());
        self.common.active_agent_slots.push(AgentSlotId::Main);
        self.common.agent_busy_watchdogs.push(BTreeMap::from([(
            AgentSlotId::Main,
            AgentBusyWatchdogState::default(),
        )]));
        self.common.pending_agent_theme_restarts.push(None);
        self.common.documents.push(DocumentState::default());
        self.common
            .overlays
            .retain(|_, entry| entry.owner.is_some() || entry.layer.kind() != LayerKind::App);
        self.outline_favorites_only.push(false);
        self.common
            .outline_panel_tabs
            .push(OutlinePanelTab::Outline);
        self.common.workflow_states.push(WorkflowUiState::default());
        self.common.memo_save_errors.push(None);
        let index = self.common.workspace.workspaces.len() - 1;
        self.restore_nmk_mode(index);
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
        self.sync_fs_watches();
        self.persist_workspaces();
    }

    /// 重置切换目录时不能跨 root 复用的 workspace 运行态。
    ///
    /// 适用场景：本地 workspace root 已变更，旧 cwd 的进程和草稿必须丢弃。
    /// 例：旧 agent 正在 `/repo/a`，切到 `/repo/b` -> drop terminal host。
    pub(super) fn reset_workspace_runtime_for_directory_change(&mut self, index: usize) {
        if let Some(workspace) = self.common.workspace.workspaces.get_mut(index) {
            workspace.activity = WorkspaceActivity::Unknown;
            for subagent in &mut workspace.subagents {
                subagent.activity = WorkspaceActivity::Unknown;
            }
        }
        if let Some(hosts) = self.common.terminal_hosts.get_mut(index) {
            *hosts = WorkspaceTerminalHosts::default();
        }
        if let Some(targets) = self.common.recent_agent_helix_targets.get_mut(index) {
            targets.clear();
        }
        if let Some(watchdogs) = self.common.agent_busy_watchdogs.get_mut(index) {
            let mut next = BTreeMap::from([(AgentSlotId::Main, AgentBusyWatchdogState::default())]);
            if let Some(workspace) = self.common.workspace.workspaces.get(index) {
                next.extend(workspace.subagents.iter().map(|subagent| {
                    (
                        AgentSlotId::Subagent(subagent.id.clone()),
                        AgentBusyWatchdogState::default(),
                    )
                }));
            }
            *watchdogs = next;
        }
        if let Some(restart) = self.common.pending_agent_theme_restarts.get_mut(index) {
            *restart = None;
        }
        if let Some(document) = self.common.documents.get_mut(index) {
            *document = DocumentState::default();
        }

        if let Some(favorites_only) = self.outline_favorites_only.get_mut(index) {
            *favorites_only = false;
        }
        if let Some(tab) = self.common.outline_panel_tabs.get_mut(index) {
            *tab = OutlinePanelTab::Outline;
        }
        if let Some(state) = self.common.workflow_states.get_mut(index) {
            *state = WorkflowUiState::default();
        }
        if let Some(error) = self.common.memo_save_errors.get_mut(index) {
            *error = None;
        }
        self.common
            .pending_terminal_spawns
            .retain(|key| key.index != index);
        self.common.outline_refreshes_in_flight.remove(&index);
        self.common.pending_outline_refreshes.remove(&index);
        self.common.pending_memo_saves.remove(&index);
        self.pending_markdown_reparse.remove(&index);
        self.common.fs_watch_dirty.outline_workspaces.remove(&index);
        self.common
            .fs_watch_dirty
            .workflow_workspaces
            .remove(&index);
        self.common
            .fs_watch_dirty
            .clamp_workspace_indexes(self.common.workspace.workspaces.len());
    }

    /// 应用 workspace sidecar 删除结果，并只在成功后移除 UI 状态。
    pub(super) fn apply_workspace_close_sidecar_result(
        &mut self,
        _ctx: &FrontendWake,
        index: usize,
        workspace_path: PathBuf,
        result: Result<(), String>,
    ) {
        if let Err(error) = result {
            self.set_active_app_dialog(Some(AppDialog::Message {
                title: i18n::text(self.common.app_language, "Close Workspace Failed").to_string(),
                message: error,
            }));
            return;
        }
        let Some(index) = self
            .common
            .workspace
            .workspaces
            .get(index)
            .is_some_and(|workspace| workspace.path == workspace_path)
            .then_some(index)
            .or_else(|| {
                self.common
                    .workspace
                    .workspaces
                    .iter()
                    .position(|workspace| workspace.path == workspace_path)
            })
        else {
            return;
        };
        self.forget_workspace_overlays(index, &workspace_path);
        self.common.workspace.nmk_views.remove(&workspace_path);
        let closed = self.common.workspace.workspaces.remove(index);
        self.common
            .pending_closed_nmk
            .insert(closed.path, Arc::new(closed.nmk));
        // Live Panel：丢弃面板与连接，停止 md 轮询（否则重新打开时旧面板复活）。
        self.close_workspace_panels(&workspace_path);
        self.common.terminal_hosts.remove(index);
        self.common.recent_agent_helix_targets.remove(index);
        self.common.active_agent_slots.remove(index);
        self.common.agent_busy_watchdogs.remove(index);
        self.common.pending_agent_theme_restarts.remove(index);
        self.common.documents.remove(index);
        self.outline_favorites_only.remove(index);
        self.common.outline_panel_tabs.remove(index);
        self.common.workflow_states.remove(index);
        self.common.memo_save_errors.remove(index);
        self.forget_closed_workspace(index);
        self.enter_nmk_workspace();
        self.ensure_active_workspace_visible();
        self.mark_extra_tools_scan_due();
        self.queue_app_event(AppEvent::Workspace(
            WorkspaceEvent::SyncTerminalEventRepaintFlags,
        ));
        self.sync_fs_watches();
        self.persist_workspaces();
    }
}

pub(super) use shared::workspaces::*;
