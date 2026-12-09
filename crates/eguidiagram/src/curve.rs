//! 边的曲线插值：把布局给的顶点按 [`Curve`] 采样成折线（egui 画折线）。算法与 d3-shape 的同名曲线一致
//! （mermaid 用 d3 画边）：`basis` 是均匀三次 B 样条，起止于首尾点。

use egui::{Pos2, pos2};
use vizshape::geom::Curve;

/// 每段贝塞尔采样的点数。
const STEPS: usize = 8;

/// 按曲线采样（首尾点不变，所以箭头方向仍由末段决定）。`radius` 是 `Rounded` 的拐角半径。
///
/// 示例：`[(0,0), (0,10), (10,10)]` + `Linear` -> 原样；`Basis` -> 从 (0,0) 平滑弯到 (10,10)。
pub fn sample(pts: &[Pos2], curve: Curve, radius: f32) -> Vec<Pos2> {
    // 贝塞尔的控制点可能与端点重合（`cubic-horizontal` 的水平边），不能去重，否则分段错位。
    if curve == Curve::Bezier {
        return bezier(pts);
    }
    let mut p: Vec<Pos2> = Vec::with_capacity(pts.len());
    for &q in pts {
        if p.last().is_none_or(|l: &Pos2| (*l - q).length() > 0.01) {
            p.push(q);
        }
    }
    if p.len() < 3 {
        return p;
    }
    match curve {
        Curve::Linear => p,
        Curve::Rounded => round_corners(&p, radius),
        Curve::Basis => basis(&p),
        Curve::Step => step(&p),
        Curve::Smooth => catmull_rom(&p),
        // 上面已返回；这里只为穷尽匹配。
        Curve::Bezier => bezier(&p),
    }
}

/// 结构稳定的采样（GPU 过渡编译）：输出点数只取决于输入点数与曲线，不取决于坐标——不去掉重合的点，
/// 贝塞尔每段固定 [`STABLE_BEZIER_STEPS`] 段，圆角拐角总是出 7 个点（太短的拐角是 7 个重合点）。
///
/// 示例：`[(0,0), (0,0), (10,0)]` + `Linear` -> 原样 3 个点（`sample` 会去掉重合点）。
pub fn sample_stable(pts: &[Pos2], curve: Curve, radius: f32) -> Vec<Pos2> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    match curve {
        Curve::Linear => pts.to_vec(),
        Curve::Rounded => {
            let mut out = vec![pts[0]];
            for i in 1..pts.len() - 1 {
                let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
                let r = radius
                    .min((b - a).length() / 2.0)
                    .min((c - b).length() / 2.0);
                let dir = |v: egui::Vec2| {
                    let n = v.normalized();
                    if n.is_finite() { n } else { egui::Vec2::ZERO }
                };
                let p1 = b + dir(a - b) * r.max(0.0);
                let p2 = b + dir(c - b) * r.max(0.0);
                for k in 0..=6 {
                    let t = k as f32 / 6.0;
                    let q = p1.to_vec2() * (1.0 - t) * (1.0 - t)
                        + b.to_vec2() * 2.0 * t * (1.0 - t)
                        + p2.to_vec2() * t * t;
                    out.push(q.to_pos2());
                }
            }
            out.push(pts[pts.len() - 1]);
            out
        }
        Curve::Basis => basis(pts),
        Curve::Step => step(pts),
        Curve::Smooth => catmull_rom(pts),
        Curve::Bezier => {
            if !(pts.len() - 1).is_multiple_of(3) {
                return pts.to_vec();
            }
            let mut out = vec![pts[0]];
            for k in (0..pts.len() - 1).step_by(3) {
                for i in 1..=STABLE_BEZIER_STEPS {
                    let t = i as f32 / STABLE_BEZIER_STEPS as f32;
                    let u = 1.0 - t;
                    let v = pts[k].to_vec2() * (u * u * u)
                        + pts[k + 1].to_vec2() * (3.0 * u * u * t)
                        + pts[k + 2].to_vec2() * (3.0 * u * t * t)
                        + pts[k + 3].to_vec2() * (t * t * t);
                    out.push(v.to_pos2());
                }
            }
            out
        }
    }
}

/// 结构稳定采样时每段贝塞尔的段数（[`sample`] 按长度自适应 8..=64 段）。
pub const STABLE_BEZIER_STEPS: usize = 24;

/// 三次贝塞尔链（`P0 C1 C2 P1 C3 C4 P2 …`）采样；点数不是 `3k + 1` 时原样当折线。
///
/// 示例：`[(0,0), (0,10), (10,10), (10,20)]` -> 从 (0,0) 到 (10,20) 的 S 形，共 1 + 8 个点。
fn bezier(p: &[Pos2]) -> Vec<Pos2> {
    if p.len() < 4 || !(p.len() - 1).is_multiple_of(3) {
        return p.to_vec();
    }
    let mut out = vec![p[0]];
    for k in (0..p.len() - 1).step_by(3) {
        // G6 的长曲线边：固定 8 段会看出折角；按控制多边形长度每 6pt 一段（8..=64 段）。
        let len = (p[k + 1] - p[k]).length()
            + (p[k + 2] - p[k + 1]).length()
            + (p[k + 3] - p[k + 2]).length();
        let steps = ((len / 6.0).ceil() as usize).clamp(STEPS, 64);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            let v = p[k].to_vec2() * (u * u * u)
                + p[k + 1].to_vec2() * (3.0 * u * u * t)
                + p[k + 2].to_vec2() * (3.0 * u * t * t)
                + p[k + 3].to_vec2() * (t * t * t);
            out.push(v.to_pos2());
        }
    }
    out
}

