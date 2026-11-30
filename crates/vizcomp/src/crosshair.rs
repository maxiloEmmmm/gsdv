//! 十字线：tooltip 锚点处穿过绘图区的一条线（G2 `tooltip.crosshairs`）。
//! 命中哪一列、锚点在哪由图表的 tooltip 内容给出；这里只把锚点换成线段（像素）或格（字符格）。

use crate::Scalar;

/// 穿过绘图区 `plot = (x0, y0, x1, y1)` 的十字线端点。`vertical` 为真时是竖线（x = `at`，从上边到下边），
/// 否则是横线（y = `at`，从左边到右边）。
///
/// 例：`segment(5.0, (0.0, 10.0, 100.0, 60.0), true) -> ((5.0, 10.0), (5.0, 60.0))`；
/// `segment(20.0, (0.0, 10.0, 100.0, 60.0), false) -> ((0.0, 20.0), (100.0, 20.0))`
pub fn segment<S: Scalar>(
    at: S,
    (x0, y0, x1, y1): (S, S, S, S),
    vertical: bool,
) -> ((S, S), (S, S)) {
    if vertical {
        ((at, y0), (at, y1))
    } else {
        ((x0, at), (x1, at))
    }
}

/// 字符格后端十字线所在列：锚点向下取整。转置坐标（条形图横放）不画十字线。
///
/// 例：`column(12.7, false) -> Some(12)`；`column(12.7, true) -> None`
pub fn column(anchor: f64, transposed: bool) -> Option<i32> {
    (!transposed).then_some(anchor.floor() as i32)
}

/// 字符格后端十字线覆盖的行 `[top, top + height)`（两端各自向零取整）。
///
/// 例：`rows(3.0, 20.0) -> 3..23`；`rows(2.5, 4.0) -> 2..6`
pub fn rows(top: f64, height: f64) -> std::ops::Range<i32> {
    top as i32..(top + height) as i32
}
