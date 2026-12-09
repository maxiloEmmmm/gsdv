//! Workspace、route 和 agent slot 状态业务。
//!
//! 本模块只修改 app 内存状态并按需标记 store dirty；持久化写盘仍交给
//! store writer 合并处理。

use super::*;

impl WorkspaceApp {
    /// 应用添加 workspace 后台任务结果。
    pub(super) fn apply_workspace_add_result(
        &mut self,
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
        self.common
            .overlays
            .retain(|_, entry| entry.owner.is_some() || entry.layer.kind() != LayerKind::App);
        let index = self.common.workspace.slots.len() - 1;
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
        let Some(slot) = self.common.workspace.slots.get_mut(index) else {
            return;
        };
        slot.reset_for_directory_change();
    }

    /// 应用 workspace sidecar 删除结果，并只在成功后移除 UI 状态。
    pub(super) fn apply_workspace_close_sidecar_result(
        &mut self,
        _ctx: &FrontendWake,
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
        self.forget_closed_workspace(ws, index);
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
