//! 一个编好的 ```` ```typst ```` 块 [`TypstDoc`]（Typst 的分页文档）与编译失败 [`TypstError`]，以及它在
//! `math_service` 里的排版设置（线程 `typst`，每块一份独立文档：键不沿文档链）。
//!
//! 多页（块里写了 `#pagebreak()`）：全部页从上到下叠放，页间留 [`PAGE_GAP_PT`]，每页水平居中；
//! 页面默认随内容大小（`typst_world`），所以只有显式分页才会出现多页，叠放就是作者要的全部内容。
//!
//! 光栅（[`TypstDoc::render`]）：每页 `typst_render::render`，像素比 = 每 Typst pt 的 egui point 数 ×
//! 物理像素比，得到 tiny-skia 的预乘 RGBA，交给 `math_raster` 原样上传成纹理（每页一层）。

use crate::workspace::figure_block::Figure;
use crate::workspace::math_raster::{RasterItem, next_item_id};
use crate::workspace::math_service::{MathJob, Typeset, TypesetResult};
use crate::workspace::typst_worker::TypstWorker;
use eframe::egui::Vec2;
use std::sync::Arc;
use typst_layout::PagedDocument;
use typst_render::RenderOptions;

/// 多页叠放时页与页之间的空隙（Typst pt）。
pub(crate) const PAGE_GAP_PT: f64 = 10.0;

/// 错误框里最多列出的诊断条数（其余只计数）。
const SHOWN_DIAGNOSTICS: usize = 3;

/// 一个编好的 Typst 块。
#[derive(Debug)]
pub(crate) struct TypstDoc {
    /// 纹理归属 id（与公式、TikZ 图共用计数器 `math_raster::next_item_id`）。
    pub(crate) id: u64,
    /// Typst 的分页文档（每页一个 frame）。
    document: PagedDocument,
    /// 编译警告（悬停时显示），例如 `warning: unknown font family: noto sans (line 1, col 12)`。
    pub(crate) warnings: Vec<String>,
    /// 全部页内容的哈希：两次结果相同时沿用旧结果（纹理随之保留）。
    fingerprint: u128,
}

/// 一页光栅好的像素。
pub(crate) struct PagePixels {
    /// 左上角相对块左上角的物理像素偏移。
    pub(crate) offset_px: [i32; 2],
    /// 宽高（物理像素）。
    pub(crate) size_px: [u32; 2],
    /// 预乘 RGBA8（tiny-skia 的存储格式）。
    pub(crate) rgba: Vec<u8>,
}

impl TypstDoc {
    /// 包装编好的文档并分配 id。示例：`$x$` 的文档 -> 一页、`warnings` 为空。
    pub(crate) fn new(document: PagedDocument, warnings: Vec<String>) -> TypstDoc {
        TypstDoc {
            id: next_item_id(),
            fingerprint: typst::utils::hash128(document.pages()),
            document,
            warnings,
        }
    }

    /// 叠放后的大小（Typst pt）：最宽页的宽，全部页高加页间空隙。
    /// 示例：两页 40×10、60×12 -> `(60, 32)`。
    pub(crate) fn size_pt(&self) -> (f64, f64) {
        let pages = self.document.pages();
        let width = pages
            .iter()
            .map(|page| page.frame.width().to_pt())
            .fold(0.0, f64::max);
        let height = pages
            .iter()
            .map(|page| page.frame.height().to_pt())
            .sum::<f64>()
            + PAGE_GAP_PT * pages.len().saturating_sub(1) as f64;
        (width, height)
    }

    /// 每页在像素比 `pixel_per_pt` 下的像素尺寸（与 `typst_render::render` 的取整相同，至少 1）。
    /// 示例：一页 40×10 pt、`pixel_per_pt = 3` -> `[[120, 30]]`。
    pub(crate) fn page_sizes_px(&self, pixel_per_pt: f32) -> Vec<[u32; 2]> {
        let px = |pt: f64| (pixel_per_pt * pt as f32).round().max(1.0) as u32;
        self.document
            .pages()
            .iter()
            .map(|page| {
                [
                    px(page.frame.width().to_pt()),
                    px(page.frame.height().to_pt()),
                ]
            })
            .collect()
    }

