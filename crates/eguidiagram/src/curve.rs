//! 边的曲线插值（egui 坐标）：算法在 [`vizshape::curve`]，这里只把 `Pos2` 换成 `f64` 点再换回来。

use egui::{Pos2, pos2};
use vizshape::curve::{flatten, flatten_stable};
use vizshape::geom::{Curve, Point};

/// 按曲线采样（首尾点不变，所以箭头方向仍由末段决定）。`radius` 是 `Rounded` 的拐角半径。
///
/// 示例：`[(0,0), (0,10), (10,10)]` + `Linear` -> 原样；`Basis` -> 从 (0,0) 平滑弯到 (10,10)。
pub fn sample(pts: &[Pos2], curve: Curve, radius: f32) -> Vec<Pos2> {
    to_pos(&flatten(&to_points(pts), curve, f64::from(radius)))
}

/// 结构稳定的采样（GPU 过渡编译）：输出点数只取决于输入点数与曲线，见 [`flatten_stable`]。
///
/// 示例：`[(0,0), (0,0), (10,0)]` + `Linear` -> 原样 3 个点（`sample` 会去掉重合点）。
pub fn sample_stable(pts: &[Pos2], curve: Curve, radius: f32) -> Vec<Pos2> {
    to_pos(&flatten_stable(&to_points(pts), curve, f64::from(radius)))
}

/// egui 点 -> `f64` 点。示例：`[(1.5, 2)]` -> `[Point(1.5, 2)]`。
fn to_points(pts: &[Pos2]) -> Vec<Point> {
    pts.iter()
        .map(|p| Point::new(f64::from(p.x), f64::from(p.y)))
        .collect()
}

/// `f64` 点 -> egui 点。示例：`[Point(1.5, 2)]` -> `[(1.5, 2)]`。
fn to_pos(pts: &[Point]) -> Vec<Pos2> {
    pts.iter().map(|p| pos2(p.x as f32, p.y as f32)).collect()
}
