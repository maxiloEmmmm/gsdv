//! 边的路径：按 G6 的边类型算出顶点（直线、折线、三次 / 二次贝塞尔、自环），端点裁到节点轮廓。
//!
//! 一律在像素空间算（偏移量、控制点都是 px）；字符格由调用方把结果展平后映射到格子。

use super::shape::clip;
use super::{EdgeKind, NetEdge};
use vizshape::geom::{Curve, Point, Rect, Symbol};

/// 一条边的路径。
#[derive(Debug, Clone, PartialEq)]
pub struct EdgePath {
    /// 顶点（`curve` 为 [`Curve::Bezier`] 时是 `P0 C1 C2 P1 …` 控制多边形）。
    pub points: Vec<Point>,
    /// 曲线。
    pub curve: Curve,
}

/// 节点的框与形状（像素空间）。
pub type NodeGeom = (Rect, Symbol);

/// G6 `getCurveControlPoint`：两端连线上 `position` 处、沿垂直方向偏 `offset` 的点
/// （垂直方向是 `perpendicular(v, false) = (v.y, -v.x)`）。
///
/// 示例：`(0,0)` → `(100,0)`，0.5、20 -> `(50, -20)`。
fn control(s: Point, t: Point, position: f64, offset: f64) -> Point {
    let (vx, vy) = (t.x - s.x, t.y - s.y);
    let len = (vx * vx + vy * vy).sqrt();
    if len < 1e-9 {
        return s;
    }
    Point::new(
        s.x + position * vx + offset * vy / len,
        s.y + position * vy - offset * vx / len,
    )
}

/// 二次贝塞尔换成三次（控制点 `P0 + 2/3 (Q - P0)`、`P1 + 2/3 (Q - P1)`）。
///
/// 示例：`(0,0)`、`Q(50,-30)`、`(100,0)` -> `[(0,0), (33.3,-20), (66.7,-20), (100,0)]`。
fn quad_to_cubic(p0: Point, q: Point, p1: Point) -> Vec<Point> {
    let k = 2.0 / 3.0;
    vec![
        p0,
        Point::new(p0.x + k * (q.x - p0.x), p0.y + k * (q.y - p0.y)),
        Point::new(p1.x + k * (q.x - p1.x), p1.y + k * (q.y - p1.y)),
        p1,
    ]
}

/// 自环（G6 `loopPlacement: 'top'`）：从节点上沿偏左处出发、绕到上方、回到偏右处的三次贝塞尔，
/// 控制点沿中心 → 端点方向再外推 `dist`（G6 `getCubicLoopControlPoints`，dist 默认是节点尺寸）。
///
/// 示例：节点 `(0,0,32,32)` -> 起点在上沿左侧、终点在上沿右侧，控制点在节点上方约 32px。
fn self_loop(n: NodeGeom) -> EdgePath {
    let (r, shape) = n;
    let c = r.center();
    let dist = r.w.max(r.h);
    let p0 = clip(shape, r, Point::new(c.x - r.w * 0.3, r.y - r.h), false);
    let p1 = clip(shape, r, Point::new(c.x + r.w * 0.3, r.y - r.h), false);
    let push = |p: Point| {
        let (dx, dy) = (p.x - c.x, p.y - c.y);
        let len = (dx * dx + dy * dy).sqrt().max(1e-9);
        Point::new(p.x + dx / len * dist, p.y + dy / len * dist)
    };
    EdgePath {
        points: vec![p0, push(p0), push(p1), p1],
        curve: Curve::Bezier,
    }
}