fn cubic(out: &mut Vec<Pos2>, p0: Pos2, c1: Pos2, c2: Pos2, p3: Pos2) {
    for k in 1..=STEPS {
        let t = k as f32 / STEPS as f32;
        let u = 1.0 - t;
        let v = p0.to_vec2() * (u * u * u)
            + c1.to_vec2() * (3.0 * u * u * t)
            + c2.to_vec2() * (3.0 * u * t * t)
            + p3.to_vec2() * (t * t * t);
        out.push(v.to_pos2());
    }
}

/// d3 `curveBasis`。
fn basis(p: &[Pos2]) -> Vec<Pos2> {
    let mut out = vec![p[0]];
    let mix = |a: Pos2, b: Pos2, wa: f32, wb: f32| {
        pos2(
            (a.x * wa + b.x * wb) / (wa + wb),
            (a.y * wa + b.y * wb) / (wa + wb),
        )
    };
    let (mut x0, mut x1) = (p[0], p[1]);
    // 第三个点：先直线到 (5·p0 + p1) / 6，再接贝塞尔。
    out.push(mix(x0, x1, 5.0, 1.0));
    let mut cur = *out.last().unwrap_or(&p[0]);
    let bez = |out: &mut Vec<Pos2>, x0: Pos2, x1: Pos2, x: Pos2, cur: &mut Pos2| {
        let c1 = mix(x0, x1, 2.0, 1.0);
        let c2 = mix(x0, x1, 1.0, 2.0);
        let end = pos2(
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

/// d3 `curveStep`：相邻两点之间在 x 中点处竖直过渡。
fn step(p: &[Pos2]) -> Vec<Pos2> {
    let mut out = vec![p[0]];
    for w in p.windows(2) {
        let mx = (w[0].x + w[1].x) / 2.0;
        out.push(pos2(mx, w[0].y));
        out.push(pos2(mx, w[1].y));
        out.push(w[1]);
    }
    out
}

/// 均匀 Catmull-Rom：过所有顶点。
fn catmull_rom(p: &[Pos2]) -> Vec<Pos2> {
    let n = p.len();
    let mut out = vec![p[0]];
    for i in 0..n - 1 {
        let p0 = if i == 0 { p[0] } else { p[i - 1] };
        let (p1, p2) = (p[i], p[i + 1]);
        let p3 = if i + 2 < n { p[i + 2] } else { p[n - 1] };
        let c1 = p1 + (p2 - p0) / 6.0;
        let c2 = p2 - (p3 - p1) / 6.0;
        cubic(&mut out, p1, c1, c2, p2);
    }
    out
}

/// 正交折线的拐角画成小圆角。
pub fn round_corners(pts: &[Pos2], radius: f32) -> Vec<Pos2> {
    if pts.len() < 3 || radius <= 0.0 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    for i in 1..pts.len() - 1 {
        let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
        let (d1, d2) = ((b - a).length(), (c - b).length());
        let r = radius.min(d1 / 2.0).min(d2 / 2.0);
        if r < 0.5 {
            out.push(b);
            continue;
        }
        let p1 = b + (a - b).normalized() * r;
        let p2 = b + (c - b).normalized() * r;
        // 二次贝塞尔近似圆弧。
        for k in 0..=6 {
            let t = k as f32 / 6.0;
            let q = p1.to_vec2() * (1.0 - t) * (1.0 - t)
                + b.to_vec2() * 2.0 * t * (1.0 - t)
                + p2.to_vec2() * t * t;
            out.push(q.to_pos2());
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts() -> Vec<Pos2> {
        vec![
            pos2(0.0, 0.0),
            pos2(0.0, 50.0),
            pos2(80.0, 50.0),
            pos2(80.0, 100.0),
        ]
    }

    #[test]
    fn every_curve_keeps_both_endpoints() {
        for curve in [
            Curve::Basis,
            Curve::Linear,
            Curve::Step,
            Curve::Smooth,
            Curve::Rounded,
        ] {
            let s = sample(&pts(), curve, 6.0);
            assert_eq!(s.first(), Some(&pos2(0.0, 0.0)), "{curve:?}");
            assert_eq!(s.last(), Some(&pos2(80.0, 100.0)), "{curve:?}");
        }
    }

    #[test]
    fn basis_stays_inside_the_control_hull_and_is_smooth() {
        let s = sample(&pts(), Curve::Basis, 0.0);
        assert!(s.len() > 10);
        for q in &s {
            assert!((0.0..=80.0).contains(&q.x) && (0.0..=100.0).contains(&q.y));
        }
        // 没有直角：相邻小段的方向变化都小于 45°。
        for w in s.windows(3) {
            let (a, b) = (w[1] - w[0], w[2] - w[1]);
            if a.length() > 0.5 && b.length() > 0.5 {
                assert!(a.normalized().dot(b.normalized()) > 0.7);
            }
        }
    }

    #[test]
    fn two_points_stay_a_straight_line() {
        let s = sample(&[pos2(0.0, 0.0), pos2(10.0, 0.0)], Curve::Basis, 0.0);
        assert_eq!(s.len(), 2);
    }
}
