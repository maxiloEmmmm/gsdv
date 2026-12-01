//! termdiagram：vizshape 几何 IR 的终端（字符格）后端。
//!
//! ```text
//! Geometry（字符格单位）──render::draw──▶ Grid ──to_ansi / to_plain──▶ 终端
//! ```
//!
//! - [`render`] 把几何 IR 画成 [`grid::Grid`]（框线字符、箭头、配色），[`render::grid_size`] 给出需要的格数。
//! - [`CellMetrics`]：字符格的文字度量（1 单位 = 1 列 / 1 行，按 Unicode 显示宽度），布局用它排出
//!   整数坐标的几何。
//! - 不认识 mermaid 或图模型：图的布局与按宽度收紧排版在 `diagram`（feature `term`）。

pub mod grid;
pub mod interact;
pub mod render;
pub mod view;

use unicode_width::UnicodeWidthStr;
use vizshape::geom::Font;
use vizshape::metrics::Metrics;

/// 字符格文字度量：宽度是 Unicode 显示宽度（CJK 两列），行高 1，坐标取整到格子。
#[derive(Debug, Clone, Copy, Default)]
pub struct CellMetrics;

impl Metrics for CellMetrics {
    /// 示例：`"你好a"` -> 5。
    fn text_width(&self, text: &str, _font: Font) -> f64 {
        UnicodeWidthStr::width(text) as f64
    }

    /// 示例：任何字号 -> 1。
    fn line_height(&self, _font: Font) -> f64 {
        1.0
    }

    /// 示例：-> `true`（字符格）。
    fn grid(&self) -> bool {
        true
    }
}
