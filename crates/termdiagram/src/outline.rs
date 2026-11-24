//! 节点形状的真实轮廓（矢量后端用）：多边形近似、内部装饰线，以及把边的端点从外接矩形
//! 裁到真实轮廓上。
//!
//! 布局把边接在节点外接矩形的边上（字符格后端正好需要这样）。矢量后端画菱形、圆、六边形等
//! 非矩形形状时，箭头尖要落在形状的边上：[`clip_edges`] 沿首 / 尾段（总是横或竖）把端点
//! 推进到轮廓上。轮廓与绘制共用 [`node_outline`]，所以两者一致。

use crate::geom::{Geometry, NodeShape, Point, Prim, Rect, Role, ShapeKind};

/// 一个节点形状的矢量描述（坐标与外接矩形同单位）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outline {
    /// 闭合多边形，按顺序填充并描边；第一个是主轮廓（裁剪用），其余画在它后面
    /// （叠放的文档 / 矩形）或上面（沙漏的下半）。
    pub polys: Vec<Vec<Point>>,
    /// 画在主轮廓后面的多边形个数（`polys[1..=behind]` 先画）。
    pub behind: usize,
    /// 只描边的内部装饰线（子程序的竖线、圆柱的前沿、叉……）。
    pub lines: Vec<Vec<Point>>,
    /// 用描边色实心填充（实心圆、分叉条）。
    pub solid: bool,
    /// 主轮廓前面的多边形用描边色实心填充（终点圆的内圆）。
    pub front_solid: bool,
    /// 不画轮廓（纯文字节点、花括号的主轮廓只用来裁剪）。
    pub hidden: bool,
}

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// 椭圆弧上的点：中心 `(cx, cy)`、半径 `(rx, ry)`，角度从 `a0` 到 `a1`（弧度，y 向下），`n` 段。
fn arc(cx: f64, cy: f64, rx: f64, ry: f64, a0: f64, a1: f64, n: usize) -> Vec<Point> {
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f64 / n as f64;
            p(cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

fn rect_poly(r: Rect) -> Vec<Point> {
    vec![
        p(r.x, r.y),
        p(r.right(), r.y),
        p(r.right(), r.bottom()),
        p(r.x, r.bottom()),
    ]
}

/// 圆角矩形（半径 `rad`）。
fn rounded(r: Rect, rad: f64) -> Vec<Point> {
    use std::f64::consts::{FRAC_PI_2, PI};
    let rad = rad.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    if rad <= 0.0 {
        return rect_poly(r);
    }
    let n = 6;
    let mut out = Vec::new();
    out.extend(arc(
        r.right() - rad,
        r.y + rad,
        rad,
        rad,
        -FRAC_PI_2,
        0.0,
        n,
    ));
    out.extend(arc(
        r.right() - rad,
        r.bottom() - rad,
        rad,
        rad,
        0.0,
        FRAC_PI_2,
        n,
    ));
    out.extend(arc(r.x + rad, r.bottom() - rad, rad, rad, FRAC_PI_2, PI, n));
    out.extend(arc(r.x + rad, r.y + rad, rad, rad, PI, 1.5 * PI, n));
    out
}

fn ellipse(r: Rect, n: usize) -> Vec<Point> {
    let c = r.center();
    let mut v = arc(
        c.x,
        c.y,
        r.w / 2.0,
        r.h / 2.0,
        0.0,
        std::f64::consts::TAU,
        n,
    );
    v.pop();
    v
}

/// 波浪线：从 `(x0, y)` 到 `(x1, y)`，振幅 `a`，一个整周期。
fn wave(x0: f64, x1: f64, y: f64, a: f64, n: usize) -> Vec<Point> {
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            p(
                x0 + (x1 - x0) * t,
                y + a * (t * std::f64::consts::TAU).sin(),
            )
        })
        .collect()
}

