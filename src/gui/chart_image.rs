//! 图表引用的图片（image mark、图形树 `image`、图例图片标记、词云遮罩）的宿主侧加载。
//!
//! `eguichart` 不做 IO：绘制后 [`eguichart::Chart::image_sources`] 列出还缺的地址。事件流：
//! - 绘制路径用 [`ChartImages::wanted`] 过滤出还没派发（或已就绪但这张图表还没拿到）的地址，作为命令
//!   经 `AppEvent` 投递；
//! - 处理函数 [`ChartImages::request`]：已就绪的直接交给图表（只插入 `Arc`），新地址标记加载中并返回，
//!   由调用方解析路径（[`resolve`]）并派发后台 [`load`]；
//! - 后台读文件并建 [`LoadedImage`]（PNG 在后台解码），完成后投递结果事件，处理函数 [`ChartImages::finish`]
//!   只合并，再交给需要它的图表。
//!
//! 支持本地路径（绝对、相对 Markdown 文件 / 面板基准文件、`file://`）；`data:` URI 由图表自己解码。
//! 远程 URL：应用没有通用的后台 HTTP 获取，跳过（标记失败，不重复请求）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use termchart::image::LoadedImage;

/// 一个地址的加载状态。
#[derive(Clone)]
enum Slot {
    Loading,
    Ready(LoadedImage),
    Failed,
}

/// 一组图表共用的图片缓存（一个文档 / 一个面板块）。
#[derive(Default)]
pub(crate) struct ChartImages {
    slots: HashMap<String, Slot>,
}

impl std::fmt::Debug for ChartImages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChartImages")
            .field("count", &self.slots.len())
            .finish()
    }
}

impl ChartImages {
    /// 绘制路径：图表报告缺的地址里，需要投递命令的（没派发过，或已就绪但图表还没拿到）。
    ///
    /// 适用场景：每次绘制图表后。示例：加载中 / 失败的地址 -> 不再投递。
    pub(crate) fn wanted(&self, missing: Vec<String>) -> Vec<String> {
        missing
            .into_iter()
            .filter(|src| matches!(self.slots.get(src), None | Some(Slot::Ready(_))))
            .collect()
    }

    /// 处理函数：已就绪的交给 `chart`，新地址标记加载中并返回（调用方派发后台加载）。
    ///
    /// 适用场景：图表命令 `LoadImages`。示例：同一地址两次请求 -> 只返回一次。
    pub(crate) fn request(
        &mut self,
        srcs: Vec<String>,
        mut chart: Option<&mut eguichart::Chart>,
    ) -> Vec<String> {
        let mut fresh = Vec::new();
        for src in srcs {
            match self.slots.get(&src) {
                None => {
                    self.slots.insert(src.clone(), Slot::Loading);
                    fresh.push(src);
                }
                Some(Slot::Ready(image)) => {
                    if let Some(chart) = chart.as_deref_mut() {
                        chart.provide_loaded_image(&src, image.clone());
                    }
                }
                Some(Slot::Loading | Slot::Failed) => {}
            }
        }
        fresh
    }

    /// 合并后台结果；返回就绪的图片（调用方交给缺它的图表）。
    pub(crate) fn finish(
        &mut self,
        src: &str,
        result: Result<LoadedImage, String>,
    ) -> Option<LoadedImage> {
        let slot = match result {
            Ok(image) => Slot::Ready(image),
            Err(_) => Slot::Failed,
        };
        self.slots.insert(src.to_string(), slot.clone());
        match slot {
            Slot::Ready(image) => Some(image),
            Slot::Loading | Slot::Failed => None,
        }
    }

    /// 把全部已就绪图片交给新建的图表（主题切换重建后不闪一帧空图）。
    pub(crate) fn provide_ready(&self, chart: &mut eguichart::Chart) {
        for (src, slot) in &self.slots {
            if let Slot::Ready(image) = slot {
                chart.provide_loaded_image(src, image.clone());
            }
        }
    }
}

/// 交给缺 `src` 的图表（图表绘制后才知道自己缺哪些地址）。
pub(crate) fn provide_if_missing(chart: &mut eguichart::Chart, src: &str, image: &LoadedImage) {
    if chart.image_sources().iter().any(|missing| missing == src) {
        chart.provide_loaded_image(src, image.clone());
    }
}

/// 图片地址解析成本机绝对路径；远程 URL 与 `data:` 返回 `None`。
///
/// 适用场景：相对 Markdown 文件。示例：`docs/a.md + img/x.png -> docs/img/x.png`。
pub(crate) fn resolve(base_file: Option<&Path>, src: &str) -> Option<PathBuf> {
    let src = src.trim();
    if src.is_empty()
        || src.starts_with("http://")
        || src.starts_with("https://")
        || src.starts_with("//")
        || src.starts_with("data:")
    {
        return None;
    }
    let path = PathBuf::from(src.strip_prefix("file://").unwrap_or(src));
    if path.is_absolute() {
        return Some(path);
    }
    Some(base_file?.parent()?.join(path))
}

/// 后台读取并建图片（PNG 解码出像素，其余格式保留编码数据，由 eguichart 后台解码）。
///
/// 适用场景：`spawn_blocking`。示例：超过 20 MiB -> `Err`。
pub(crate) fn load(path: &Path) -> Result<LoadedImage, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("Failed to inspect {}: {error}", path.display()))?;
    if metadata.len() > crate::gui::local_image::MAX_IMAGE_BYTES {
        return Err(format!("Image exceeds 20 MiB: {}", path.display()));
    }
    let bytes = std::fs::read(path)
        .map_err(|error| format!("Failed to read {}: {error}", path.display()))?;
    LoadedImage::from_bytes(bytes).map_err(|error| error.to_string())
}
