//! 边的曲线采样：把布局给的顶点按 [`Curve`] 展平成折线（`f64`，只依赖 std）。矢量后端的唯一实现：
//! eguidiagram 画边（CPU 用 [`flatten`]，GPU 过渡编译用 [`flatten_stable`]）与过渡（[`crate::tween`] 在插值前
//! 展平曲线边）都调这里。
//!
//! 算法与 d3-shape 同名曲线一致（mermaid 用 d3 画边）：`basis` 是均匀三次 B 样条、`step` 在 x 中点竖直过渡、
//! `Smooth` 是均匀 Catmull-Rom、`Rounded` 是正交折线的小圆角、`Bezier` 是三次贝塞尔链按控制多边形长度自适应段数。
//!
//! 示例：`flatten(&[(0,0), (0,10), (10,10)], Curve::Linear, 6.0)` -> 原样；`Basis` -> 从 (0,0) 平滑弯到 (10,10)。

use crate::geom::{Curve, Point};

/// 每段三次贝塞尔的采样点数（`basis` / `Smooth` 每段、`Bezier` 每段的下限）。
pub const STEPS: usize = 8;
/// `Bezier` 每段的采样点数上限。
pub const BEZIER_MAX_STEPS: usize = 64;
/// `Bezier` 每段按控制多边形长度每多少单位一段。
pub const BEZIER_STEP_LEN: f64 = 6.0;
/// 圆角近似圆弧的二次贝塞尔分段数（每个拐角出 `ROUND_STEPS + 1` 个点）。
pub const ROUND_STEPS: usize = 6;
/// 矢量后端 `Rounded` 曲线的拐角半径（内容单位；eguidiagram 画边时乘缩放）。
pub const ROUNDED_RADIUS: f64 = 6.0;
/// [`flatten_stable`] 里每段贝塞尔的固定段数（[`flatten`] 按长度自适应 8..=64 段）。
pub const STABLE_BEZIER_STEPS: usize = 24;
/// 相邻重复点的去重距离（`Bezier` 不去重）。
const DEDUP: f64 = 0.01;
/// 圆角半径小于它的拐角保持直角。
const MIN_ROUND: f64 = 0.5;

/// 按曲线展平（首尾点不变，所以箭头方向仍由末段决定）。`corner_radius` 是 `Rounded` 的拐角半径。
///
/// 示例：`[(0,0), (0,50), (80,50), (80,100)]` + `Basis` -> 1 + 1 + 8 × 3 + 1 = 27 个点、首尾不变；
/// 两个点 -> 原样两点（任何曲线）。
pub fn flatten(points: &[Point], curve: Curve, corner_radius: f64) -> Vec<Point> {
    // 贝塞尔的控制点可能与端点重合（`cubic-horizontal` 的水平边），不能去重，否则分段错位。
    if curve == Curve::Bezier {
        return bezier(points);
    }
    let mut p: Vec<Point> = Vec::with_capacity(points.len());
    for &q in points {
        if p.last().is_none_or(|l| dist(*l, q) > DEDUP) {
            p.push(q);
        }
    }
    if p.len() < 3 {
        return p;
    }
    match curve {
        Curve::Linear => p,
        Curve::Rounded => round_corners(&p, corner_radius),
        Curve::Basis => basis(&p),
        Curve::Step => step(&p),
        Curve::Smooth => catmull_rom(&p),
        // 上面已返回；这里只为穷尽匹配。
        Curve::Bezier => bezier(&p),
    }
}

/// 结构稳定的展平（GPU 过渡编译：两端的实例要一一配对）：输出点数只取决于输入点数与曲线，不取决于坐标——
/// 不去掉重合的点，`Bezier` 每段固定 [`STABLE_BEZIER_STEPS`] 段，`Rounded` 每个拐角总是 `ROUND_STEPS + 1` 个点
/// （太短的拐角是重合的点）。
///
/// 示例：`[(0,0), (0,0), (10,0)]` + `Linear` -> 原样 3 个点（[`flatten`] 会去掉重合点）；
/// `[(0,0), (0,0), (10,0)]` + `Rounded` -> 1 + 7 + 1 = 9 个点。
pub fn flatten_stable(points: &[Point], curve: Curve, corner_radius: f64) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    match curve {
        Curve::Linear => points.to_vec(),
        Curve::Rounded => round_corners_stable(points, corner_radius),
        Curve::Basis => basis(points),
        Curve::Step => step(points),
        Curve::Smooth => catmull_rom(points),
        Curve::Bezier => {
            if !(points.len() - 1).is_multiple_of(3) {
                return points.to_vec();
            }
            let mut out = vec![points[0]];
            for k in (0..points.len() - 1).step_by(3) {
                for i in 1..=STABLE_BEZIER_STEPS {
                    let t = i as f64 / STABLE_BEZIER_STEPS as f64;
                    out.push(cubic_at(
                        points[k],
                        points[k + 1],
                        points[k + 2],
                        points[k + 3],
                        t,
                    ));
                }
            }
            out
        }
    }
}

