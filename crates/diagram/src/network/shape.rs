//! 节点轮廓与边端点：从节点中心朝某一点的射线与轮廓的交点（G6 `getIntersectPoint`）。
//!
//! 与 eguidiagram 的 `outline` 用同一组几何定义（圆取短边、星形内半径 3/8、六边形尖朝上），
//! 但只需要交点，不需要绘制用的多边形细分；字符格里一律裁到外接矩形（框线字符画在矩形上）。

use vizshape::geom::{Point, Rect, Symbol};

/// 形状的多边形顶点（多边形类形状）；圆、椭圆、矩形类返回 `None`。
///
/// 示例：`Diamond`、`(0,0,20,10)` -> `[(10,0), (20,5), (10,10), (0,5)]`；`Rect` -> `None`。
fn polygon(shape: Symbol, r: Rect) -> Option<Vec<Point>> {
    use std::f64::consts::{FRAC_PI_2, PI};
    let c = r.center();
    let p = Point::new;
    Some(match shape {
        Symbol::Diamond => vec![
            p(c.x, r.y),
            p(r.right(), c.y),
            p(c.x, r.bottom()),
            p(r.x, c.y),
        ],
        Symbol::Triangle => vec![p(c.x, r.y), p(r.right(), r.bottom()), p(r.x, r.bottom())],
        Symbol::FlippedTriangle => vec![p(r.x, r.y), p(r.right(), r.y), p(c.x, r.bottom())],
        Symbol::TriangleLeft => vec![p(r.x, c.y), p(r.right(), r.y), p(r.right(), r.bottom())],
        Symbol::TriangleRight => vec![p(r.right(), c.y), p(r.x, r.bottom()), p(r.x, r.y)],
        Symbol::PointyHexagon => {
            let rad = r.w.min(r.h) / 2.0;
            (0..6)
                .map(|k| {
                    let a = -FRAC_PI_2 + k as f64 * PI / 3.0;
                    p(c.x + rad * a.cos(), c.y + rad * a.sin())
                })
                .collect()
        }
        Symbol::Star => {
            let ro = r.w.min(r.h) / 2.0;
            (0..10)
                .map(|k| {
                    let rad = if k % 2 == 0 { ro } else { ro * 0.375 };
                    let a = -FRAC_PI_2 + k as f64 * PI / 5.0;
                    p(c.x + rad * a.cos(), c.y + rad * a.sin())
                })
                .collect()
        }
        _ => return None,
    })
}

/// 闭合的轮廓折线（光晕沿它描边）：多边形类取顶点，圆 / 椭圆 / 圆环采 48 点，其余取外接矩形。
///
/// 示例：`Diamond`、`(0,0,20,10)` -> 菱形 4 个顶点再回到第一个，共 5 点。
pub fn outline(shape: Symbol, r: Rect) -> Vec<Point> {
    let mut pts = match shape {
        Symbol::Circle | Symbol::Donut | Symbol::Ellipse => {
            let c = r.center();
            let (rx, ry) = if shape == Symbol::Ellipse {
                (r.w / 2.0, r.h / 2.0)
            } else {
                (r.w.min(r.h) / 2.0, r.w.min(r.h) / 2.0)
            };
            (0..48)
                .map(|k| {
                    let a = k as f64 * std::f64::consts::TAU / 48.0;
                    Point::new(c.x + rx * a.cos(), c.y + ry * a.sin())
                })
                .collect()
        }
        _ => polygon(shape, r).unwrap_or_else(|| {
            vec![
                Point::new(r.x, r.y),
                Point::new(r.right(), r.y),
                Point::new(r.right(), r.bottom()),
                Point::new(r.x, r.bottom()),
            ]
        }),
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
        _ => match polygon(shape, r) {
            Some(poly) => at(ray_polygon(c, ux, uy, &poly).unwrap_or_else(|| rect_t(r, ux, uy))),
            None => at(rect_t(r, ux, uy)),
        },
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

/// 射线 `c + t·u`（t ≥ 0）与多边形各边的最远交点（中心在形状内，星形相对中心是星形区域，
/// 射线只穿出一次；取最远的那个容忍顶点上的数值误差）。示例：菱形、朝右 -> 右尖的距离。
fn ray_polygon(c: Point, ux: f64, uy: f64, poly: &[Point]) -> Option<f64> {
    let mut best: Option<f64> = None;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (ex, ey) = (b.x - a.x, b.y - a.y);
        let den = ux * ey - uy * ex;
        if den.abs() < 1e-12 {
            continue;
        }
        let (wx, wy) = (a.x - c.x, a.y - c.y);
        let t = (wx * ey - wy * ex) / den;
        let s = (wx * uy - wy * ux) / den;
        if t >= 0.0 && (-1e-9..=1.0 + 1e-9).contains(&s) {
            best = Some(best.map_or(t, |bt: f64| bt.max(t)));
        }
    }
    best
}