fn shrink(r: Rect, d: f64) -> Rect {
    Rect::new(
        r.x + d,
        r.y + d,
        (r.w - 2.0 * d).max(0.0),
        (r.h - 2.0 * d).max(0.0),
    )
}

/// 文档形状（底边波浪）。
fn document(r: Rect) -> Vec<Point> {
    let a = (r.h * 0.08).min(6.0);
    let mut v = vec![p(r.x, r.y), p(r.right(), r.y), p(r.right(), r.bottom() - a)];
    v.extend(
        wave(r.right(), r.x, r.bottom() - a, a, 16)
            .into_iter()
            .skip(1),
    );
    v
}

/// 形状的矢量轮廓。`r` 是布局给的外接矩形。
pub fn node_outline(shape: NodeShape, r: Rect) -> Outline {
    use NodeShape::*;
    use std::f64::consts::{FRAC_PI_2, PI};
    let (x, y, w, h, rr, b) = (r.x, r.y, r.w, r.h, r.right(), r.bottom());
    let c = r.center();
    let mut o = Outline::default();
    let main = |poly: Vec<Point>| Outline {
        polys: vec![poly],
        ..Outline::default()
    };
    match shape {
        Rect | TaggedRect | LinedRect | DividedRect | WindowPane | Subroutine => {
            o = main(rect_poly(r));
            let inset = (w * 0.08).clamp(4.0, 10.0).min(w / 4.0);
            match shape {
                Subroutine => {
                    o.lines.push(vec![p(x + inset, y), p(x + inset, b)]);
                    o.lines.push(vec![p(rr - inset, y), p(rr - inset, b)]);
                }
                LinedRect => o.lines.push(vec![p(x + inset, y), p(x + inset, b)]),
                DividedRect => {
                    let d = (h * 0.2).min(12.0);
                    o.lines.push(vec![p(x, y + d), p(rr, y + d)]);
                }
                WindowPane => {
                    let d = (h * 0.2).min(10.0);
                    o.lines.push(vec![p(x, y + d), p(rr, y + d)]);
                    o.lines.push(vec![p(x + d, y), p(x + d, b)]);
                }
                TaggedRect => {
                    let t = (h * 0.25).min(10.0);
                    o.lines
                        .push(vec![p(rr - t, b), p(rr, b - t), p(rr, b), p(rr - t, b)]);
                }
                _ => {}
            }
        }
        Text => {
            o = main(rect_poly(r));
            o.hidden = true;
        }
        Round => o = main(rounded(r, (h * 0.2).min(8.0))),
        Stadium => o = main(rounded(r, h / 2.0)),
        Cylinder | LinedCylinder => {
            let ry = (h * 0.1).min(8.0).min(w / 4.0);
            let rx = w / 2.0;
            let mut v = arc(c.x, y + ry, rx, ry, PI, 2.0 * PI, 16);
            v.extend(arc(c.x, b - ry, rx, ry, 0.0, PI, 16));
            o = main(v);
            o.lines.push(arc(c.x, y + ry, rx, ry, 0.0, PI, 16));
            if shape == LinedCylinder {
                o.lines.push(arc(c.x, y + 2.5 * ry, rx, ry, 0.0, PI, 16));
            }
        }
        HorizontalCylinder => {
            let rx = (w * 0.1).min(8.0).min(h / 4.0);
            let ry = h / 2.0;
            let mut v = arc(rr - rx, c.y, rx, ry, -FRAC_PI_2, FRAC_PI_2, 16);
            v.extend(arc(x + rx, c.y, rx, ry, FRAC_PI_2, 1.5 * PI, 16));
            o = main(v);
            o.lines
                .push(arc(rr - rx, c.y, rx, ry, FRAC_PI_2, 1.5 * PI, 16));
        }
        Circle | DoubleCircle | SmallCircle | FilledCircle | FramedCircle | CrossCircle => {
            let d = w.min(h);
            let cr = crate::geom::Rect::new(c.x - d / 2.0, c.y - d / 2.0, d, d);
            o = main(ellipse(cr, 48));
            match shape {
                DoubleCircle => o.lines.push({
                    let mut v = ellipse(shrink(cr, (d * 0.07).clamp(2.0, 5.0)), 48);
                    v.push(v[0]);
                    v
                }),
                FilledCircle | SmallCircle => o.solid = true,
                FramedCircle => {
                    // 终点：外圈 + 实心内圆（内圆作为后画的多边形）。
                    o.polys.push(ellipse(shrink(cr, (d * 0.22).max(2.0)), 32));
                    o.front_solid = true;
                }
                CrossCircle => {
                    let k = d / 2.0 * std::f64::consts::FRAC_1_SQRT_2;
                    o.lines.push(vec![p(c.x - k, c.y - k), p(c.x + k, c.y + k)]);
                    o.lines.push(vec![p(c.x + k, c.y - k), p(c.x - k, c.y + k)]);
                }
                _ => {}
            }
        }
        Asymmetric => {
            // 缺口浅一些：文字区域左边只留了常规内边距。
            let n = (h * 0.3).min(w / 5.0);
            o = main(vec![p(x, y), p(rr, y), p(rr, b), p(x, b), p(x + n, c.y)]);
        }
        Diamond => o = main(vec![p(c.x, y), p(rr, c.y), p(c.x, b), p(x, c.y)]),
        Hexagon => {
            let m = (h / 2.0).min(w / 4.0);
            o = main(vec![
                p(x + m, y),
                p(rr - m, y),
                p(rr, c.y),
                p(rr - m, b),
                p(x + m, b),
                p(x, c.y),
            ]);
        }
        LeanRight | LeanLeft | Trapezoid | TrapezoidTop => {
            let s = (h / 2.0).min(w / 4.0);
            o = main(match shape {
                LeanRight => vec![p(x + s, y), p(rr, y), p(rr - s, b), p(x, b)],
                LeanLeft => vec![p(x, y), p(rr - s, y), p(rr, b), p(x + s, b)],
                Trapezoid => vec![p(x + s, y), p(rr - s, y), p(rr, b), p(x, b)],
                _ => vec![p(x, y), p(rr, y), p(rr - s, b), p(x + s, b)],
            });
        }
        Document => o = main(document(r)),
        LinedDocument => {
            o = main(document(r));
            let inset = (w * 0.08).clamp(4.0, 10.0);
            o.lines
                .push(vec![p(x + inset, y), p(x + inset, b - (h * 0.08).min(6.0))]);
        }
        TaggedDocument => {
            o = main(document(r));
            let t = (h * 0.25).min(10.0);
            let yb = b - (h * 0.08).min(6.0) * 2.0;
            o.lines
                .push(vec![p(rr - t, yb), p(rr, yb - t), p(rr, yb), p(rr - t, yb)]);
        }
        Documents | StackedRect => {
            let off = (w.min(h) * 0.08).clamp(2.0, 4.0);
            let front = crate::geom::Rect::new(x, y + 2.0 * off, w - 2.0 * off, h - 2.0 * off);
            let mid = crate::geom::Rect::new(x + off, y + off, w - 2.0 * off, h - 2.0 * off);
            let back = crate::geom::Rect::new(x + 2.0 * off, y, w - 2.0 * off, h - 2.0 * off);
            let make = |r: crate::geom::Rect| {
                if shape == Documents {
                    document(r)
                } else {
                    rect_poly(r)
                }
            };
            o.polys = vec![make(front), make(back), make(mid)];
            o.behind = 2;
        }
        NotchedRect => {
            let n = (h / 3.0).min(12.0);
            o = main(vec![p(x + n, y), p(rr, y), p(rr, b), p(x, b), p(x, y + n)]);
        }
        Delay => {
            let rad = (h / 2.0).min(w / 2.0);
            let mut v = vec![p(x, y)];
            v.extend(arc(rr - rad, c.y, rad, h / 2.0, -FRAC_PI_2, FRAC_PI_2, 16));
            v.push(p(x, b));
            o = main(v);
        }
        Fork => {
            o = main(rect_poly(r));
            o.solid = true;
        }
        Triangle => o = main(vec![p(c.x, y), p(rr, b), p(x, b)]),
        FlippedTriangle => o = main(vec![p(x, y), p(rr, y), p(c.x, b)]),
        Hourglass => {
            o.polys = vec![
                vec![p(x, y), p(rr, y), p(c.x, c.y)],
                vec![p(c.x, c.y), p(rr, b), p(x, b)],
            ];
        }
        BraceLeft | BraceRight | Braces => {
            o = main(rect_poly(r));
            o.hidden = true;
            let k = (w * 0.08).clamp(4.0, 10.0);
            let brace = |x0: f64, dir: f64| {
                // `{`（dir > 0，在左边）或 `}`（dir < 0，在右边）。
                let mut out = Vec::new();
                if dir > 0.0 {
                    out.push(p(x0 + 2.0 * k, y));
                    out.extend(arc(x0 + 2.0 * k, y + k, k, k, -FRAC_PI_2, -PI, 6));
                    out.extend(arc(x0, c.y - k, k, k, 0.0, FRAC_PI_2, 6));
                    out.extend(arc(x0, c.y + k, k, k, -FRAC_PI_2, 0.0, 6));
                    out.extend(arc(x0 + 2.0 * k, b - k, k, k, PI, FRAC_PI_2, 6));
                } else {
                    out.push(p(x0 - 2.0 * k, y));
                    out.extend(arc(x0 - 2.0 * k, y + k, k, k, -FRAC_PI_2, 0.0, 6));
                    out.extend(arc(x0, c.y - k, k, k, PI, FRAC_PI_2, 6));
                    out.extend(arc(x0, c.y + k, k, k, 1.5 * PI, PI, 6));
                    out.extend(arc(x0 - 2.0 * k, b - k, k, k, 0.0, FRAC_PI_2, 6));
                }
                out
            };
            if matches!(shape, BraceLeft | Braces) {
                o.lines.push(brace(x, 1.0));
            }
            if matches!(shape, BraceRight | Braces) {
                o.lines.push(brace(rr, -1.0));
            }
        }
        Bolt => {
            let pt = |fx: f64, fy: f64| p(x + w * fx, y + h * fy);
            o = main(vec![
                pt(0.3, 0.0),
                pt(0.8, 0.0),
                pt(0.58, 0.4),
                pt(0.9, 0.4),
                pt(0.2, 1.0),
                pt(0.42, 0.55),
                pt(0.1, 0.55),
            ]);
        }
        Flag => {
            let a = (h * 0.1).min(6.0);
            let mut v = wave(x, rr, y + a, a, 16);
            v.extend(wave(rr, x, b - a, a, 16));
            o = main(v);
        }
        BowRect => {
            let k = (w * 0.1).min(10.0);
            let mut v = vec![p(x + k, y), p(rr, y)];
            v.extend(
                arc(rr, c.y, k, h / 2.0, -FRAC_PI_2, -1.5 * PI, 12)
                    .into_iter()
                    .skip(1),
            );
            v.push(p(x + k, b));
            v.extend(
                arc(x + k, c.y, k, h / 2.0, FRAC_PI_2, 1.5 * PI, 12)
                    .into_iter()
                    .skip(1),
            );
            o = main(v);
        }
        SlopedRect => {
            let s = (h * 0.3).min(12.0);
            o = main(vec![p(x, y + s), p(rr, y), p(rr, b), p(x, b)]);
        }
        CurvedTrapezoid => {
            let rad = (h / 2.0).min(w / 4.0);
            let s = (h / 2.0).min(w / 6.0);
            let mut v = vec![p(x + s, y)];
            v.extend(arc(rr - rad, c.y, rad, h / 2.0, -FRAC_PI_2, FRAC_PI_2, 16));
            v.push(p(x + s, b));
            v.push(p(x, c.y));
            o = main(v);
        }
        NotchedPentagon => {
            let n = (h / 3.0).min(w / 4.0);
            o = main(vec![
                p(x + n, y),
                p(rr - n, y),
                p(rr, y + n),
                p(rr, b),
                p(x, b),
                p(x, y + n),
            ]);
        }
        Cloud => {
            let n = 64;
            let v = (0..n)
                .map(|i| {
                    let a = std::f64::consts::TAU * i as f64 / n as f64;
                    let bump = 0.88 + 0.12 * (5.0 * a).sin().abs();
                    p(
                        c.x + w / 2.0 * bump * a.cos(),
                        c.y + h / 2.0 * bump * a.sin(),
                    )
                })
                .collect();
            o = main(v);
        }
    }
    o
}