/// 两点距离。示例：`(0,0)`、`(3,4)` -> `5`。
fn dist(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// 三次贝塞尔在 `t` 处的点。示例：`t = 0` -> `p0`；`t = 1` -> `p3`。
fn cubic_at(p0: Point, c1: Point, c2: Point, p3: Point, t: f64) -> Point {
    let u = 1.0 - t;
    let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    Point::new(
        p0.x * w0 + c1.x * w1 + c2.x * w2 + p3.x * w3,
        p0.y * w0 + c1.y * w1 + c2.y * w2 + p3.y * w3,
    )
}

/// 三次贝塞尔链（`P0 C1 C2 P1 C3 C4 P2 …`）采样，每段按控制多边形长度每 6 单位一段（8..=64 段）；
/// 点数不是 `3k + 1` 时原样当折线。
///
/// 示例：`[(0,0), (0,10), (10,10), (10,20)]` -> 从 (0,0) 到 (10,20) 的 S 形，共 1 + 8 个点。
fn bezier(p: &[Point]) -> Vec<Point> {
    if p.len() < 4 || !(p.len() - 1).is_multiple_of(3) {
        return p.to_vec();
    }
    let mut out = vec![p[0]];
    for k in (0..p.len() - 1).step_by(3) {
        let len = dist(p[k], p[k + 1]) + dist(p[k + 1], p[k + 2]) + dist(p[k + 2], p[k + 3]);
        let steps = ((len / BEZIER_STEP_LEN).ceil() as usize).clamp(STEPS, BEZIER_MAX_STEPS);
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            out.push(cubic_at(p[k], p[k + 1], p[k + 2], p[k + 3], t));
        }
    }
    out
}

/// 一段三次贝塞尔按 [`STEPS`] 采样（不含起点）。示例：追加 8 个点，最后一个是 `p3`。
fn cubic(out: &mut Vec<Point>, p0: Point, c1: Point, c2: Point, p3: Point) {
    for k in 1..=STEPS {
        out.push(cubic_at(p0, c1, c2, p3, k as f64 / STEPS as f64));
    }
}

/// 加权平均 `(a·wa + b·wb) / (wa + wb)`。示例：`mix((0,0), (6,0), 5, 1)` -> `(1, 0)`。
fn mix(a: Point, b: Point, wa: f64, wb: f64) -> Point {
    Point::new(
        (a.x * wa + b.x * wb) / (wa + wb),
        (a.y * wa + b.y * wb) / (wa + wb),
    )
}

/// d3 `curveBasis`（至少 3 个点）。示例：`[(0,0), (0,50), (80,50)]` -> 起于 (0,0)、止于 (80,50) 的平滑曲线。
fn basis(p: &[Point]) -> Vec<Point> {
    let mut out = vec![p[0]];
    let (mut x0, mut x1) = (p[0], p[1]);
    // 第二个点：先直线到 (5·p0 + p1) / 6，再接贝塞尔。
    let mut cur = mix(x0, x1, 5.0, 1.0);
    out.push(cur);
    let bez = |out: &mut Vec<Point>, x0: Point, x1: Point, x: Point, cur: &mut Point| {
        let c1 = mix(x0, x1, 2.0, 1.0);
        let c2 = mix(x0, x1, 1.0, 2.0);
        let end = Point::new(
            (x0.x + 4.0 * x1.x + x.x) / 6.0,
            (x0.y + 4.0 * x1.y + x.y) / 6.0,
        );
        cubic(out, *cur, c1, c2, end);
        *cur = end;
    };
    for &x in &p[2..] {
        bez(&mut out, x0, x1, x, &mut cur);
        x0 = x1;
        x1 = x;
    }
    // lineEnd：再一段贝塞尔收到最后一个点，然后直线到它。
    bez(&mut out, x0, x1, x1, &mut cur);
    out.push(x1);
    out
}

