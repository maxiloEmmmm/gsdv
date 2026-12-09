//! 过渡的逐帧部分：插值一帧（[`frame_into`]，稳态不分配）、中断快照（[`snapshot`]）、结构一致性检查
//! （[`same_structure`]）。
//!
//! 插值规则：外框 / 点 / 线宽 / 文字转角按缓动进度线性插值（back / elastic 可越界，宽高不小于 0），颜色两边都有时
//! 按 sRGB 通道线性插值（进度夹到 [0, 1]）否则取终点，透明度按轨道起止，字号不插值。
//!
//! 示例：`from` 形状 x=0、`to` x=100、线性 1000 ms -> `frame_into(500)` 的 x = 50。

use crate::geom::{Geometry, Paint, Point, Prim, Rect};
use crate::motion::Ease;
use crate::style::Rgb;
use crate::tween::{SNAPSHOT_MIN_ALPHA, Tween};

/// 逐帧插值。示例：见 [`Tween::frame_into`]。
pub(crate) fn frame_into(tw: &Tween, t: f32, out: &mut Geometry, alpha: &mut Vec<f32>) {
    let (a, b) = (&tw.from, &tw.to);
    if !same_structure(out, b) {
        // 第一帧（或换了一次过渡）：按终点的结构建好，之后只改数值。
        out.clone_from(b);
    } else {
        if out.keys != b.keys {
            out.keys.clone_from(&b.keys);
        }
        if out.flows != b.flows {
            out.flows.clone_from(&b.flows);
        }
        if out.pulses != b.pulses {
            out.pulses.clone_from(&b.pulses);
        }
        if out.motion != b.motion {
            out.motion.clone_from(&b.motion);
        }
        if out.theme != b.theme || out.theme_variables != b.theme_variables {
            out.theme.clone_from(&b.theme);
            out.theme_variables.clone_from(&b.theme_variables);
        }
    }
    let g = if tw.total > 0.0 {
        f64::from((t / tw.total).clamp(0.0, 1.0))
    } else {
        1.0
    };
    out.width = lerp(a.width, b.width, g);
    out.height = lerp(a.height, b.height, g);
    alpha.clear();
    alpha.reserve(tw.tracks.len());
    // 相邻轨道多半时序相同：记住上一条的进度，省掉重复的缓动求值（贝塞尔要解三次方程）。
    let mut memo: Option<(f32, f32, Ease, f32)> = None;
    for (((o, pa), pb), tr) in out
        .prims
        .iter_mut()
        .zip(&a.prims)
        .zip(&b.prims)
        .zip(&tw.tracks)
    {
        let p = match memo {
            Some((d, u, e, p)) if d == tr.delay && u == tr.duration && e == tr.ease => p,
            _ => {
                let p = tr.progress(t);
                memo = Some((tr.delay, tr.duration, tr.ease, p));
                p
            }
        };
        lerp_prim(o, pa, pb, p);
        let [a0, a1] = tr.alpha;
        alpha.push(lerp32(a0, a1, p.clamp(0.0, 1.0)).clamp(0.0, 1.0));
    }
}

/// 中断快照。示例：见 [`Tween::snapshot`]。
pub(crate) fn snapshot(tw: &Tween, t: f32) -> Geometry {
    let mut g = Geometry::default();
    let mut alpha = Vec::new();
    frame_into(tw, t, &mut g, &mut alpha);
    let mut i = 0;
    g.prims.retain(|_| {
        let keep = !tw.tracks[i].leaving && alpha[i] >= SNAPSHOT_MIN_ALPHA;
        i += 1;
        keep
    });
    g
}

/// `f64` 线性插值，端点精确（`p = 0` -> `a`、`p = 1` -> `b`）。示例：`lerp(0, 10, 0.25) -> 2.5`。
fn lerp(a: f64, b: f64, p: f64) -> f64 {
    a * (1.0 - p) + b * p
}

