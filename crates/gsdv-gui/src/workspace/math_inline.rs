//! 行内公式在 egui 文字排版里的占位（strut）与叠加绘制。
//!
//! egui 0.38 没有行内对象，所以每条排好的行内公式在 `LayoutJob` 里是一个字符 [`STRUT_CHAR`]
//! （U+0091，C1 控制字符），字体族 [`STRUT_FAMILY`] 不含任何字体：
//!
//! - epaint 不为控制字符询问字体 provider（`font_provider.rs` 的 `is_control`），也就不会被
//!   eframe 的系统字体 provider 找到某个系统字体；没有字体的族把字符交给 Lowest 优先级的
//!   [`strut_rasterizer`]，它返回 1×1 透明位图、前进量 = 请求的字号（物理像素）。于是
//!   `FontId::new(宽, 族)` 的字号就是这个字符的宽度（point），折行时它像一个字母（不与后面的 `。`
//!   断开，前后是汉字时照常可断）。U+FFFC 不行：系统字体里有它，前进量为 0。
//! - 族没有字体时行高默认是 1.2 × 字号（这里字号是宽度），所以 strut 段必须显式设 `line_height`：
//!   正文行高加上公式高 / 深超出正文 ascent / descent 的两倍（[`strut_line_height`]）；
//!   含公式的段落里所有段 `valign = Center`，行高变大时正文基线居中，公式上下都放得下。
//! - 画完 `Label` 后 [`paint_struts`] 按 strut 字形的位置算出每条公式的参考点（基线左端）：
//!   x 取字形位置；基线按 epaint 的公式（`text_layout.rs` `galley_from_rows`）从正文字体的
//!   ascent / 行高推出，与同一行正文字形的基线相同。

use crate::workspace::math_paint::{self, Formula, FormulaSource, MathPaint};
use eframe::egui::{
    self, Align, Color32, ColorImage, FontFamily, FontId, Galley, GlyphBitmap, GlyphRasterizer,
    Painter, Pos2, RasterizedGlyph, TextFormat, Ui, text::LayoutJob,
};
use std::sync::Arc;

/// strut 字符：C1 控制字符 PRIVATE USE ONE。
pub const STRUT_CHAR: char = '\u{91}';

/// strut 字体族名（不含任何字体）。
pub const STRUT_FAMILY: &str = "texmath-strut";

/// strut 宽度的量化步长（point）：字号进入字形缓存的键，量化避免缓存条目随宽度无限增长。
const WIDTH_STEP: f32 = 1.0 / 8.0;

/// strut 字体族。示例：`strut_family()` -> `FontFamily::Name("texmath-strut")`。
pub fn strut_family() -> FontFamily {
    FontFamily::Name(STRUT_FAMILY.into())
}

/// 给 strut 字符出字形的 Lowest 优先级光栅器：只认 [`STRUT_FAMILY`] 里的 [`STRUT_CHAR`]，
/// 返回 1×1 透明位图（0×0 会被字形图集拒绝），前进量 = 请求字号（物理像素）。在 app 启动时装一次。
/// 示例：`ctx.add_glyph_rasterizer(strut_rasterizer())`；之后字号 37.25 的 strut 前进 37.25 pt。
pub fn strut_rasterizer() -> GlyphRasterizer {
    GlyphRasterizer::new("gsdv::texmath-strut", |request| {
        let ours =
            matches!(request.family, FontFamily::Name(name) if name.as_ref() == STRUT_FAMILY);
        if !ours || request.cluster.chars().ne([STRUT_CHAR]) {
            return None;
        }
        Some(RasterizedGlyph {
            bitmap: GlyphBitmap {
                image: ColorImage::filled([1, 1], Color32::TRANSPARENT),
                offset_px: egui::Vec2::ZERO,
                is_color: false,
            },
            advance_px: request.font_size_px,
        })
    })
}

/// 把公式宽度量化成 strut 字号（point）：四舍五入到 1/8 pt，至少一步。
/// 示例：`37.3` -> `37.25`；`0.0` -> `0.125`。
pub fn strut_width(width: f32) -> f32 {
    ((width / WIDTH_STEP).round() * WIDTH_STEP).max(WIDTH_STEP)
}

/// 正文字体的纵向度量（取自 epaint 排出的字形，与正文段使用同一字体族与字号）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BodyMetrics {
    /// 主字体 ascent（point）。
    pub(crate) ascent: f32,
    /// 主字体行高（point），没有显式 `line_height` 的正文字形的行高。
    pub(crate) height: f32,
}