/// 一条边的路径（像素空间）。`ctrl` 是控制点（数据里给的，或分层布局的拐点）；`origin` 是径向边
/// （`cubic-radial`）的圆心：G6 取第一个根节点的位置。
///
/// 示例：两个圆节点之间的 `line` -> 两点，端点在两个圆周上；`cubic` -> 四点的贝塞尔。
pub fn route(
    edge: &NetEdge,
    s: NodeGeom,
    t: NodeGeom,
    ctrl: &[Point],
    origin: Option<Point>,
) -> EdgePath {
    if edge.source == edge.target {
        return self_loop(s);
    }
    let (sc, tc) = (s.0.center(), t.0.center());
    let clip_s = |toward: Point| clip(s.1, s.0, toward, false);
    let clip_t = |toward: Point| clip(t.1, t.0, toward, false);
    match edge.kind {
        EdgeKind::Line => EdgePath {
            points: vec![clip_s(tc), clip_t(sc)],
            curve: Curve::Linear,
        },
        EdgeKind::Polyline { radius, .. } => {
            let first = ctrl.first().copied().unwrap_or(tc);
            let last = ctrl.last().copied().unwrap_or(sc);
            let mut points = vec![clip_s(first)];
            points.extend_from_slice(ctrl);
            points.push(clip_t(last));
            EdgePath {
                points,
                curve: if radius > 0.0 && !ctrl.is_empty() {
                    Curve::Rounded
                } else {
                    Curve::Linear
                },
            }
        }
        EdgeKind::Cubic { position, offset } => {
            let (p0, p1) = if ctrl.len() == 2 {
                (clip_s(ctrl[0]), clip_t(ctrl[1]))
            } else {
                (clip_s(tc), clip_t(sc))
            };
            let (c1, c2) = if ctrl.len() == 2 {
                (ctrl[0], ctrl[1])
            } else {
                (
                    control(p0, p1, position.0, offset.0),
                    control(p0, p1, position.1, offset.1),
                )
            };
            EdgePath {
                points: vec![p0, c1, c2, p1],
                curve: Curve::Bezier,
            }
        }
        EdgeKind::CubicRadial { position, offset } => {
            // G6 `CubicRadial`：起点在源节点背向圆心的一侧、终点在目标节点朝向圆心的一侧（源节点就是圆心
            // 时按普通 cubic 取端点），两个控制点都沿源节点的径向方向，曲线顺着放射方向弯过去。
            let o = origin.unwrap_or(sc);
            let at_origin = (sc.x - o.x).hypot(sc.y - o.y) < 1e-6;
            let (p0, p1) = if at_origin {
                (clip_s(tc), clip_t(sc))
            } else {
                (
                    clip(
                        s.1,
                        s.0,
                        Point::new(2.0 * sc.x - o.x, 2.0 * sc.y - o.y),
                        false,
                    ),
                    clip_t(o),
                )
            };
            let r1 = (p0.x - o.x).hypot(p0.y - o.y);
            let r2 = (p1.x - o.x).hypot(p1.y - o.y);
            let a = (p0.y - o.y).atan2(p0.x - o.x);
            let (ca, sa) = (a.cos(), a.sin());
            let d = r2 - r1;
            let k1 = d * position.0 + offset.0;
            let k2 = d * position.1 - offset.0;
            EdgePath {
                points: vec![
                    p0,
                    Point::new(p0.x + k1 * ca, p0.y + k1 * sa),
                    Point::new(p1.x - k2 * ca, p1.y - k2 * sa),
                    p1,
                ],
                curve: Curve::Bezier,
            }
        }
        EdgeKind::CubicHorizontal { position, offset }
        | EdgeKind::CubicVertical { position, offset } => {
            let horizontal = matches!(edge.kind, EdgeKind::CubicHorizontal { .. });
            // 先按中心算控制点，端点朝各自的控制点裁（边水平 / 竖直地离开节点），再按裁后的端点重算。
            let controls = |a: Point, b: Point| {
                if horizontal {
                    let d = b.x - a.x;
                    (
                        Point::new(a.x + d * position.0 + offset.0, a.y),
                        Point::new(b.x - d * position.1 + offset.1, b.y),
                    )
                } else {
                    let d = b.y - a.y;
                    (
                        Point::new(a.x, a.y + d * position.0 + offset.0),
                        Point::new(b.x, b.y - d * position.1 + offset.1),
                    )
                }
            };
            let (c1, c2) = controls(sc, tc);
            let toward_s = if (c1.x - sc.x).abs() + (c1.y - sc.y).abs() < 1e-6 {
                tc
            } else {
                c1
            };
            let toward_t = if (c2.x - tc.x).abs() + (c2.y - tc.y).abs() < 1e-6 {
                sc
            } else {
                c2
            };
            let (p0, p1) = (clip_s(toward_s), clip_t(toward_t));
            let (c1, c2) = controls(p0, p1);
            EdgePath {
                points: vec![p0, c1, c2, p1],
                curve: Curve::Bezier,
            }
        }
        EdgeKind::Quadratic { position, offset } => {
            let q = ctrl.first().copied();
            let (p0, p1) = match q {
                Some(q) => (clip_s(q), clip_t(q)),
                None => (clip_s(tc), clip_t(sc)),
            };
            let q = q.unwrap_or_else(|| control(p0, p1, position, offset));
            EdgePath {
                points: quad_to_cubic(p0, q, p1),
                curve: Curve::Bezier,
            }
        }
    }
}

/// 把贝塞尔链展平成折线（每段 `steps` 份）；其他曲线原样返回顶点。
///
/// 示例：4 点的贝塞尔、`steps = 4` -> 5 个点，首尾不变。
pub fn flatten(path: &EdgePath, steps: usize) -> Vec<Point> {
    let p = &path.points;
    if path.curve != Curve::Bezier || p.len() < 4 || !(p.len() - 1).is_multiple_of(3) {
        return p.clone();
    }
    let steps = steps.max(1);
    let mut out = vec![p[0]];
    for k in (0..p.len() - 1).step_by(3) {
        let (a, b, c, d) = (p[k], p[k + 1], p[k + 2], p[k + 3]);
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            let u = 1.0 - t;
            let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            out.push(Point::new(
                a.x * w0 + b.x * w1 + c.x * w2 + d.x * w3,
                a.y * w0 + b.y * w1 + c.y * w2 + d.y * w3,
            ));
        }
    }
    out
}

/// 折线上按弧长比例取点与该处的切向（单位向量）。
///
/// 示例：`[(0,0), (10,0), (10,10)]`、0.5 -> `((10,0), (1,0))`（正好在拐点，取前一段的方向）。
pub fn point_at(points: &[Point], ratio: f64) -> (Point, (f64, f64)) {
    if points.len() < 2 {
        return (points.first().copied().unwrap_or_default(), (1.0, 0.0));
    }
    let seg = |i: usize| {
        let (a, b) = (points[i], points[i + 1]);
        ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
    };
    let total: f64 = (0..points.len() - 1).map(seg).sum();
    let mut want = total * ratio.clamp(0.0, 1.0);
    for i in 0..points.len() - 1 {
        let l = seg(i);
        if want <= l || i == points.len() - 2 {
            let t = if l > 0.0 {
                (want / l).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (a, b) = (points[i], points[i + 1]);
            let dir = if l > 0.0 {
                ((b.x - a.x) / l, (b.y - a.y) / l)
            } else {
                (1.0, 0.0)
            };
            return (
                Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t),
                dir,
            );
        }
        want -= l;
    }
    (points[points.len() - 1], (1.0, 0.0))
}