/// `f32` 线性插值，端点精确。示例：`lerp32(1, 3, 0.5) -> 2`。
fn lerp32(a: f32, b: f32, p: f32) -> f32 {
    a * (1.0 - p) + b * p
}

/// 点插值。示例：`(0,0)`、`(10,20)`、0.5 -> `(5,10)`。
fn lerp_pt(a: Point, b: Point, p: f64) -> Point {
    Point::new(lerp(a.x, b.x, p), lerp(a.y, b.y, p))
}

/// 外框插值（宽高不小于 0：back / elastic 越界时）。示例：`(0,0,10,10)`、`(10,0,20,10)`、0.5 -> `(5,0,15,10)`。
fn lerp_rect(a: &Rect, b: &Rect, p: f64) -> Rect {
    Rect::new(
        lerp(a.x, b.x, p),
        lerp(a.y, b.y, p),
        lerp(a.w, b.w, p).max(0.0),
        lerp(a.h, b.h, p).max(0.0),
    )
}

/// 颜色：两边都有时按 sRGB 通道插值（进度夹到 [0, 1]），否则取终点。
///
/// 示例：`Some(黑)`、`Some(白)`、0.5 -> `Some(Rgb(128, 128, 128))`；`None`、`Some(红)` -> `Some(红)`。
fn lerp_color(a: Option<Rgb>, b: Option<Rgb>, p: f32) -> Option<Rgb> {
    match (a, b) {
        (Some(x), Some(y)) if x != y => Some(x.mix(y, p)),
        _ => b,
    }
}

/// 线宽：两边都有时插值（不小于 0），否则取终点。示例：`Some(1)`、`Some(3)`、0.5 -> `Some(2)`。
fn lerp_width(a: Option<f32>, b: Option<f32>, p: f32) -> Option<f32> {
    match (a, b) {
        (Some(x), Some(y)) => Some(lerp32(x, y, p).max(0.0)),
        _ => b,
    }
}

/// 样式插值。示例：填充红 → 蓝、0.5 -> 紫。
fn lerp_paint(o: &mut Paint, a: &Paint, b: &Paint, p: f32) {
    let c = p.clamp(0.0, 1.0);
    o.fill = lerp_color(a.fill, b.fill, c);
    o.stroke = lerp_color(a.stroke, b.stroke, c);
    o.text = lerp_color(a.text, b.text, c);
    o.stroke_width = lerp_width(a.stroke_width, b.stroke_width, p);
}

/// 点列插值（三者长度相同）。示例：`[(0,0)]`、`[(10,0)]`、0.5 -> `[(5,0)]`。
fn lerp_points(o: &mut [Point], a: &[Point], b: &[Point], p: f64) {
    for ((q, &x), &y) in o.iter_mut().zip(a).zip(b) {
        *q = lerp_pt(x, y, p);
    }
}

/// 一个图元插值进 `o`（`o` 与 `b` 结构相同，只改数值）。
///
/// 示例：形状 x 0 → 100、`p = 0.5` -> `o` 的 x = 50。
fn lerp_prim(o: &mut Prim, a: &Prim, b: &Prim, p: f32) {
    let q = f64::from(p);
    match (o, a, b) {
        (
            Prim::Shape { rect, paint, .. },
            Prim::Shape {
                rect: ra,
                paint: pa,
                ..
            },
            Prim::Shape {
                rect: rb,
                paint: pb,
                ..
            },
        ) => {
            *rect = lerp_rect(ra, rb, q);
            lerp_paint(paint, pa, pb, p);
        }
        (
            Prim::Path { points, stroke, .. },
            Prim::Path {
                points: qa,
                stroke: sa,
                ..
            },
            Prim::Path {
                points: qb,
                stroke: sb,
                ..
            },
        ) => {
            lerp_points(points, qa, qb, q);
            stroke.color = lerp_color(sa.color, sb.color, p.clamp(0.0, 1.0));
            stroke.width = lerp_width(sa.width, sb.width, p);
        }
        (
            Prim::Text {
                rect, color, angle, ..
            },
            Prim::Text {
                rect: ra,
                color: ca,
                angle: aa,
                ..
            },
            Prim::Text {
                rect: rb,
                color: cb,
                angle: ab,
                ..
            },
        ) => {
            *rect = lerp_rect(ra, rb, q);
            *color = lerp_color(*ca, *cb, p.clamp(0.0, 1.0));
            *angle = lerp(*aa, *ab, q);
        }
        (
            Prim::Polygon { points, paint, .. },
            Prim::Polygon {
                points: qa,
                paint: pa,
                ..
            },
            Prim::Polygon {
                points: qb,
                paint: pb,
                ..
            },
        ) => {
            lerp_points(points, qa, qb, q);
            lerp_paint(paint, pa, pb, p);
        }
        // 结构不同（不该发生）：直接取终点。
        (o, _, b) => o.clone_from(b),
    }
}

