//! 本地图片解码、缓存与画廊状态。
//!
//! 文件读取和图片解码只在后台任务执行；GUI/TUI 绘制只读取已经解码的像素。

use eframe::egui;
pub(crate) use gsdv_core::workspace::local_image::*;
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::{io::Cursor, sync::Arc};
/// GUI Markdown block 引用的轻量纹理信息。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LocalImageRef {
    /// egui 纹理 id。
    pub texture_id: egui::TextureId,
    /// 原图宽度。
    pub width: usize,
    /// 原图高度。
    pub height: usize,
}

/// Frontend-owned rendering resources paired with the shared image cache.
#[derive(Default)]
pub(crate) struct LocalImageStore(
    gsdv_core::workspace::local_image::LocalImageStore<egui::TextureHandle>,
);
impl std::ops::Deref for LocalImageStore {
    type Target = gsdv_core::workspace::local_image::LocalImageStore<egui::TextureHandle>;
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
        ctx: &egui::Context,
        path: PathBuf,
        result: Result<DecodedLocalImage, String>,
    ) -> bool {
        let entry = match result {
            Ok(decoded)
                if decoded.width.max(decoded.height) > ctx.input(|i| i.max_texture_side) =>
            {
                // A valid decoded file can still exceed the active backend's texture limit.
                // Keep a normal load error here so limited backends do not panic during the drain.
                Err(format!(
                    "Image {}x{} exceeds this renderer's texture limit: {}",
                    decoded.width,
                    decoded.height,
                    path.display()
                ))
            }
            Ok(decoded) => {
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [decoded.width, decoded.height],
                    decoded.rgba.as_slice(),
                );
                let texture = ctx.load_texture(
                    format!("local-image:{}", path.display()),
                    color,
                    egui::TextureOptions::LINEAR,
                );
                Ok(ReadyLocalImage { decoded, texture })
            }
            Err(error) => Err(error),
        };
        self.finish(path, entry)
    }

    /// 返回 GUI Markdown 使用的纹理快照。
    ///
    /// 适用场景：加载完成后装饰 Markdown block。示例：Ready -> Some(ref)。
    pub(crate) fn image_ref(&self, path: &Path) -> Option<LocalImageRef> {
        let ready = self.ready(path)?;
        Some(LocalImageRef {
            texture_id: ready.texture.id(),
            width: ready.decoded.width,
            height: ready.decoded.height,
        })
    }
}

#[cfg(test)]
#[path = "local_image_test.rs"]
mod tests;
