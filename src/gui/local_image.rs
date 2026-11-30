//! 本地图片解码、缓存与画廊状态。
//!
//! 文件读取和图片解码只在后台任务执行；GUI/TUI 绘制只读取已经解码的像素。

use eframe::egui;
use image::ImageReader;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// 单张图片允许的最大文件大小。
pub(crate) const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
/// 单张图片允许的最大边长。
pub(crate) const MAX_IMAGE_DIMENSION: u32 = 4096;
/// 缓存的已解码图片数上限（超出按最近使用淘汰，释放纹理）。
pub(crate) const MAX_CACHED_IMAGES: usize = 64;

/// 文件版本戳：修改时间 + 长度。同路径被覆盖（例如重写的 screenshot.png）时变化。
pub(crate) type FileStamp = (Option<SystemTime>, u64);

/// 后台解码完成、可供两种前端消费的图片。
#[derive(Debug, Clone)]
pub(crate) struct DecodedLocalImage {
    /// 规范化后的绝对文件路径。
    pub path: PathBuf,
    /// 像素宽度。
    pub width: usize,
    /// 像素高度。
    pub height: usize,
    /// RGBA8 像素，GUI 上传纹理、TUI 生成半块字符时共用。
    pub rgba: Arc<Vec<u8>>,
    /// 解码时的文件版本戳（刷新时对比）。
    pub stamp: FileStamp,
}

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

/// 已加载图片及其 GUI 纹理生命周期 owner。
pub(crate) struct ReadyLocalImage {
    /// 两种前端共用的解码像素。
    pub decoded: DecodedLocalImage,
    /// GUI 使用的纹理句柄。
    pub texture: egui::TextureHandle,
}

/// 单个路径的加载状态。
pub(crate) enum LocalImageEntry {
    /// 后台任务正在读取或解码。
    Loading,
    /// 图片已经可绘制。
    Ready(ReadyLocalImage),
    /// 最近一次加载失败的原因。
    Failed(String),
}

/// 进程级本地图片缓存。
#[derive(Default)]
pub(crate) struct LocalImageStore {
    /// 绝对路径到加载状态（附最近使用时刻，用于 LRU 淘汰）。
    entries: BTreeMap<PathBuf, (LocalImageEntry, Cell<u64>)>,
    /// 加载完成后需要加入画廊的路径。
    gallery_waiters: BTreeSet<PathBuf>,
    /// 单调递增的使用计数。
    clock: Cell<u64>,
}

/// [`LocalImageStore::begin_refresh`] 的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageRefresh {
    /// 正在加载，不需要动作。
    Pending,
    /// 首次加载：派发解码。
    Load,
    /// 已就绪：后台对比版本戳，变了才重新解码。
    Revalidate(FileStamp),
}

impl LocalImageStore {
    fn touch(&self, used: &Cell<u64>) {
        let now = self.clock.get().wrapping_add(1);
        self.clock.set(now);
        used.set(now);
    }

    /// 判断路径是否已经进入缓存生命周期。
    ///
    /// 适用场景：render 只为首次出现的 Markdown 图片投递 AppEvent。示例：Loading -> true。
    pub(crate) fn contains(&self, path: &Path) -> bool {
        self.entries.contains_key(path)
    }

    /// 已缓存条目数（测试与诊断）。
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// 标记路径正在加载，返回是否需要真正派发后台任务。
    ///
    /// 适用场景：多个 Markdown 或 hook 同时引用同图。示例：第二次请求 -> false。
    pub(crate) fn begin_request(&mut self, path: &Path, gallery: bool) -> bool {
        if gallery {
            self.gallery_waiters.insert(path.to_path_buf());
        }
        match self.entries.get(path) {
            Some((LocalImageEntry::Loading | LocalImageEntry::Ready(_), _)) => false,
            Some((LocalImageEntry::Failed(_), _)) | None => {
                self.entries.insert(
                    path.to_path_buf(),
                    (LocalImageEntry::Loading, Cell::new(self.clock.get())),
                );
                true
            }
        }
    }

    /// 显式刷新（例如 Live Panel 重新设置同一路径的图片）：已就绪时返回版本戳，
    /// 由后台对比文件 mtime + 长度决定是否重新解码。
    pub(crate) fn begin_refresh(&mut self, path: &Path) -> ImageRefresh {
        match self.entries.get(path) {
            Some((LocalImageEntry::Loading, _)) => ImageRefresh::Pending,
            Some((LocalImageEntry::Ready(ready), _)) => {
                ImageRefresh::Revalidate(ready.decoded.stamp)
            }
            Some((LocalImageEntry::Failed(_), _)) | None => {
                self.begin_request(path, false);
                ImageRefresh::Load
            }
        }
    }

