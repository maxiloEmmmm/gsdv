//! 组件量文字的唯一入口：经 vizshape 的 [`Metrics`]（终端格、egui 像素、图示后端各自实现），结果换回
//! 后端的原生数值类型（[`Scalar`]）。
//!
//! 度量返回 `f64`；终端的宽度是整数格、egui 的宽度是 `f32`，换回去是精确的，组件之后的运算与迁移前
//! 手写代码逐位相同。

use crate::Scalar;
use vizshape::geom::Font;
use vizshape::metrics::Metrics;

/// 一行文字的宽度（后端单位）。
///
/// 示例：字符格度量 `width::<i32>(&cells, "你好a", font) -> 5`；egui 度量 `width::<f32>(..) -> 31.4`。
pub fn width<S: Scalar>(m: &dyn Metrics, text: &str, font: Font) -> S {
    S::from_f64(m.text_width(text, font))
}

/// 行高（后端单位）。
///
/// 示例：字符格 -> 1；egui 12px（G2 度量）-> 15。
pub fn line_height<S: Scalar>(m: &dyn Metrics, font: Font) -> S {
    S::from_f64(m.line_height(font))
}
