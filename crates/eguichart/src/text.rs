//! 文字：布局测量与绘制共用 egui 字体。
//!
//! G2 用 canvas `measureText` 量文字：宽度是字形前进宽度之和，高度是 `"|ÉqÅ"` 的上下包围
//! （约 1.15 em）加描边宽度。布局里的文字框高度按 [`TextMetrics`] 换算，宽度取 egui 实测。

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontFamily, FontId, Galley};
use std::sync::Arc;
use vizshape::geom::{Font, FontSize};
use vizshape::metrics::Metrics;

/// 粗体字族名：宿主注册了这个字族时标题等粗体文字用它，否则用双绘近似粗体。
pub const BOLD_FAMILY: &str = "eguichart-bold";

/// 文字框高度的换算（G2 `getBBox().height` ≈ `fontSize × line_ratio + line_offset`）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextMetrics {
    /// 每 px 字号的行高。
    pub line_ratio: f32,
    /// 额外高度（G2 文字的描边宽度 1）。
    pub line_offset: f32,
}

impl Default for TextMetrics {
    /// 浏览器里 sans-serif 的近似值（12px 文字框约 15px）。
    fn default() -> Self {
        TextMetrics {
            line_ratio: 1.17,
            line_offset: 1.0,
        }
    }
}

impl TextMetrics {
    /// G2 集成测试快照所用 node 环境的文字度量（12px → 23px，16px → 31px），对照快照时用。
    pub const G2_NODE: TextMetrics = TextMetrics {
        line_ratio: 1.8333,
        line_offset: 1.0,
    };

    /// 文字框高度。
    pub fn height(&self, size: f32) -> f32 {
        (size * self.line_ratio + self.line_offset).ceil()
    }
}

/// 文字排版接口（egui `Context` 实现；离屏渲染同一套）。
pub trait Fonts {
    /// 单行排版。
    fn galley(&self, text: &str, size: f32, bold: bool, color: Color32) -> Arc<Galley>;
    /// 带前导空白的单行排版（[`crate::tip_text`] 拼数字用：前导空白定下第一个字形的亚像素档）。
    /// `leading_px` 是物理像素。不支持的实现返回 `None`（调用方退回整段排版）。
    ///
    /// 例：`galley_lead("7", 12.0, false, PLACEHOLDER, 0.5)` → 字形在第 2 个亚像素档的 galley。
    fn galley_lead(
        &self,
        text: &str,
        size: f32,
        bold: bool,
        color: Color32,
        leading_px: f32,
    ) -> Option<Arc<Galley>> {
        let _ = (text, size, bold, color, leading_px);
        None
    }
    /// 是否有真正的粗体字族。
    fn has_bold(&self) -> bool;
    /// 图片纹理（[`crate::image::texture`]）；没有纹理系统时没有图片。
    fn image(&self, src: &str, store: Option<&termchart::image::ImageStore>) -> crate::image::Tex {
        let _ = (src, store);
        crate::image::Tex::Missing
    }
    /// 把一张预乘图像交给纹理系统（CPU 路径的像素场、超大图的光栅）；没有纹理系统时 `None`。
    /// 句柄释放时纹理随之释放（egui 在这一帧画完之后才真正删除）。
    fn texture(&self, name: &str, image: egui::ColorImage) -> Option<egui::TextureHandle> {
        let _ = (name, image);
        None
    }
    /// 读字体图集（GPU 后端给文字阴影光栅遮罩用；`f` 拿到图集图像）。没有字体图集时返回 `false`。
    fn with_font_atlas(&self, f: &mut dyn FnMut(&egui::ColorImage)) -> bool {
        let _ = f;
        false
    }
}

