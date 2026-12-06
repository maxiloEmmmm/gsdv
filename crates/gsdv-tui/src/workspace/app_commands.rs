//! 输入命令 dispatch 和 route 切换 glue。
//!
//! 本模块把 input runtime 产出的 UI 命令路由到业务 owner；
//! 它只做轻量状态切换或派发后台任务。

use super::*;
use crate::workspace::hook;

impl WorkspaceApp {
    pub(super) fn open_helix_drawer_for_active_workspace(&mut self) {
        // 终端已在自己的 Helix 主路由绘制 PTY；后台启动完成不应再打开桌面抽屉。
        if self.common.router.current().page.is_some()
            || self.common.workspace.workspaces.is_empty()
        {
            return;
        }
        self.set_layer(LayerKind::Terminal, None);
        self.set_layer(LayerKind::Helix, Some(AppLayer::Helix));
        self.queue_app_event(AppEvent::Workspace(
            WorkspaceEvent::SyncTerminalEventRepaintFlags,
        ));
    }
}

pub(super) use shared::commands::*;
