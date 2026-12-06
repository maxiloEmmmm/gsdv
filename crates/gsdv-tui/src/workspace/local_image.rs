//! 本地图片解码、缓存与画廊状态。
//!
//! 文件读取和图片解码只在后台任务执行；GUI/TUI 绘制只读取已经解码的像素。

use super::app::FrontendWake;
pub(crate) use gsdv_core::workspace::local_image::*;
use std::path::{Path, PathBuf};
/// Frontend-owned rendering resources paired with the shared image cache.
#[derive(Default)]
pub(crate) struct LocalImageStore(gsdv_core::workspace::local_image::LocalImageStore<()>);
impl std::ops::Deref for LocalImageStore {
    type Target = gsdv_core::workspace::local_image::LocalImageStore<()>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for LocalImageStore {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
impl LocalImageStore {
    /// 合并后台结果并在成功时创建 GUI 纹理。
    ///
    /// 适用场景：`AppEvent::Workspace(WorkspaceEvent::LocalImageLoaded)`。示例：RGBA -> Ready。
    pub(crate) fn finish_request(
        &mut self,
        ctx: &FrontendWake,
        path: PathBuf,
        result: Result<DecodedLocalImage, String>,
    ) -> bool {
        self.finish(
            path,
            result.map(|decoded| ReadyLocalImage {
                decoded,
                texture: (),
            }),
        )
    }
}
