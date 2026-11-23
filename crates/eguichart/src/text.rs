//! 文字：布局测量与绘制共用 egui 字体。
//!
//! G2 用 canvas `measureText` 量文字：宽度是字形前进宽度之和，高度是 `"|ÉqÅ"` 的上下包围
//! （约 1.15 em）加描边宽度。布局里的文字框高度按 [`TextMetrics`] 换算，宽度取 egui 实测。

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontFamily, FontId, Galley};
use std::sync::Arc;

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

    /// 截断到 `max` 宽，超出时以 `…` 结尾（G2 axis `labelAutoEllipsis`）。
    pub fn ellipsis(&self, text: &str, size: f32, max: f32) -> String {
        if self.width(text, size, false) <= max {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let s: String = chars[..mid].iter().collect::<String>() + "…";
            if self.width(&s, size, false) <= max {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        chars[..lo].iter().collect::<String>() + "…"
    }

    /// 按宽度折行（G2 `wordWrap`）：空格处断开，中文字之间可以断开，超长词硬断。
    pub fn wrap(&self, text: &str, size: f32, max: f32) -> Vec<String> {
        let mut out = Vec::new();
        for para in text.split('\n') {
            let mut line = String::new();
            let mut tokens: Vec<String> = Vec::new();
            let mut word = String::new();
            for ch in para.chars() {
                if ch == ' ' {
                    word.push(ch);
                    tokens.push(std::mem::take(&mut word));
                } else if (ch as u32) > 0x2E80 {
                    if !word.is_empty() {
                        tokens.push(std::mem::take(&mut word));
                    }
                    tokens.push(ch.to_string());
                } else {
                    word.push(ch);
                }
            }
            if !word.is_empty() {
                tokens.push(word);
            }
            for tok in tokens {
                let candidate = format!("{line}{tok}");
                if !line.is_empty() && self.width(candidate.trim_end(), size, false) > max {
                    out.push(line.trim_end().to_string());
                    line = tok.trim_start().to_string();
                } else {
                    line = candidate;
                }
            }
            out.push(line.trim_end().to_string());
        }
        out
    }
}