    /// Forget requests to display decoded images when their gallery closes. Example: close -> late decode only fills the cache.
    pub(crate) fn cancel_gallery_waiters(&mut self) {
        self.gallery_waiters.clear();
    }

    /// 释放一张图片（纹理随条目一起 drop）。
    pub(crate) fn release(&mut self, path: &Path) -> bool {
        self.gallery_waiters.remove(path);
        self.entries.remove(path).is_some()
    }

    /// 合并后台结果并在成功时创建 GUI 纹理。
    ///
    /// 适用场景：`AppEvent::LocalImageLoaded`。示例：RGBA -> Ready。
    pub(crate) fn finish_request(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        result: Result<DecodedLocalImage, String>,
    ) -> bool {
        let gallery = self.gallery_waiters.remove(&path);
        let entry = match result {
            Ok(decoded)
                if decoded.width.max(decoded.height) > ctx.input(|i| i.max_texture_side) =>
            {
                // A valid decoded file can still exceed the active backend's texture limit.
                // Keep a normal load error here so limited backends do not panic during the drain.
                LocalImageEntry::Failed(format!(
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
                LocalImageEntry::Ready(ReadyLocalImage { decoded, texture })
            }
            Err(error) => LocalImageEntry::Failed(error),
        };
        let used = Cell::new(0);
        self.touch(&used);
        self.entries.insert(path.clone(), (entry, used));
        self.evict_over_cap(&path);
        gallery
    }

    /// 超过上限时淘汰最久未用的非加载中条目（`keep` 是刚加入的路径）。
    fn evict_over_cap(&mut self, keep: &Path) {
        while self.entries.len() > MAX_CACHED_IMAGES {
            let victim = self
                .entries
                .iter()
                .filter(|(path, (entry, _))| {
                    path.as_path() != keep && !matches!(entry, LocalImageEntry::Loading)
                })
                .min_by_key(|(_, (_, used))| used.get())
                .map(|(path, _)| path.clone());
            let Some(victim) = victim else {
                break;
            };
            self.entries.remove(&victim);
        }
    }

    /// 返回 GUI Markdown 使用的纹理快照。
    ///
    /// 适用场景：加载完成后装饰 Markdown block。示例：Ready -> Some(ref)。
    pub(crate) fn image_ref(&self, path: &Path) -> Option<LocalImageRef> {
        let (LocalImageEntry::Ready(ready), used) = self.entries.get(path)? else {
            return None;
        };
        self.touch(used);
        Some(LocalImageRef {
            texture_id: ready.texture.id(),
            width: ready.decoded.width,
            height: ready.decoded.height,
        })
    }

    /// 返回 TUI 使用的已解码像素。
    ///
    /// 适用场景：ANSI 半块字符绘制。示例：Ready -> RGBA。
    pub(crate) fn ready(&self, path: &Path) -> Option<&ReadyLocalImage> {
        match self.entries.get(path)? {
            (LocalImageEntry::Ready(ready), used) => {
                self.touch(used);
                Some(ready)
            }
            (LocalImageEntry::Loading | LocalImageEntry::Failed(_), _) => None,
        }
    }

    /// 返回图片加载错误。
    ///
    /// 适用场景：预览显示明确错误。示例：超限 -> 错误字符串。
    pub(crate) fn error(&self, path: &Path) -> Option<&str> {
        match self.entries.get(path)? {
            (LocalImageEntry::Failed(error), _) => Some(error),
            (LocalImageEntry::Loading | LocalImageEntry::Ready(_), _) => None,
        }
    }
}

/// 顶层图片画廊的纯内存状态。
#[derive(Default)]
pub(crate) struct ImageGalleryState {
    /// Dialog dimensions after a desktop resize, in logical points.
    pub window_size: Option<egui::Vec2>,
    /// 本次打开期间收到的图片路径。
    pub paths: Vec<PathBuf>,
    /// 当前显示索引。
    pub current: usize,
    /// 当前图片未切换时到达的新图数量。
    pub unseen: usize,
}

impl ImageGalleryState {
    /// 追加图片并打开画廊，不抢走用户正在查看的当前项。
    ///
    /// 适用场景：连续 `image.show`。示例：已看第 1 张 + 新图 -> 保持第 1 张。
    pub(crate) fn push(&mut self, path: PathBuf) {
        if self.paths.contains(&path) {
            return;
        }
        if !self.paths.is_empty() {
            self.unseen = self.unseen.saturating_add(1);
        }
        self.paths.push(path);
        self.current = self.current.min(self.paths.len().saturating_sub(1));
    }

    /// 切换到相邻图片并清除新图提示。
    ///
    /// 适用场景：左右按钮。示例：最后一张 Next -> 第一张。
    pub(crate) fn move_by(&mut self, delta: isize) {
        let len = self.paths.len();
        if len == 0 {
            return;
        }
        self.current = (self.current as isize + delta).rem_euclid(len as isize) as usize;
        self.unseen = 0;
    }
}

/// 将 Markdown 图片地址解析为本机绝对路径。
///
/// 适用场景：绝对路径或相对当前 Markdown 文件。示例：`docs/a.md + x.png -> docs/x.png`。
pub(crate) fn resolve_markdown_image(markdown_file: &Path, source: &str) -> Option<PathBuf> {
    if source.starts_with("http://")
        || source.starts_with("https://")
        || source.starts_with("data:")
    {
        return None;
    }
    let source = source.strip_prefix("file://").unwrap_or(source);
    let path = PathBuf::from(source);
    let absolute = if path.is_absolute() {
        path
    } else {
        markdown_file.parent()?.join(path)
    };
    Some(absolute.canonicalize().unwrap_or(absolute))
}

/// 读取文件版本戳（后台调用）。
pub(crate) fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok(), meta.len()))
}