/// 量正文字体：排一个 `x` 读字形的 ascent 与行高（egui 的排版缓存让它每帧几乎免费）。
/// 示例：`body_metrics(&ctx, FontId::proportional(15.0))` -> `{ ascent: 14.0, height: 18.0 }` 一类的值。
pub(crate) fn body_metrics(ctx: &egui::Context, font_id: FontId) -> BodyMetrics {
    let galley = ctx.fonts_mut(|fonts| fonts.layout_no_wrap("x".into(), font_id, Color32::WHITE));
    galley
        .rows
        .first()
        .and_then(|row| row.glyphs.first())
        .map_or(
            BodyMetrics {
                ascent: 0.0,
                height: galley.size().y,
            },
            |glyph| BodyMetrics {
                ascent: glyph.font_ascent,
                height: glyph.font_height,
            },
        )
}

/// strut 的行高：正文行高，加上公式在基线上下超出正文 ascent / descent 的较大者的两倍
/// （行内各段 `valign = Center`，多出的高度上下平分）。
/// 示例：正文 `{ascent 14, height 18}`、公式高 20 深 2 -> `18 + 2 × max(6, -2)` = 30。
pub(crate) fn strut_line_height(body: BodyMetrics, height: f32, depth: f32) -> f32 {
    let descent = body.height - body.ascent;
    body.height + 2.0 * (height - body.ascent).max(depth - descent).max(0.0)
}

/// 一个 strut 对应的公式与画法（按在 `LayoutJob` 里出现的顺序记录）。
pub(crate) struct Strut<'s> {
    /// 排好的公式。
    pub(crate) formula: Arc<Formula>,
    /// 公式的源码与序号（悬停、复制）。
    pub(crate) source: FormulaSource<'s>,
    /// 每 TeX pt 的 egui point 数（正文字号 / 10）。
    pub(crate) scale: f32,
    /// 所在段落正文字体的度量（推基线用）。
    pub(crate) body: BodyMetrics,
    /// 公式颜色（同所在文字）。
    pub(crate) color: Color32,
}

/// 在 `job` 末尾加一个 strut 段：字号 = 量化后的公式宽度，行高按公式高深算，`valign = Center`。
/// 示例：宽 21.3pt 的 `x^2` -> 段 `"\u{91}"`，`FontId(21.25, texmath-strut)`。
pub(crate) fn append_strut(job: &mut LayoutJob, strut: &Strut<'_>) {
    let size = strut.formula.size(strut.scale);
    let format = TextFormat {
        font_id: FontId::new(strut_width(size.width), strut_family()),
        line_height: Some(strut_line_height(strut.body, size.height, size.depth)),
        valign: Align::Center,
        color: Color32::TRANSPARENT,
        ..Default::default()
    };
    let mut buf = [0u8; 4];
    job.append(STRUT_CHAR.encode_utf8(&mut buf), 0.0, format);
}

/// 一个 strut 字形对应的公式参考点（基线左端），相对 galley 原点；`ppp` 用于与 epaint 相同的像素取整。
/// 基线：`row.pos.y + round(ascent + 0.5 × (行高 - 正文行高))`，即同一行正文字形（无显式行高、
/// `valign = Center`）的基线。
/// 示例：行 `pos.y = 20`、行高 30，正文 `{14, 18}`、ppp 1 -> `y = 20 + 20 = 40`。
pub(crate) fn strut_reference(
    row_pos: Pos2,
    row_height: f32,
    glyph_x: f32,
    body: BodyMetrics,
    ppp: f32,
) -> Pos2 {
    let round = |v: f32| (v * ppp).round() / ppp;
    let baseline = round(body.ascent + 0.5 * (row_height - body.height));
    Pos2::new(row_pos.x + glyph_x, row_pos.y + baseline)
}

/// 在 `origin`（galley 画在屏幕上的原点）为每个 strut 画它的公式：第 n 个 [`STRUT_CHAR`] 字形对应
/// `struts[n]`。参考点由 `paint_formula` 取整到物理像素（公式与正文一样落在像素格上）。
/// `painter` 决定裁剪（表格单元格用裁到格子的 painter），`ui` 给悬停与点击。
/// 示例：`a $x^2$ b` 排成一行 -> 在 `a ` 之后画 `x^2`，`x` 的底边在正文基线上。
pub(crate) fn paint_struts(
    ui: &Ui,
    painter: &Painter,
    math: &MathPaint<'_>,
    origin: Pos2,
    galley: &Galley,
    struts: &[Strut<'_>],
) {
    if struts.is_empty() {
        return;
    }
    let ppp = painter.pixels_per_point();
    let mut next = struts.iter();
    for row in &galley.rows {
        for glyph in row.glyphs.iter().filter(|glyph| glyph.chr == STRUT_CHAR) {
            let Some(strut) = next.next() else {
                return;
            };
            let at = strut_reference(row.pos, row.size.y, glyph.pos.x, strut.body, ppp);
            math_paint::paint_formula(
                ui,
                painter,
                math,
                &strut.formula,
                origin + at.to_vec2(),
                strut.scale,
                strut.color,
                strut.source,
            );
        }
    }
}

#[cfg(test)]
#[path = "math_inline_test.rs"]
mod tests;