impl Fonts for egui::Context {
    fn galley(&self, text: &str, size: f32, bold: bool, color: Color32) -> Arc<Galley> {
        let family = if bold && self.has_bold() {
            FontFamily::Name(BOLD_FAMILY.into())
        } else {
            FontFamily::Proportional
        };
        let mut job = LayoutJob::default();
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: FontId::new(size.max(1.0), family),
                color,
                ..Default::default()
            },
        );
        job.wrap.max_width = f32::INFINITY;
        self.fonts_mut(|f| f.layout_job(job))
    }

    fn galley_lead(
        &self,
        text: &str,
        size: f32,
        bold: bool,
        color: Color32,
        leading_px: f32,
    ) -> Option<Arc<Galley>> {
        let family = if bold && self.has_bold() {
            FontFamily::Name(BOLD_FAMILY.into())
        } else {
            FontFamily::Proportional
        };
        let mut job = LayoutJob::default();
        // 前导空白按逻辑点给，egui 排版时乘 ppp 加到光标上（物理像素），决定第一个字形的亚像素档。
        job.append(
            text,
            leading_px / self.pixels_per_point(),
            TextFormat {
                font_id: FontId::new(size.max(1.0), family),
                color,
                ..Default::default()
            },
        );
        job.wrap.max_width = f32::INFINITY;
        Some(self.fonts_mut(|f| f.layout_job(job)))
    }

    fn has_bold(&self) -> bool {
        self.fonts(|f| {
            f.definitions()
                .families
                .contains_key(&FontFamily::Name(BOLD_FAMILY.into()))
        })
    }

    fn image(&self, src: &str, store: Option<&termchart::image::ImageStore>) -> crate::image::Tex {
        crate::image::texture(self, src, store)
    }

    fn texture(&self, name: &str, image: egui::ColorImage) -> Option<egui::TextureHandle> {
        Some(self.load_texture(name, image, egui::TextureOptions::LINEAR))
    }
    fn with_font_atlas(&self, f: &mut dyn FnMut(&egui::ColorImage)) -> bool {
        self.fonts(|fv| f(&fv.image()));
        true
    }
}

/// 布局用的量尺：文字宽度（egui 实测）与文字框高度（G2 度量）。
pub struct Measure<'a> {
    /// 字体。
    pub fonts: &'a dyn Fonts,
    /// 文字框度量。
    pub metrics: TextMetrics,
}

impl Measure<'_> {
    /// 文字宽度。
    pub fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let g = self.fonts.galley(text, size, bold, Color32::PLACEHOLDER);
        let w = g.rect.width();
        if bold && !self.fonts.has_bold() {
            w + size * 0.05
        } else {
            w
        }
    }

    /// 文字框高度（单行）。
    pub fn height(&self, size: f32) -> f32 {
        self.metrics.height(size)
    }

    /// 文字框（宽、高）；`\n` 分行。
    pub fn size(&self, text: &str, size: f32, bold: bool) -> (f32, f32) {
        let lines: Vec<&str> = text.split('\n').collect();
        let w = lines
            .iter()
            .map(|l| self.width(l, size, bold))
            .fold(0.0, f32::max);
        let h = self.height(size) + (lines.len().saturating_sub(1)) as f32 * size * 1.2;
        (w, h)
    }

    /// 截断到 `max` 宽，超出时以 `…` 结尾（G2 axis `labelAutoEllipsis`；算法是 vizshape
    /// [`Metrics::ellipsis`] 的二分，常规字重）。
    ///
    /// 示例：`ellipsis("a-very-long-label", 12.0, 40.0) -> "a-ve…"`（取决于字体）。
    pub fn ellipsis(&self, text: &str, size: f32, max: f32) -> String {
        Metrics::ellipsis(self, text, font(size, false), f64::from(max))
    }

    /// 按宽度折行（G2 `wordWrap`；算法是 vizshape [`Metrics::wrap`]，常规字重）。
    ///
    /// 示例：`wrap("ab cd ef", 12.0, 30.0) -> ["ab cd", "ef"]`（取决于字体）。
    pub fn wrap(&self, text: &str, size: f32, max: f32) -> Vec<String> {
        Metrics::wrap(self, text, font(size, false), f64::from(max))
    }
}

/// egui 像素字号 → vizshape 字体（`f32` 无损放进 [`FontSize`]）。
///
/// 示例：`font(12.0, true)` -> `Font { size: 12px, bold: true }`。
pub fn font(size: f32, bold: bool) -> Font {
    Font {
        size: FontSize::px(f64::from(size)),
        bold,
    }
}

/// 组件（vizcomp）经它量文字：宽度是 egui 实测（[`Measure::width`]，`f32`），行高是 G2 文字框高度
/// （[`Measure::height`]）。字号取回 `f32` 是精确的（[`font`] 放进去的就是 `f32`）。
impl Metrics for Measure<'_> {
    /// 示例：`text_width("abc", font(12.0, false))` -> egui 实测宽（如 19.0）。
    fn text_width(&self, text: &str, font: Font) -> f64 {
        f64::from(self.width(text, font.size.get() as f32, font.bold))
    }

    /// 示例：12px、默认度量 -> `ceil(12 × 1.17 + 1) = 16`。
    fn line_height(&self, font: Font) -> f64 {
        f64::from(self.height(font.size.get() as f32))
    }
}
