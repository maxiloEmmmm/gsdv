//! 量文字的后端接口。布局只通过 [`Metrics`] 知道"一段文字多宽、一行多高、坐标要不要取整"，
//! 所以同一份布局代码既能按字符格（终端）也能按像素（GUI）排。间距与形状内边距属于各个布局自己。

use crate::geom::Font;
use crate::text::Label;

/// 尺寸。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    /// 宽。
    pub w: f64,
    /// 高。
    pub h: f64,
}

impl Size {
    /// 构造。
    pub fn new(w: f64, h: f64) -> Size {
        Size { w, h }
    }
}

/// 后端的文字度量。
pub trait Metrics {
    /// 一行文字的宽度。
    fn text_width(&self, text: &str, font: Font) -> f64;
    /// 行高。
    fn line_height(&self, font: Font) -> f64;
    /// 坐标是否对齐到整数格（字符格后端）。
    ///
    /// 示例：终端的字符格度量 -> `true`；GUI 的像素度量 -> `false`（默认）。
    fn grid(&self) -> bool {
        false
    }
    /// 标签尺寸：最宽一行 × 行数。
    fn label_size(&self, label: &Label, font: Font) -> Size {
        let w = label
            .lines
            .iter()
            .map(|line| {
                line.iter()
                    .map(|s| {
                        self.text_width(
                            &s.text,
                            Font {
                                bold: font.bold || s.bold,
                                ..font
                            },
                        )
                    })
                    .sum::<f64>()
            })
            .fold(0.0, f64::max);
        Size::new(w, label.lines.len() as f64 * self.line_height(font))
    }
    /// 坐标对齐（字符格后端取整）。
    fn snap(&self, v: f64) -> f64 {
        if self.grid() { v.round() } else { v }
    }
    /// 对齐到格子中心（字符格后端：`k + 0.5`）。
    fn snap_mid(&self, v: f64) -> f64 {
        if self.grid() {
            (v - 0.5).round() + 0.5
        } else {
            v
        }
    }
}
