//! 本地图片解码、缓存与画廊状态。
//!
//! 文件读取和图片解码只在后台任务执行；GUI/TUI 绘制只读取已经解码的像素。

use eframe::egui;
pub(crate) use gsdv_core::workspace::local_image::*;
use std::collections::BTreeMap;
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

/// GUI 纹理表：路径 -> egui 纹理；像素、LRU 与淘汰在 core `LocalImageStore`，增删跟随 core 的图片 Effect。
///
/// 适用场景：解码完成上传纹理、缓存淘汰或释放后丢弃纹理。示例：`/r/a.png` -> TextureHandle。
#[derive(Default)]
pub(crate) struct LocalImageTextures(BTreeMap<PathBuf, egui::TextureHandle>);
impl LocalImageTextures {
    /// Upload decoded pixels as the texture of a path, replacing an older one.
    ///
    /// 适用场景：`Effect::ImageReady`。示例：`/r/a.png` RGBA -> TextureHandle。
    pub(crate) fn upload(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        decoded: &DecodedLocalImage,
    ) {
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [decoded.width, decoded.height],
            decoded.rgba.as_slice(),
        );
        let texture = ctx.load_texture(
            format!("local-image:{}", path.display()),
            color,
            egui::TextureOptions::LINEAR,
        );
        self.0.insert(path, texture);
    }

    /// Drop the texture of a path whose pixels left the core cache.
    ///
    /// 适用场景：`Effect::ImageEvicted`（淘汰、释放或重载失败）。示例：release -> 纹理 drop。
    pub(crate) fn remove(&mut self, path: &Path) {
        self.0.remove(path);
    }
}

/// 渲染时同时读取 core 像素缓存与 GUI 纹理的只读视图。
///
/// 适用场景：Markdown 装饰、Live Panel 与画廊绘制。示例：`LocalImages { store, textures }.image_ref(p)`。
#[derive(Clone, Copy)]
pub(crate) struct LocalImages<'a> {
    /// core 像素缓存（读取时刷新 LRU）。
    pub store: &'a LocalImageStore,
    /// GUI 纹理表。
    pub textures: &'a LocalImageTextures,
}
impl LocalImages<'_> {
    /// 返回 GUI Markdown 使用的纹理快照。
    ///
    /// 适用场景：加载完成后装饰 Markdown block。示例：Ready -> Some(ref)。
    pub(crate) fn image_ref(&self, path: &Path) -> Option<LocalImageRef> {
        let decoded = self.store.ready(path)?;
        let texture = self.textures.0.get(path)?;
        Some(LocalImageRef {
            texture_id: texture.id(),
            width: decoded.width,
            height: decoded.height,
        })
    }

    /// 返回图片加载错误。示例：超过纹理上限 -> 错误字符串。
    pub(crate) fn error(&self, path: &Path) -> Option<&str> {
        self.store.error(path)
    }
}

#[cfg(test)]
#[path = "local_image_test.rs"]
mod tests;