/// 有界读取普通文件：拒绝 FIFO / 设备文件（`/dev/zero` 的 len 为 0 却读不完），
/// 并且最多读 `max + 1` 字节，读到超限即报错。返回内容与版本戳。
pub(crate) fn read_regular_file_bounded(
    path: &Path,
    max: u64,
) -> Result<(Vec<u8>, FileStamp), String> {
    let (file, metadata) = open_regular_file(path)?;
    let too_big = || {
        format!(
            "Image exceeds {} MiB: {}",
            max / (1024 * 1024),
            path.display()
        )
    };
    if metadata.len() > max {
        return Err(too_big());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Failed to read {}: {error}", path.display()))?;
    if bytes.len() as u64 > max {
        return Err(too_big());
    }
    Ok((bytes, (metadata.modified().ok(), metadata.len())))
}

/// 只读普通文件的前 `max` 字节（增长中的文件不整读）。
pub(crate) fn read_regular_file_bounded_head(
    path: &Path,
    max: u64,
) -> Result<(Vec<u8>, FileStamp), String> {
    let (file, metadata) = open_regular_file(path)?;
    let mut bytes = Vec::with_capacity(metadata.len().min(max) as usize);
    file.take(max)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Failed to read {}: {error}", path.display()))?;
    Ok((bytes, (metadata.modified().ok(), metadata.len())))
}

/// 打开并确认是普通文件（不阻塞在 FIFO 上）。
fn open_regular_file(path: &Path) -> Result<(File, std::fs::Metadata), String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    // O_NONBLOCK：打开 FIFO 不会阻塞等写端（随后被 is_file 拒绝）；对普通文件无影响。
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options
        .open(path)
        .map_err(|error| format!("Failed to open {}: {error}", path.display()))?;
    // 对已打开的句柄取元数据：与读取的是同一个文件。
    let metadata = file
        .metadata()
        .map_err(|error| format!("Failed to inspect {}: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!("Not a regular file: {}", path.display()));
    }
    Ok((file, metadata))
}

/// 在后台线程读取并解码一张本地图片。
///
/// 适用场景：AppEvent 派发后的 blocking task。示例：PNG -> RGBA8。
pub(crate) fn decode(path: PathBuf) -> Result<DecodedLocalImage, String> {
    let (bytes, stamp) = read_regular_file_bounded(&path, MAX_IMAGE_BYTES)?;
    let reader = ImageReader::new(BufReader::new(Cursor::new(bytes)))
        .with_guessed_format()
        .map_err(|error| format!("Failed to detect {}: {error}", path.display()))?;
    let image = reader
        .decode()
        .map_err(|error| format!("Failed to decode {}: {error}", path.display()))?;
    if image.width() > MAX_IMAGE_DIMENSION || image.height() > MAX_IMAGE_DIMENSION {
        return Err(format!("Image exceeds 4096x4096: {}", path.display()));
    }
    let rgba = image.into_rgba8();
    Ok(DecodedLocalImage {
        path,
        width: rgba.width() as usize,
        height: rgba.height() as usize,
        rgba: Arc::new(rgba.into_raw()),
        stamp,
    })
}

/// 文件版本戳与 `known` 不同时重新解码；相同返回 `None`。
pub(crate) fn decode_if_changed(
    path: PathBuf,
    known: FileStamp,
) -> Option<Result<DecodedLocalImage, String>> {
    if file_stamp(&path) == Some(known) {
        return None;
    }
    Some(decode(path))
}

#[cfg(test)]
#[path = "local_image_test.rs"]
mod tests;