/// 射线 `from + t·d`（`t > 0`）与多边形边的最近交点参数。
fn ray_hit(poly: &[Point], from: Point, d: Point) -> Option<f64> {
    let n = poly.len();
    let mut best: Option<f64> = None;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let e = Point::new(b.x - a.x, b.y - a.y);
        let den = d.x * e.y - d.y * e.x;
        if den.abs() < 1e-12 {
            continue;
        }
        let w = Point::new(a.x - from.x, a.y - from.y);
        let t = (w.x * e.y - w.y * e.x) / den;
        let u = (w.x * d.y - w.y * d.x) / den;
        if t > 1e-9 && (-1e-9..=1.0 + 1e-9).contains(&u) && best.is_none_or(|bt| t < bt) {
            best = Some(t);
        }
    }
    best
}

/// 把端点 `end`（在 `r` 的边上）沿 `prev → end` 方向推进到形状的真实轮廓上；射线碰不到轮廓时
/// 原样返回。
pub fn clip_point(shape: NodeShape, r: Rect, prev: Point, end: Point) -> Point {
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
        .filter_map(|poly| ray_hit(poly, prev, d))
        .fold(None, |acc: Option<f64>, t| {
            Some(acc.map_or(t, |a| a.min(t)))
        });
    match best {
        // 只往里推（不越过外接矩形以外，也不退回到 prev 之前）。
        Some(t) if t >= len - 1e-6 => Point::new(prev.x + d.x * t, prev.y + d.y * t),
        _ => end,
    }
}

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
    let nodes: Vec<(Rect, NodeShape)> = geom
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

