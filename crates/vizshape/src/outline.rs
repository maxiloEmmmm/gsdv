//! 节点形状的几何（矢量后端与 G6 端点裁剪共用的一份定义）：每种 [`Symbol`] 的多边形轮廓与装饰线
//! （[`node_outline`]），以及射线与多边形求交（[`ray_nearest`]、[`ray_farthest`]）。
//!
//! 使用方：eguidiagram 画节点并把 flowchart 边端点裁到轮廓上（取最近交点：从外面射向形状），diagram 的
//! G6 网络图从节点中心朝邻居求端点（取最远交点：从形状内部射出）。
//!
//! 示例：`node_outline(Symbol::Diamond, Rect::new(0.0, 0.0, 20.0, 10.0)).polys[0]` -> 菱形 4 个顶点。

use crate::geom::{Point, Rect, Symbol};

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

/// 点的简写。示例：`p(1, 2)` -> `Point(1, 2)`。
fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// 椭圆弧上的点：中心 `(cx, cy)`、半径 `(rx, ry)`，角度从 `a0` 到 `a1`（弧度，y 向下），`n` 段。
///
/// 示例：`arc(0, 0, 1, 1, 0, π/2, 2)` -> `(1,0), (0.71,0.71), (0,1)`。
fn arc(cx: f64, cy: f64, rx: f64, ry: f64, a0: f64, a1: f64, n: usize) -> Vec<Point> {
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f64 / n as f64;
            p(cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

/// 矩形的四个顶点（左上起顺时针）。示例：`(0,0,20,10)` -> `[(0,0), (20,0), (20,10), (0,10)]`。
pub fn rect_poly(r: Rect) -> Vec<Point> {
    vec![
        p(r.x, r.y),
        p(r.right(), r.y),
        p(r.right(), r.bottom()),
        p(r.x, r.bottom()),
    ]
}

/// 圆角矩形（半径 `rad`，按半宽 / 半高截断）。示例：`(0,0,40,20)`、`8` -> 4 段 7 点的圆弧；`0` -> 4 个顶点。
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

/// 内接于 `r` 的椭圆，`n` 个点（不重复首点）。示例：`(0,0,20,20)`、`4` -> `(20,10), (10,20), (0,10), (10,0)`。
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

/// 波浪线：从 `(x0, y)` 到 `(x1, y)`，振幅 `a`，一个整周期，`n` 段。示例：`wave(0, 10, 5, 1, 4)` -> 5 个点，首尾 y = 5。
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

/// 四边各内缩 `d`（不小于 0 宽高）。示例：`(0,0,20,10)`、`2` -> `(2,2,16,6)`。
fn shrink(r: Rect, d: f64) -> Rect {
    Rect::new(
        r.x + d,
        r.y + d,
        (r.w - 2.0 * d).max(0.0),
        (r.h - 2.0 * d).max(0.0),
    )
}

/// 文档形状（底边波浪）。示例：`(0,0,100,50)` -> 上边两角、右下角，再沿底边波浪回到左下。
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
///
/// 示例：`Diamond`、`(0,0,20,10)` -> `polys[0] == [(10,0), (20,5), (10,10), (0,5)]`；`Text` -> 矩形、`hidden`。
pub fn node_outline(shape: Symbol, r: Rect) -> Outline {
    use Symbol::*;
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
        Ellipse => o = main(ellipse(r, 48)),
        Donut => {
            // 外圆 + 内圆线（内半径是外半径的一半，G6 `innerR: 50%`）。
            let d = w.min(h);
            let cr = crate::geom::Rect::new(c.x - d / 2.0, c.y - d / 2.0, d, d);
            o = main(ellipse(cr, 48));
            let mut inner = ellipse(shrink(cr, d / 4.0), 32);
            inner.push(inner[0]);
            o.lines.push(inner);
        }
        Star => {
            // G6 `getStarPoints`：外半径 = 短边一半，内半径 = 外半径 × 3/8，第一个尖朝上。
            let (ro, ri) = (w.min(h) / 2.0, w.min(h) / 2.0 * 0.375);
            o = main(
                (0..10)
                    .map(|k| {
                        let rad = if k % 2 == 0 { ro } else { ri };
                        let a = -FRAC_PI_2 + k as f64 * PI / 5.0;
                        p(c.x + rad * a.cos(), c.y + rad * a.sin())
                    })
                    .collect(),
            );
        }
        PointyHexagon => {
            // G6 `getHexagonPoints`：外接圆半径 = 短边一半，上下是尖。
            let rad = w.min(h) / 2.0;
            o = main(
                (0..6)
                    .map(|k| {
                        let a = -FRAC_PI_2 + k as f64 * PI / 3.0;
                        p(c.x + rad * a.cos(), c.y + rad * a.sin())
                    })
                    .collect(),
            );
        }
        TriangleLeft => o = main(vec![p(x, c.y), p(rr, y), p(rr, b)]),
        TriangleRight => o = main(vec![p(rr, c.y), p(x, b), p(x, y)]),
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

/// 射线 `from + t·d`（`t > 1e-9`）与多边形各边的**最近**交点参数（从形状外射向它：第一次碰到的边）。
///
/// 示例：正方形 `(0,0)-(10,10)`、从 `(-5, 5)` 朝 `(1, 0)` -> `Some(5)`；背向形状 -> `None`。
pub fn ray_nearest(poly: &[Point], from: Point, d: Point) -> Option<f64> {
    ray_hits(poly, from, d)
        .filter(|&t| t > 1e-9)
        .fold(None, |best, t| Some(best.map_or(t, |b: f64| b.min(t))))
}

/// 射线 `from + t·d`（`t ≥ 0`）与多边形各边的**最远**交点参数（从形状内部射出：星形相对中心是星形区域，
/// 射线只穿出一次；取最远的那个容忍顶点上的数值误差）。
///
/// 示例：菱形 `(0,0,20,10)`、从中心 `(10, 5)` 朝 `(1, 0)` -> `Some(10)`（右尖）。
pub fn ray_farthest(poly: &[Point], from: Point, d: Point) -> Option<f64> {
    ray_hits(poly, from, d)
        .filter(|&t| t >= 0.0)
        .fold(None, |best, t| Some(best.map_or(t, |b: f64| b.max(t))))
}

/// 射线 `from + t·d` 与多边形每条边（含首尾相接的那条）的交点参数 `t`（任意符号；平行的边跳过）。
///
/// 示例：正方形 `(0,0)-(10,10)`、从 `(5, 5)` 朝 `(1, 0)` -> `5`（右边）与 `-5`（左边）。
fn ray_hits(poly: &[Point], from: Point, d: Point) -> impl Iterator<Item = f64> + '_ {
    let n = poly.len();
    (0..n).filter_map(move |i| {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let e = Point::new(b.x - a.x, b.y - a.y);
        let den = d.x * e.y - d.y * e.x;
        if den.abs() < 1e-12 {
            return None;
        }
        let w = Point::new(a.x - from.x, a.y - from.y);
        let t = (w.x * e.y - w.y * e.x) / den;
        let u = (w.x * d.y - w.y * d.x) / den;
        (-1e-9..=1.0 + 1e-9).contains(&u).then_some(t)
    })
}

/// 点是否在多边形内（射线法；边界上的点算不定）。
///
/// 示例：正方形 `(0,0)-(10,10)`：`(5,5)` -> `true`；`(15,5)` -> `false`。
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

/// 点到多边形边界的最短距离（测试检查端点落在轮廓上）。
///
/// 示例：正方形 `(0,0)-(10,10)`、`(5,5)` -> `5`。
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
#[path = "outline_test.rs"]
mod tests;
