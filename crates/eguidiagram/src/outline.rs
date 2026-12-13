//! 把边的端点从外接矩形裁到节点真实轮廓上（矢量后端用）。
//!
//! 布局把边接在节点外接矩形的边上（字符格后端正好需要这样）。矢量后端画菱形、圆、六边形等
//! 非矩形形状时，箭头尖要落在形状的边上：[`clip_edges`] 沿首 / 尾段（总是横或竖）把端点
//! 推进到轮廓上。轮廓与绘制共用 [`vizshape::outline::node_outline`]，所以两者一致。

use vizshape::geom::{Geometry, Point, Prim, Rect, Role, ShapeKind, Symbol};
use vizshape::outline::{node_outline, ray_nearest};

/// 把端点 `end`（在 `r` 的边上）沿 `prev → end` 方向推进到形状的真实轮廓上；射线碰不到轮廓时
/// 原样返回。
///
/// 示例：菱形 `(0,0,100,60)`、从 `(70,-20)` 落到 `(70,0)` -> `(70,12)`（斜边上）。
pub fn clip_point(shape: Symbol, r: Rect, prev: Point, end: Point) -> Point {
    let o = node_outline(shape, r);
    let Some(poly) = o.polys.first() else {
        return end;
    };
    let len = ((end.x - prev.x).powi(2) + (end.y - prev.y).powi(2)).sqrt();
    if len < 1e-9 {
        return end;
    }
    let d = Point::new((end.x - prev.x) / len, (end.y - prev.y) / len);
    // 叠放的形状：前面那个是主轮廓，其余几个也算（取最先碰到的）。
    let polys: Vec<&Vec<Point>> = if o.behind > 0 {
        o.polys.iter().collect()
    } else {
        vec![poly]
    };
    let best = polys
        .iter()
        .filter_map(|poly| ray_nearest(poly, prev, d))
        .fold(None, |acc: Option<f64>, t| {
            Some(acc.map_or(t, |a| a.min(t)))
        });
    match best {
        // 只往里推（不越过外接矩形以外，也不退回到 prev 之前）。
        Some(t) if t >= len - 1e-6 => Point::new(prev.x + d.x * t, prev.y + d.y * t),
        _ => end,
    }
}

/// 点在矩形的边框上（容差 1e-6）。示例：`(0,0,10,10)`：`(10,5)` -> `true`；`(5,5)` -> `false`。
fn on_border(r: &Rect, q: Point) -> bool {
    let eps = 1e-6;
    let inside_x = q.x >= r.x - eps && q.x <= r.right() + eps;
    let inside_y = q.y >= r.y - eps && q.y <= r.bottom() + eps;
    (inside_x && ((q.y - r.y).abs() < eps || (q.y - r.bottom()).abs() < eps))
        || (inside_y && ((q.x - r.x).abs() < eps || (q.x - r.right()).abs() < eps))
}

/// 把所有 flowchart 边（[`Role::Edge`]）的端点裁到节点真实轮廓上（菱形、圆、六边形……）。
/// 矩形类节点不变。只给矢量后端用：字符格后端需要端点在外接矩形上。
pub fn clip_edges(geom: &mut Geometry) {
    let nodes: Vec<(Rect, Symbol)> = geom
        .prims
        .iter()
        .filter_map(|prim| match prim {
            Prim::Shape {
                rect,
                kind: ShapeKind::Node(shape),
                role: Role::Node(_),
                ..
            } => Some((*rect, *shape)),
            _ => None,
        })
        .collect();
    let find = |q: Point, outside: Point| {
        nodes
            .iter()
            .find(|(r, _)| on_border(r, q) && !strictly_inside(r, outside))
            .copied()
    };
    for prim in &mut geom.prims {
        let Prim::Path {
            points,
            role: Role::Edge(_),
            ..
        } = prim
        else {
            continue;
        };
        if points.len() < 2 {
            continue;
        }
        // 端点旁的小台阶（子图边框上的端口与节点连接点错开几个单位）：把首 / 尾段平移对齐，
        // 端点仍在同一个节点边上时才改。
        if let Some((r, _)) = find(points[0], points[1]) {
            straighten_end(points, &r, false);
        }
        let n = points.len();
        if let Some((r, _)) = find(points[n - 1], points[n - 2]) {
            straighten_end(points, &r, true);
        }
        let n = points.len();
        if let Some((r, shape)) = find(points[n - 1], points[n - 2]) {
            points[n - 1] = clip_point(shape, r, points[n - 2], points[n - 1]);
        }
        if let Some((r, shape)) = find(points[0], points[1]) {
            points[0] = clip_point(shape, r, points[1], points[0]);
        }
    }
}

