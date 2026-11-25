//! 用 egui 字形测量的 [`Metrics`]。

use crate::style::Style;
use egui::{Color32, FontFamily, FontId};
use std::cell::RefCell;
use std::collections::HashMap;
use termdiagram::geom::{self as g, FontSize};
use termdiagram::metrics::{Metrics, NodeBox, PixelMetrics, Size, Spacing};

/// 用 egui 字形测量的度量：文字宽度量真实字形（与绘制同一字族），行高、间距与形状内边距沿用
/// `PixelMetrics`（`grid = false`，1 单位 = 1px，默认值与 mermaid 的默认配置一致）。没有 egui 上下文
/// （测试、无字体）时退回 `PixelMetrics` 的估算。
pub struct EguiMetrics<'a> {
    ctx: Option<&'a egui::Context>,
    base: PixelMetrics,
    style: Style,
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
            base: PixelMetrics::new(f64::from(style.font_size)),
            style,
            cache: RefCell::new(HashMap::new()),
        }
    }

    /// 实际使用的外观（字族已退回到存在的那个）。
    pub fn style(&self) -> &Style {
        &self.style
    }

    /// 间距（可改，如按 `nodeSpacing` / `rankSpacing`）。
    pub fn spacing_mut(&mut self) -> &mut Spacing {
        self.base.spacing_mut()
    }

    /// 量一段文字的宽度。
    pub fn measure(&self, text: &str, size: FontSize, bold: bool) -> f64 {
        let Some(ctx) = self.ctx else {
            return self.base.text_width(text, g::Font { size, bold });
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

    fn spacing(&self) -> &Spacing {
        self.base.spacing()
    }

    fn node_box(&self, shape: g::NodeShape, text: Size) -> NodeBox {
        self.base.node_box(shape, text)
    }
}
