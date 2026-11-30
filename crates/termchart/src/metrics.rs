//! 字符格的文字度量（vizshape [`Metrics`]）：组件（vizcomp）经它量文字。
//!
//! 1 单位 = 1 列 / 1 行：宽度是 Unicode 显示宽度（CJK 两列），行高 1，坐标取整到格子。字号只是标记
//! （格里的字宽与字号无关）。

use vizshape::geom::{Font, FontSize};
use vizshape::metrics::Metrics;

/// 字符格文字度量。
///
/// 示例：`CellText.text_width("你好a", CellText::FONT) -> 5.0`。
#[derive(Debug, Clone, Copy, Default)]
pub struct CellText;

impl CellText {
    /// 格里的正文字体（字号 1 格）。
    pub const FONT: Font = Font {
        size: FontSize::CELL,
        bold: false,
    };
}

impl Metrics for CellText {
    /// 示例：`"你好a"` -> 5。
    fn text_width(&self, text: &str, _font: Font) -> f64 {
        f64::from(width(text))
    }

    /// 示例：任何字号 -> 1。
    fn line_height(&self, _font: Font) -> f64 {
        1.0
    }

    /// 示例：-> `true`。
    fn grid(&self) -> bool {
        true
    }

    /// 逐字累加：放得下原样返回；`max <= 0` 返回空串（没有放 `…` 的格）；否则留一格给 `…`。
    /// 为什么不用默认的二分写法：`max <= 0` 时二分会返回单独的 `…`（占一格，超出），终端要的是什么都不画。
    ///
    /// 示例：`ellipsis("abcdef", _, 4.0) -> "abc…"`；`ellipsis("ab", _, 0.0) -> ""`。
    fn ellipsis(&self, s: &str, _font: Font, max: f64) -> String {
        let max = max as i32;
        if width(s) <= max {
            return s.to_string();
        }
        if max <= 0 {
            return String::new();
        }
        let mut out = String::new();
        let mut w = 0;
        for ch in s.chars() {
            let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as i32;
            if w + cw > max - 1 {
                break;
            }
            out.push(ch);
            w += cw;
        }
        out.push('…');
        out
    }
}

/// 显示宽度（格）。
///
/// 示例：`width("你好a") -> 5`。
pub fn width(s: &str) -> i32 {
    unicode_width::UnicodeWidthStr::width(s) as i32
}
