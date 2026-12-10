//! 应用级弹窗和设置页业务。
//!
//! 这个模块是 `app.rs` 的子模块，专门承接 modal、settings、help、about
//! 等界面业务；主 app 文件只负责状态拥有、事件调度和顶层渲染编排。

use super::*;

impl WorkspaceApp {
    /// 清理和重映射关闭工作区关联的浮层，例如关闭索引 0 时原索引 2 的目标变为 1。
    pub(super) fn forget_workspace_overlays(&mut self, removed: usize, path: &Path) {
        self.common.overlays.retain_mut(|_, entry| {
            if entry.owner.as_deref() == Some(path) {
                return false;
            }
            if let AppLayer::Native(layer) = &mut entry.layer {
                // Only TUI overlays are pushed here; a foreign payload has no workspace target.
                return layer
                    .downcast_mut::<tui_runtime::TuiOverlay>()
                    .is_none_or(|overlay| overlay.forget_workspace(removed));
            }
            if let AppLayer::App(dialog) = &mut entry.layer
                && let Some(target) = dialog.workspace_target_mut()
            {
                if *target == removed {
                    return false;
                }
                if *target > removed {
                    *target -= 1;
                }
            }
            true
        });
    }
}