fn strictly_inside(r: &Rect, q: Point) -> bool {
    q.x > r.x + 1e-6 && q.x < r.right() - 1e-6 && q.y > r.y + 1e-6 && q.y < r.bottom() - 1e-6
}

/// 点是否在多边形内（射线法；边界上的点算不定）。测试与悬停用。
pub fn contains(poly: &[Point], q: Point) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > q.y) != (b.y > q.y) && q.x < (b.x - a.x) * (q.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// 点到多边形边界的最短距离。测试用。
pub fn distance_to_outline(poly: &[Point], q: Point) -> f64 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 0.0 {
                (((q.x - a.x) * dx + (q.y - a.y) * dy) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ((a.x + t * dx - q.x).powi(2) + (a.y + t * dy - q.y).powi(2)).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::PixelMetrics;
    use crate::{LayoutOptions, layout, parse};

    #[test]
    fn every_shape_has_a_closed_outline_inside_its_box() {
        let r = Rect::new(10.0, 20.0, 120.0, 60.0);
        let shapes = [
            NodeShape::Rect,
            NodeShape::Round,
            NodeShape::Stadium,
            NodeShape::Subroutine,
            NodeShape::Cylinder,
            NodeShape::HorizontalCylinder,
            NodeShape::LinedCylinder,
            NodeShape::Circle,
            NodeShape::DoubleCircle,
            NodeShape::SmallCircle,
            NodeShape::FilledCircle,
            NodeShape::FramedCircle,
            NodeShape::CrossCircle,
            NodeShape::Asymmetric,
            NodeShape::Diamond,
            NodeShape::Hexagon,
            NodeShape::LeanRight,
            NodeShape::LeanLeft,
            NodeShape::Trapezoid,
            NodeShape::TrapezoidTop,
            NodeShape::Text,
            NodeShape::Document,
            NodeShape::Documents,
            NodeShape::StackedRect,
            NodeShape::LinedRect,
            NodeShape::DividedRect,
            NodeShape::NotchedRect,
            NodeShape::Delay,
            NodeShape::Fork,
            NodeShape::Triangle,
            NodeShape::FlippedTriangle,
            NodeShape::Hourglass,
            NodeShape::BraceLeft,
            NodeShape::BraceRight,
            NodeShape::Braces,
            NodeShape::Bolt,
            NodeShape::Flag,
            NodeShape::BowRect,
            NodeShape::WindowPane,
            NodeShape::SlopedRect,
            NodeShape::CurvedTrapezoid,
            NodeShape::NotchedPentagon,
            NodeShape::TaggedRect,
            NodeShape::TaggedDocument,
            NodeShape::LinedDocument,
            NodeShape::Cloud,
        ];
        let loose = Rect::new(r.x - 0.5, r.y - 0.5, r.w + 1.0, r.h + 1.0);
        for s in shapes {
            let o = node_outline(s, r);
            assert!(!o.polys.is_empty(), "{s:?}");
            for poly in o.polys.iter().chain(&o.lines) {
                assert!(poly.len() >= 2, "{s:?}");
                for q in poly {
                    assert!(loose.contains(*q), "{s:?}: {q:?} 出界");
                }
            }
        }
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
        let q = clip_point(NodeShape::Diamond, r, p(50.0, -20.0), p(50.0, 0.0));
        assert!((q.y - 0.0).abs() < 1e-6);
        // 偏离中心 20：落到斜边上（y = 20 / 50 × 30 = 12）。
        let q = clip_point(NodeShape::Diamond, r, p(70.0, -20.0), p(70.0, 0.0));
        assert!(
            (q.x - 70.0).abs() < 1e-9 && (q.y - 12.0).abs() < 1e-6,
            "{q:?}"
        );
        // 从左边水平进来，落到左尖。
        let q = clip_point(NodeShape::Diamond, r, p(-30.0, 30.0), p(0.0, 30.0));
        assert!(q.x.abs() < 1e-6);
    }

    #[test]
    fn circle_endpoints_land_on_the_circle() {
        let src = "flowchart LR\n a((Start)) --> b{Decide}\n b -->|yes| c{{Hex}}\n b -->|no| d([Done])\n c --> e[/Lean/]\n e --> a";
        let parsed = parse(src).unwrap();
        let mut g = layout(&parsed, &PixelMetrics::new(14.0), &LayoutOptions::default()).unwrap();
        clip_edges(&mut g);
        let shapes: Vec<(Rect, NodeShape)> = g
            .prims
            .iter()
            .filter_map(|prim| match prim {
                Prim::Shape {
                    rect,
                    kind: ShapeKind::Node(s),
                    ..
                } => Some((*rect, *s)),
                _ => None,
            })
            .collect();
        let mut checked = 0;
        for prim in &g.prims {
            let Prim::Path { points, .. } = prim else {
                continue;
            };
            for q in [points[0], points[points.len() - 1]] {
                // 端点落在某个节点的真实轮廓上（距离 < 0.5px）。
                let near = shapes.iter().any(|(r, s)| {
                    let o = node_outline(*s, *r);
                    distance_to_outline(&o.polys[0], q) < 0.5
                });
                assert!(near, "{q:?} 不在任何轮廓上");
                checked += 1;
            }
        }
        assert!(checked >= 10);
    }
}
