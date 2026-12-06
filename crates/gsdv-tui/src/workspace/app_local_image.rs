//! 本地图片 AppEvent 派发、Markdown 装饰与 GUI 画廊。

use super::*;

impl WorkspaceApp {
    /// 合并图片后台结果，并同步 Markdown 与画廊可见状态。
    ///
    /// 适用场景：`AppEvent::Workspace(WorkspaceEvent::LocalImageLoaded)`。示例：画廊 waiter -> 自动打开。
    pub(super) fn apply_local_image_loaded(
        &mut self,
        ctx: &FrontendWake,
        path: PathBuf,
        result: Result<local_image::DecodedLocalImage, String>,
    ) {
        let gallery = self
            .common
            .local_images
            .finish_request(ctx, path.clone(), result);

        if gallery && self.common.local_images.ready(&path).is_some() {
            self.show_gallery_image(path);
        }
        self.request_app_repaint();
    }
}

pub(super) use shared::images::*;
