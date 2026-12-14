//! 编好的文档 -> 协议的页：页尺寸（Typst pt），以及按需要的 typst-render 预乘 RGBA。
//!
//! 像素比 = `scale × ppp`（f32 相乘，与 gsdv 估算像素尺寸时一样），每页一张透明底的 tiny-skia 图；
//! 多页怎么叠放由 gsdv 决定（这里只按页序给出）。

use crate::compile::Compiled;
use typst_protocol::{Page, Request};
use typst_render::RenderOptions;

/// 全部页的总像素上限：超过时不渲染（gsdv 只请求 16 Mpx 以内的，这是防坏请求的兜底）。
const MAX_PIXELS: u64 = 64 << 20;

/// 文档的页：只编译的请求只给尺寸；要像素时逐页 `typst_render::render`。像素超过 [`MAX_PIXELS`]
/// 时 `Err(说明)`。
/// 示例：`$x$`、`scale = 1.5, ppp = 2` -> 一页，`width_px = round(3 × width_pt)`。
pub(crate) fn pages(compiled: &Compiled, request: &Request) -> Result<Vec<Page>, String> {
    let pages = compiled.document.pages();
    if !request.renders() {
        return Ok(pages
            .iter()
            .map(|page| Page {
                width_pt: page.frame.width().to_pt(),
                height_pt: page.frame.height().to_pt(),
                width_px: 0,
                height_px: 0,
                rgba: Vec::new(),
            })
            .collect());
    }
    let pixel_per_pt = request.scale * request.ppp;
    let pixels: u64 = pages
        .iter()
        .map(|page| {
            let px = |pt: f64| (pixel_per_pt * pt as f32).round().max(1.0) as u64;
            px(page.frame.width().to_pt()) * px(page.frame.height().to_pt())
        })
        .sum();
    if pixels > MAX_PIXELS {
        return Err(format!(
            "rendering needs {pixels} px, more than the sidecar's {MAX_PIXELS} px limit"
        ));
    }
    let options = RenderOptions {
        pixel_per_pt: f64::from(pixel_per_pt).into(),
        render_bleed: false,
    };
    Ok(pages
        .iter()
        .map(|page| {
            let pixmap = typst_render::render(page, &options);
            Page {
                width_pt: page.frame.width().to_pt(),
                height_pt: page.frame.height().to_pt(),
                width_px: pixmap.width(),
                height_px: pixmap.height(),
                rgba: pixmap.take(),
            }
        })
        .collect())
}