/// 小台阶的上限（单位同几何；矢量后端是 pt）。
const JOG: f64 = 4.0;

/// 首段（`at_end` 时为尾段）后面紧跟一个短于 [`JOG`] 的垂直小段、再接与首段平行的段时，把首段整体
/// 平移到第三段的位置，去掉台阶（端点沿节点边移动几个单位，仍在 `r` 的边上）。
fn straighten_end(points: &mut Vec<Point>, r: &Rect, at_end: bool) {
    if at_end {
        points.reverse();
    }
    if points.len() >= 4 {
        let (p0, p1, p2) = (points[0], points[1], points[2]);
        let horizontal = (p0.y - p1.y).abs() < 1e-9;
        let jog = if horizontal {
            (p1.x - p2.x).abs() < 1e-9 && (p2.y - p1.y).abs() < JOG
        } else {
            (p0.x - p1.x).abs() < 1e-9 && (p2.x - p1.x).abs() < JOG && (p1.y - p2.y).abs() < 1e-9
        };
        if jog {
            let mut q0 = p0;
            if horizontal {
                q0.y = p2.y;
            } else {
                q0.x = p2.x;
            }
            if on_border(r, q0) {
                points[0] = q0;
                points.remove(1);
                points.remove(1);
                points.insert(1, p2);
                // p2 现在与新的首段共线：去掉中间点。
                if points.len() >= 3 {
                    let (a, b, c) = (points[0], points[1], points[2]);
                    let collinear = ((a.x - b.x).abs() < 1e-9 && (b.x - c.x).abs() < 1e-9)
                        || ((a.y - b.y).abs() < 1e-9 && (b.y - c.y).abs() < 1e-9);
                    if collinear {
                        points.remove(1);
                    }
                }
            }
        }
    }
    if at_end {
        points.reverse();
    }
}

/// 点严格在矩形内部（不含边框）。示例：`(0,0,10,10)`：`(5,5)` -> `true`；`(10,5)` -> `false`。
fn strictly_inside(r: &Rect, q: Point) -> bool {
    q.x > r.x + 1e-6 && q.x < r.right() - 1e-6 && q.y > r.y + 1e-6 && q.y < r.bottom() - 1e-6
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn small_jogs_next_to_an_endpoint_are_straightened() {
        let r = Rect::new(0.0, 0.0, 40.0, 40.0);
        let mut pts = vec![
            p(40.0, 18.0),
            p(60.0, 18.0),
            p(60.0, 21.0),
            p(90.0, 21.0),
            p(90.0, 80.0),
        ];
        straighten_end(&mut pts, &r, false);
        assert_eq!(pts, vec![p(40.0, 21.0), p(90.0, 21.0), p(90.0, 80.0)]);
        // 平移后会离开节点边：不动。
        let mut pts = vec![
            p(40.0, 39.0),
            p(60.0, 39.0),
            p(60.0, 42.0),
            p(90.0, 42.0),
            p(90.0, 80.0),
        ];
        let before = pts.clone();
        straighten_end(&mut pts, &r, false);
        assert_eq!(pts, before);
    }

    #[test]
    fn diamond_endpoint_moves_to_the_tip() {
        let r = Rect::new(0.0, 0.0, 100.0, 60.0);
        // 从上方竖直落到上边框中点：菱形的顶点正好在那里。
        let q = clip_point(Symbol::Diamond, r, p(50.0, -20.0), p(50.0, 0.0));
        assert!((q.y - 0.0).abs() < 1e-6);
        // 偏离中心 20：落到斜边上（y = 20 / 50 × 30 = 12）。
        let q = clip_point(Symbol::Diamond, r, p(70.0, -20.0), p(70.0, 0.0));
        assert!(
            (q.x - 70.0).abs() < 1e-9 && (q.y - 12.0).abs() < 1e-6,
            "{q:?}"
        );
        // 从左边水平进来，落到左尖。
        let q = clip_point(Symbol::Diamond, r, p(-30.0, 30.0), p(0.0, 30.0));
        assert!(q.x.abs() < 1e-6);
    }
}
