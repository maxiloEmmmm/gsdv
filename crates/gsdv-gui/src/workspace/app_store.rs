//! Store 与设置持久化副作用。
//!
//! 这里处理 dirty 合并和后台写盘。持久化不是渲染语义，不能通过
//! AppEvent drain 直接写盘，只能由业务 owner 标记 dirty 后异步合并保存。

use super::*;

impl GsdvGuiApp {
    /// Dispatches theme persistence away from update.
    pub(super) fn spawn_theme_mode_save(&self, mode: theme::ThemeMode) {
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let _ = gsdv_core::task::spawn_blocking(move || data::save_theme_mode(mode)).await;
        });
    }

    /// 将全局 outline 收藏保存派发到后台。
    pub(super) fn spawn_global_outline_favorites_save(&self, favorites: BTreeSet<PathBuf>) {
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let _ = gsdv_core::task::spawn_blocking(move || {
                data::save_global_outline_favorites(&favorites)
            })
            .await;
        });
    }

    /// 将 workspace outline 收藏保存派发到后台。
    pub(super) fn spawn_workspace_outline_favorites_save(
        &self,
        workspace_path: PathBuf,
        favorites: BTreeSet<PathBuf>,
    ) {
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let _ = gsdv_core::task::spawn_blocking(move || {
                data::save_workspace_outline_favorites(&workspace_path, &favorites)
            })
            .await;
        });
    }
}
