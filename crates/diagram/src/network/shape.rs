//! 节点轮廓与边端点：从节点中心朝某一点的射线与轮廓的交点（G6 `getIntersectPoint`）。
//!
//! 多边形类形状的顶点取 [`vizshape::outline::node_outline`]（与 eguidiagram 画的是同一份定义：圆取短边、
//! 星形内半径 3/8、六边形尖朝上），从中心射出取最远交点；圆与椭圆按解析式求交；字符格里一律裁到外接矩形
//! （框线字符画在矩形上）。

use vizshape::geom::{Point, Rect, Symbol};
use vizshape::outline::{node_outline, ray_farthest, rect_poly};

/// 按多边形求交的形状（其余按圆、椭圆或外接矩形）。示例：`Diamond` -> `true`；`Rect` -> `false`。
fn polygonal(shape: Symbol) -> bool {
    matches!(
        shape,
        Symbol::Diamond
            | Symbol::Triangle
            | Symbol::FlippedTriangle
            | Symbol::TriangleLeft
            | Symbol::TriangleRight
            | Symbol::PointyHexagon
            | Symbol::Star
    )
}

/// 闭合的轮廓折线（光晕沿它描边）：多边形类取顶点，圆 / 椭圆 / 圆环采 48 点，其余取外接矩形。
///
/// 示例：`Diamond`、`(0,0,20,10)` -> 菱形 4 个顶点再回到第一个，共 5 点。
pub fn outline(shape: Symbol, r: Rect) -> Vec<Point> {
    let mut pts =
        if polygonal(shape) || matches!(shape, Symbol::Circle | Symbol::Donut | Symbol::Ellipse) {
            node_outline(shape, r).polys.swap_remove(0)
        } else {
            rect_poly(r)
        };
    if let Some(&first) = pts.first() {
        pts.push(first);
    }
    pts
}

/// 从中心朝 `toward` 的射线与轮廓的交点；`toward` 与中心重合时返回中心。字符格（`cells`）
/// 一律用外接矩形。
///
/// 示例：圆 `(0,0,20,20)` 朝 `(100,10)` -> `(20,10)`；矩形 `(0,0,40,20)` 朝 `(20,-50)` -> `(20,0)`。
pub fn clip(shape: Symbol, r: Rect, toward: Point, cells: bool) -> Point {
    let c = r.center();
    let (dx, dy) = (toward.x - c.x, toward.y - c.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-9 || !len.is_finite() {
        return c;
    }
    let (ux, uy) = (dx / len, dy / len);
    let at = |t: f64| Point::new(c.x + ux * t, c.y + uy * t);
    if cells {
        return at(rect_t(r, ux, uy));
    }
    match shape {
        Symbol::Circle
        | Symbol::DoubleCircle
        | Symbol::SmallCircle
        | Symbol::FilledCircle
        | Symbol::FramedCircle
        | Symbol::CrossCircle
        | Symbol::Donut => at(r.w.min(r.h) / 2.0),
        Symbol::Ellipse => {
            let (rx, ry) = (r.w / 2.0, r.h / 2.0);
            if rx <= 0.0 || ry <= 0.0 {
                return c;
            }
            at(1.0 / ((ux / rx).powi(2) + (uy / ry).powi(2)).sqrt())
        }
        _ if polygonal(shape) => {
            let poly = node_outline(shape, r).polys.swap_remove(0);
            at(ray_farthest(&poly, c, Point::new(ux, uy)).unwrap_or_else(|| rect_t(r, ux, uy)))
        }
        _ => at(rect_t(r, ux, uy)),
    }
}

/// 从矩形中心沿单位方向到边框的距离。示例：`(0,0,40,20)`、方向 `(1, 0)` -> 20。
fn rect_t(r: Rect, ux: f64, uy: f64) -> f64 {
    let tx = if ux.abs() > 1e-12 {
        r.w / 2.0 / ux.abs()
    } else {
        f64::INFINITY
    };
    let ty = if uy.abs() > 1e-12 {
        r.h / 2.0 / uy.abs()
    } else {
        f64::INFINITY
    };
    let t = tx.min(ty);
    if t.is_finite() { t } else { 0.0 }
}