/// 结构检查。示例：见 [`crate::tween::same_structure`]。
pub(crate) fn same_structure(a: &Geometry, b: &Geometry) -> bool {
    a.prims.len() == b.prims.len()
        && a.curve == b.curve
        && a.edge_curves == b.edge_curves
        && a.prims.iter().zip(&b.prims).all(|(p, q)| same_prim(p, q))
}

/// 颜色 / 线宽的"有无"相同（线宽还要正负相同）。示例：`Some(1)` 对 `Some(0)` -> `false`。
fn same_width(a: Option<f32>, b: Option<f32>) -> bool {
    a.is_some() == b.is_some() && a.is_some_and(|w| w > 0.0) == b.is_some_and(|w| w > 0.0)
}

/// 样式的结构相同：不填充、虚线、各颜色的有无、线宽的有无与正负。示例：`fill: None` 对 `Some(红)` -> `false`。
fn same_paint(a: &Paint, b: &Paint) -> bool {
    a.no_fill == b.no_fill
        && a.dashed == b.dashed
        && a.fill.is_some() == b.fill.is_some()
        && a.stroke.is_some() == b.stroke.is_some()
        && a.text.is_some() == b.text.is_some()
        && same_width(a.stroke_width, b.stroke_width)
}

/// 两个图元结构相同（变体、Role、点数、文字 / 字体 / 对齐 / 背景、形状种类、标记、线型、样式的有无）。
///
/// 示例：同一节点不同位置 -> `true`；文字 "a" 对 "b" -> `false`。
fn same_prim(p: &Prim, q: &Prim) -> bool {
    if p.role() != q.role() {
        return false;
    }
    match (p, q) {
        (
            Prim::Shape {
                kind: ka,
                paint: pa,
                ..
            },
            Prim::Shape {
                kind: kb,
                paint: pb,
                ..
            },
        ) => ka == kb && same_paint(pa, pb),
        (
            Prim::Path {
                points: qa,
                stroke: sa,
                start: s0,
                end: e0,
                ..
            },
            Prim::Path {
                points: qb,
                stroke: sb,
                start: s1,
                end: e1,
                ..
            },
        ) => {
            qa.len() == qb.len()
                && sa.kind == sb.kind
                && sa.color.is_some() == sb.color.is_some()
                && same_width(sa.width, sb.width)
                && s0 == s1
                && e0 == e1
        }
        (
            Prim::Text {
                label: la,
                align: aa,
                font: fa,
                color: ca,
                background: ba,
                ..
            },
            Prim::Text {
                label: lb,
                align: ab,
                font: fb,
                color: cb,
                background: bb,
                ..
            },
        ) => la == lb && aa == ab && fa == fb && ba == bb && ca.is_some() == cb.is_some(),
        (
            Prim::Polygon {
                points: qa,
                paint: pa,
                ..
            },
            Prim::Polygon {
                points: qb,
                paint: pb,
                ..
            },
        ) => qa.len() == qb.len() && same_paint(pa, pb),
        _ => false,
    }
}

#[cfg(test)]
#[path = "tween_frame_test.rs"]
mod tests;
