//! 布局方向与"层坐标系"（rank 向下、cross 向右）↔ 屏幕坐标的变换。

use crate::geom::{Point, Rect};

/// 方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Direction {
    /// 从上到下。
    #[default]
    TB,
    /// 从下到上。
    BT,
    /// 从左到右。
    LR,
    /// 从右到左。
    RL,
}

impl Direction {
    /// 层沿横向排（LR / RL）。示例：`LR` -> true，`TB` -> false。
    pub fn horizontal(self) -> bool {
        matches!(self, Direction::LR | Direction::RL)
    }
}

/// 层坐标 → 屏幕坐标。`r_total` 是 rank 方向总长（BT / RL 翻转用）。
///
/// 示例：`(BT, 10, c=2, r=3)` -> `(2, 7)`；`(LR, 10, 2, 3)` -> `(3, 2)`。
pub fn to_screen(dir: Direction, r_total: f64, c: f64, r: f64) -> Point {
    match dir {
        Direction::TB => Point::new(c, r),
        Direction::BT => Point::new(c, r_total - r),
        Direction::LR => Point::new(r, c),
        Direction::RL => Point::new(r_total - r, c),
    }
}

/// 层坐标里的矩形（左上角 `(c0, r0)`，cross 宽 `cw`、rank 高 `rh`）→ 屏幕矩形。
///
/// 示例：`(TB, 10, 1, 2, 4, 3)` -> `Rect(1, 2, 4, 3)`；`(LR, …)` -> `Rect(2, 1, 3, 4)`。
pub fn rect_to_screen(dir: Direction, r_total: f64, c0: f64, r0: f64, cw: f64, rh: f64) -> Rect {
    match dir {
        Direction::TB => Rect::new(c0, r0, cw, rh),
        Direction::BT => Rect::new(c0, r_total - r0 - rh, cw, rh),
        Direction::LR => Rect::new(r0, c0, rh, cw),
        Direction::RL => Rect::new(r_total - r0 - rh, c0, rh, cw),
    }
}

/// 屏幕尺寸 → (cross, rank)。示例：`(LR, w=4, h=3)` -> `(3, 4)`；`(TB, 4, 3)` -> `(4, 3)`。
pub fn frame_size(dir: Direction, w: f64, h: f64) -> (f64, f64) {
    if dir.horizontal() { (h, w) } else { (w, h) }
}