    /// 光栅全部页（worker 上调用）：每页 `typst_render::render`，透明底的预乘 RGBA；页从上到下叠放、
    /// 水平居中，页间空隙 [`PAGE_GAP_PT`]。示例：`$x$`、`pixel_per_pt = 3` -> 一页，偏移 `[0, 0]`。
    pub(crate) fn render(&self, pixel_per_pt: f32) -> Vec<PagePixels> {
        let options = RenderOptions {
            pixel_per_pt: f64::from(pixel_per_pt).into(),
            render_bleed: false,
        };
        let gap = (pixel_per_pt * PAGE_GAP_PT as f32).round() as i32;
        let pixmaps: Vec<_> = self
            .document
            .pages()
            .iter()
            .map(|page| typst_render::render(page, &options))
            .collect();
        let widest = pixmaps.iter().map(|p| p.width()).max().unwrap_or(0);
        let mut top = 0;
        let mut out = Vec::with_capacity(pixmaps.len());
        for pixmap in pixmaps {
            let size_px = [pixmap.width(), pixmap.height()];
            let left = ((widest - size_px[0]) / 2) as i32;
            out.push(PagePixels {
                offset_px: [left, top],
                size_px,
                rgba: pixmap.take(),
            });
            top += size_px[1] as i32 + gap;
        }
        out
    }
}

impl Typeset for TypstDoc {
    const THREAD: &'static str = "typst";
    /// 每块是一份独立文档：键只看块体，前面的块变了不重编后面的。
    const CHAINED: bool = false;
    type Error = TypstError;
    type Worker = TypstWorker;

    /// 示例：-> 解析内嵌字体、建标准库后的 worker。
    fn start() -> Result<TypstWorker, Arc<str>> {
        Ok(TypstWorker::start())
    }

    /// 示例：`[$x$, 坏块]` -> `[Ok(doc), Err(error)]`。
    fn typeset(worker: &mut TypstWorker, job: &MathJob) -> Vec<(u64, TypesetResult<TypstDoc>)> {
        worker.typeset(job)
    }

    /// 示例：同一块体编两次 -> `true`。
    fn same(&self, other: &TypstDoc) -> bool {
        self.fingerprint == other.fingerprint
    }

    /// 示例：`d.id()` -> `d.id`。
    fn id(&self) -> u64 {
        self.id
    }
}

impl Figure for TypstDoc {
    const FENCE: &'static str = "typst";
    const LABEL: &'static str = "Typst figure";

    /// 示例：一页 40×10 pt、`scale = 1.5` -> `(60, 15)`。
    fn extent(&self, scale: f32) -> Vec2 {
        let (width, height) = self.size_pt();
        Vec2::new(width as f32, height as f32) * scale
    }

    /// 参考点是块的左上角。示例：-> 0。
    fn anchor(&self, _scale: f32) -> f32 {
        0.0
    }

    /// 示例：-> `RasterItem::Typst(doc)`。
    fn raster_item(item: &Arc<TypstDoc>) -> RasterItem {
        RasterItem::Typst(item.clone())
    }

    /// 示例：一条未知字体警告 -> `["warning: unknown font family: …"]`。
    fn hover_notes(&self) -> &[String] {
        &self.warnings
    }
}

/// Typst 编译诊断里的一条（错误或警告）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TypstDiagnostic {
    /// Typst 的消息。示例：`unknown variable: foo`。
    pub(crate) message: String,
    /// Typst 的提示（`hint: …`）。
    pub(crate) hints: Vec<String>,
    /// 块内 1 起的行号与列号（字符）；诊断不指向块体时 `None`。
    pub(crate) at: Option<(usize, usize)>,
}

impl TypstDiagnostic {
    /// 一行：`消息 (line L, col C)`。示例：`unknown variable: foo (line 2, col 4)`。
    pub(crate) fn line(&self) -> String {
        match self.at {
            Some((line, column)) => format!("{} (line {line}, col {column})", self.message),
            None => self.message.clone(),
        }
    }
}

/// 一个块编不出来：Typst 的错误，或超时 / 内部错误（没有位置）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TypstError {
    /// 错误（至少一条）。
    pub(crate) errors: Vec<TypstDiagnostic>,
}

impl TypstError {
    /// 没有位置的一条错误（超时、内部错误）。示例：`plain("internal error")`。
    pub(crate) fn plain(message: impl Into<String>) -> TypstError {
        TypstError {
            errors: vec![TypstDiagnostic {
                message: message.into(),
                hints: Vec::new(),
                at: None,
            }],
        }
    }

    /// 错误框正文：每条错误 `error: 消息`、`hint: …`、块内 `line L, col C`，最多
    /// [`SHOWN_DIAGNOSTICS`] 条，多的计数。
    /// 示例：`#foo` -> `"error: unknown variable: foo\nline 1, col 2"`。
    pub(crate) fn message(&self) -> String {
        let mut lines = Vec::new();
        for error in self.errors.iter().take(SHOWN_DIAGNOSTICS) {
            lines.push(format!("error: {}", error.message));
            lines.extend(error.hints.iter().map(|hint| format!("hint: {hint}")));
            if let Some((line, column)) = error.at {
                lines.push(format!("line {line}, col {column}"));
            }
        }
        let more = self.errors.len().saturating_sub(SHOWN_DIAGNOSTICS);
        if more > 0 {
            lines.push(format!(
                "… {more} more error{}",
                if more == 1 { "" } else { "s" }
            ));
        }
        lines.join("\n")
    }
}
