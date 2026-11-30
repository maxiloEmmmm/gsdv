//! 用 egui 字形测量的 [`Metrics`]。

use crate::style::Style;
use egui::{Color32, FontFamily, FontId};
use std::cell::RefCell;
use std::collections::HashMap;
use unicode_width::UnicodeWidthStr;
use vizshape::geom::{self as g, FontSize};
use vizshape::metrics::Metrics;

/// 用 egui 字形测量的文字度量：宽度量真实字形（与绘制同一字族），行高按 [`Style::line_height`]，
/// `grid = false`（1 单位 = 1px）。没有 egui 上下文（测试、无字体）时按字号估算字宽（与
/// `diagram::metrics::PixelMetrics` 同一公式）。间距与形状内边距属于布局（`diagram`）。
pub struct EguiMetrics<'a> {
    /// egui 上下文（`None` 时估算字宽）。
    ctx: Option<&'a egui::Context>,
    /// 外观（字族已退回到存在的那个）。
    style: Style,
    /// 量过的宽度：(文字, 字号, 粗体) → 宽度。
    cache: RefCell<HashMap<(String, u8, bool), f64>>,
}

impl<'a> EguiMetrics<'a> {
    /// 按 egui 上下文的字体构造（可在后台线程调用：只在测量时短暂锁字体）。字族不存在时退回
    /// `Proportional`。上下文必须已经跑过一帧（字体已加载）。
    pub fn new(ctx: Option<&'a egui::Context>, style: &Style) -> Self {
        let mut style = style.clone();
        if let Some(ctx) = ctx {
            ctx.fonts(|fonts| {
                let has = |family: &FontFamily| fonts.definitions().families.contains_key(family);
                if !has(&style.body) {
                    style.body = FontFamily::Proportional;
                }
                if !has(&style.strong) {
                    style.strong = style.body.clone();
                }
            });
        }
        Self {
            ctx,
            style,
            cache: RefCell::new(HashMap::new()),
        }
    }

    /// 实际使用的外观（字族已退回到存在的那个）。
    pub fn style(&self) -> &Style {
        &self.style
    }

    /// 没有上下文时的估算：显示宽度 × em × 0.56（粗体 0.62），em 按字号档位缩放。
    ///
    /// 示例：16px 正文、`"ab"` -> `2 × 16 × 0.56 = 17.92`。
    fn estimate(&self, text: &str, size: FontSize, bold: bool) -> f64 {
        let font_px = f64::from(self.style.font_size);
        let em = match size {
            FontSize::Normal => font_px,
            FontSize::Small => font_px * 0.86,
            FontSize::Title => font_px * 1.3,
        };
        let cells = UnicodeWidthStr::width(text) as f64;
        cells * em * if bold { 0.62 } else { 0.56 }
    }

    /// 量一段文字的宽度。
    pub fn measure(&self, text: &str, size: FontSize, bold: bool) -> f64 {
        let Some(ctx) = self.ctx else {
            return self.estimate(text, size, bold);
        };
        let key = (text.to_string(), size as u8, bold);
        if let Some(width) = self.cache.borrow().get(&key) {
            return *width;
        }
        let family = if bold {
            self.style.strong.clone()
        } else {
            self.style.body.clone()
        };
        let font = FontId::new(self.style.font_px(size), family);
        let width = ctx.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(text.to_string(), font, Color32::WHITE)
                .size()
                .x
        }) as f64;
        // 字形测量与绘制同源；留半个像素的余量，避免舍入让最后一个字挤出节点。
        let width = width + 0.5;
        self.cache.borrow_mut().insert(key, width);
        width
    }
}

impl Metrics for EguiMetrics<'_> {
    fn text_width(&self, text: &str, font: g::Font) -> f64 {
        self.measure(text, font.size, font.bold)
    }

    fn line_height(&self, font: g::Font) -> f64 {
        self.style.line_height(font)
    }
}