/// d3 `curveStep`：相邻两点之间在 x 中点处竖直过渡。示例：`[(0,0), (10,10)]` 段 -> `(5,0), (5,10), (10,10)`。
fn step(p: &[Point]) -> Vec<Point> {
    let mut out = vec![p[0]];
    for w in p.windows(2) {
        let mx = (w[0].x + w[1].x) / 2.0;
        out.push(Point::new(mx, w[0].y));
        out.push(Point::new(mx, w[1].y));
        out.push(w[1]);
    }
    out
}

/// 均匀 Catmull-Rom：过所有顶点。示例：3 个点 -> 1 + 2 × 8 个点，经过中间点。
fn catmull_rom(p: &[Point]) -> Vec<Point> {
    let n = p.len();
    let mut out = vec![p[0]];
    for i in 0..n - 1 {
        let p0 = if i == 0 { p[0] } else { p[i - 1] };
        let (p1, p2) = (p[i], p[i + 1]);
        let p3 = if i + 2 < n { p[i + 2] } else { p[n - 1] };
        let c1 = Point::new(p1.x + (p2.x - p0.x) / 6.0, p1.y + (p2.y - p0.y) / 6.0);
        let c2 = Point::new(p2.x - (p3.x - p1.x) / 6.0, p2.y - (p3.y - p1.y) / 6.0);
        cubic(&mut out, p1, c1, c2, p2);
    }
    out
}

/// 拐角 `a → b → c` 的圆角弧（二次贝塞尔近似，`ROUND_STEPS + 1` 个点，从 `b` 往 `a` 退 `r` 到往 `c` 进 `r`）。
/// 退化的边（长度 0）方向取零，弧点落在 `b` 上。
///
/// 示例：`(0,0)`、`(0,50)`、`(80,50)`、`r = 6` -> 7 个点，从 `(0,44)` 到 `(6,50)`。
fn corner_arc(out: &mut Vec<Point>, a: Point, b: Point, c: Point, r: f64) {
    let unit = |from: Point, to: Point| {
        let d = dist(from, to);
        if d > 0.0 && d.is_finite() {
            ((to.x - from.x) / d, (to.y - from.y) / d)
        } else {
            (0.0, 0.0)
        }
    };
    let (u1, u2) = (unit(b, a), unit(b, c));
    let p1 = Point::new(b.x + u1.0 * r, b.y + u1.1 * r);
    let p2 = Point::new(b.x + u2.0 * r, b.y + u2.1 * r);
    for k in 0..=ROUND_STEPS {
        let t = k as f64 / ROUND_STEPS as f64;
        let (w0, w1, w2) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
        out.push(Point::new(
            p1.x * w0 + b.x * w1 + p2.x * w2,
            p1.y * w0 + b.y * w1 + p2.y * w2,
        ));
    }
}

/// [`flatten_stable`] 的圆角：每个拐角都出弧（半径按两边各一半截断、不小于 0），点数固定。
///
/// 示例：`[(0,0), (0,0), (10,0)]`、半径 6 -> `(0,0)`、7 个重合在 `(0,0)` 的点、`(10,0)`。
fn round_corners_stable(pts: &[Point], radius: f64) -> Vec<Point> {
    let mut out = vec![pts[0]];
    for i in 1..pts.len() - 1 {
        let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
        let r = radius.min(dist(a, b) / 2.0).min(dist(b, c) / 2.0).max(0.0);
        corner_arc(&mut out, a, b, c, r);
    }
    out.push(pts[pts.len() - 1]);
    out
}

/// 正交折线的拐角画成小圆角（二次贝塞尔近似圆弧，每个拐角 7 个点）；半径不足 0.5 的拐角保持直角。
///
/// 示例：`[(0,0), (0,50), (80,50)]`、半径 6 -> `(0,0)`、拐角 7 个点（从 (0,44) 到 (6,50)）、`(80,50)`。
fn round_corners(pts: &[Point], radius: f64) -> Vec<Point> {
    if pts.len() < 3 || radius <= 0.0 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    for i in 1..pts.len() - 1 {
        let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
        let r = radius.min(dist(a, b) / 2.0).min(dist(b, c) / 2.0);
        if r < MIN_ROUND {
            out.push(b);
            continue;
        }
        corner_arc(&mut out, a, b, c, r);
    }
    out.push(pts[pts.len() - 1]);
    out
}

#[cfg(test)]
#[path = "curve_test.rs"]
mod tests;
