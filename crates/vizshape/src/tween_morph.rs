//! 过渡里单个图元的变换：按动效属性把起点值搬进终点图元（[`morph_pair`]）、交叉淡化的两份（[`cross`]）、
//! enter / exit 的收放（[`squeeze`]），以及样式 / 外框的取值规则。
//!
//! 示例：节点平移（POSITION）-> `morph_pair(新, 旧, POSITION)` 的起点外框中心是旧的、尺寸与颜色是新的。

use crate::geom::{Paint, Point, Prim, Rect, Role};
use crate::motion::Fields;
use crate::style::Rgb;
use crate::tween::MIN_SCALE;
use crate::tween_dense::match_counts;

/// 位置类属性：插值外框中心 / 折线点。
pub(crate) const MOVES: Fields = Fields(Fields::POSITION.0 | Fields::PATH.0);
/// 尺寸类属性：插值外框宽高。
pub(crate) const SIZES: Fields = Fields(Fields::SIZE.0 | Fields::PATH.0);
/// 几何类属性：插值折线 / 多边形的点。
pub(crate) const GEOM: Fields = Fields(Fields::POSITION.0 | Fields::PATH.0 | Fields::SIZE.0);

/// 图元的点（折线 / 多边形）。示例：`Shape` -> `None`。
pub(crate) fn points_mut(p: &mut Prim) -> Option<&mut Vec<Point>> {
    match p {
        Prim::Path { points, .. } | Prim::Polygon { points, .. } => Some(points),
        _ => None,
    }
}

/// 改图元的 Role。示例：`set_role(&mut p, Role::Node(7))` -> `p.role() == Node(7)`。
pub(crate) fn set_role(p: &mut Prim, r: Role) {
    match p {
        Prim::Shape { role, .. }
        | Prim::Path { role, .. }
        | Prim::Text { role, .. }
        | Prim::Polygon { role, .. } => *role = r,
    }
}

/// enter / exit 的起 / 终点变换参数：有收放目标且动 `POSITION` / `PATH` 时去目标位置，否则留在原处；
/// 带 `SIZE`（或收放时带 `PATH`）时缩到 [`MIN_SCALE`]。
///
/// 示例：折叠、边 `PATH` -> `(目标, 0.05)`；`zoom-in`（SIZE | OPACITY）、无目标 -> `(e, 0.05)`；淡入 -> `(e, 1)`。
pub(crate) fn squeeze_params(e: Point, target: Option<Point>, fields: Fields) -> (Point, f64) {
    let dst = match target {
        Some(t) if fields.intersects(MOVES) => t,
        _ => e,
    };
    let shrink =
        fields.contains(Fields::SIZE) || (target.is_some() && fields.contains(Fields::PATH));
    (dst, if shrink { MIN_SCALE } else { 1.0 })
}

/// 以 `e` 为参照，把图元的几何映射成 `dst + (p − e)·s`（外框中心同样映射、宽高乘 `s`，字号不变）。
///
/// 示例：形状 `(0, 0, 10, 10)`、`e = (5, 5)`、`dst = (105, 5)`、`s = 1` -> `(100, 0, 10, 10)`。
pub(crate) fn squeeze(p: &mut Prim, e: Point, dst: Point, s: f64) {
    if e == dst && s == 1.0 {
        return;
    }
    let map = |q: Point| Point::new(dst.x + (q.x - e.x) * s, dst.y + (q.y - e.y) * s);
    match p {
        Prim::Shape { rect, .. } | Prim::Text { rect, .. } => {
            let c = map(rect.center());
            let (w, h) = (rect.w * s, rect.h * s);
            *rect = Rect::new(c.x - w / 2.0, c.y - h / 2.0, w, h);
        }
        Prim::Path { points, .. } | Prim::Polygon { points, .. } => {
            for q in points {
                *q = map(*q);
            }
        }
    }
}

/// 配对插值的一对：终点 = `b`（点数可能补齐），起点 = `b` 的副本按 `fields` 取 `src` 的值。
///
/// 示例：节点平移（POSITION）-> 起点外框中心是 `src` 的、尺寸是 `b` 的；颜色没列 -> 起点颜色 = 终点颜色。
pub(crate) fn morph_pair(b: &Prim, src: &Prim, fields: Fields) -> (Prim, Prim) {
    let mut b = b.clone();
    let mut a = b.clone();
    if let (Some(ap), Some(bp)) = (points_mut(&mut a), points_of(src)) {
        if fields.intersects(GEOM) {
            let mut from_pts = bp.to_vec();
            let closed = matches!(src, Prim::Polygon { .. });
            let to_pts = points_mut(&mut b).expect("同变体");
            match_counts(&mut from_pts, to_pts, closed);
            *ap = from_pts;
        }
    } else {
        take_rect(&mut a, src, fields);
    }
    take_style(&mut a, src, fields);
    (a, b)
}

/// 交叉淡化：返回 `(旧图元起点, 新图元起点, 新图元终点)`。动几何时折线两边补成同样的点数（旧图元起点用
/// 补齐的旧点、新图元起点用补齐的旧点），外框类图元的新图元起点取旧图元的位置 / 尺寸；样式按 `fields` 取旧值。
///
/// 示例：节点文字 "a" → "b" 且平移 -> 新文字从旧文字的位置出发。
pub(crate) fn cross(old: &Prim, new: &Prim, fields: Fields) -> (Prim, Prim, Prim) {
    let mut ghost = old.clone();
    let mut b = new.clone();
    let mut a = new.clone();
    if let (Some(gp), Some(bp)) = (points_mut(&mut ghost), points_mut(&mut b)) {
        if fields.intersects(GEOM) {
            let closed = matches!(old, Prim::Polygon { .. });
            match_counts(gp, bp, closed);
            let ap = points_mut(&mut a).expect("同变体");
            ap.clone_from(gp);
        }
    } else {
        take_rect(&mut a, old, fields);
    }
    take_style(&mut a, old, fields);
    (ghost, a, b)
}

/// 交叉淡化旧图元的终点点列（补齐后的新点）；不动几何或不是折线时 `None`。
///
/// 示例：旧折线 2 点、新折线 3 点、PATH -> `Some(新的 3 点)`，旧图元起点也补成 3 点。
pub(crate) fn cross_points(old: &Prim, new: &Prim, fields: Fields) -> Option<Vec<Point>> {
    if !fields.intersects(GEOM) {
        return None;
    }
    let mut a = points_of(old)?.to_vec();
    let mut b = points_of(new)?.to_vec();
    match_counts(&mut a, &mut b, matches!(old, Prim::Polygon { .. }));
    Some(b)
}

/// 图元的点（只读）。示例：`Path` -> `Some(points)`。
pub(crate) fn points_of(p: &Prim) -> Option<&[Point]> {
    match p {
        Prim::Path { points, .. } | Prim::Polygon { points, .. } => Some(points),
        _ => None,
    }
}

/// 外框类图元按 `fields` 取 `src` 的外框：动位置取中心，动尺寸取宽高（都动时整个取）；文字转角随位置。
///
/// 示例：POSITION、`dst (0,0,10,10)`、`src (100,0,20,20)` -> `(105, 5, 10, 10)`（中心 (110,10)，尺寸不变）。
pub(crate) fn take_rect(dst: &mut Prim, src: &Prim, fields: Fields) {
    let (moves, sizes) = (fields.intersects(MOVES), fields.intersects(SIZES));
    let (rect, sr) = match (dst, src) {
        (Prim::Shape { rect, .. }, Prim::Shape { rect: sr, .. }) => (rect, sr),
        (
            Prim::Text { rect, angle, .. },
            Prim::Text {
                rect: sr,
                angle: sa,
                ..
            },
        ) => {
            if moves {
                *angle = *sa;
            }
            (rect, sr)
        }
        _ => return,
    };
    match (moves, sizes) {
        (true, true) => *rect = *sr,
        (false, false) => {}
        _ => {
            let c = if moves { sr.center() } else { rect.center() };
            let (w, h) = if sizes {
                (sr.w, sr.h)
            } else {
                (rect.w, rect.h)
            };
            *rect = Rect::new(c.x - w / 2.0, c.y - h / 2.0, w, h);
        }
    }
}

/// 按 `fields` 取 `src` 的样式：颜色两边都有时取（否则保持 `dst` 的，即终点值）、线宽两边都为正时取。
///
/// 示例：FILL、`dst.fill = Some(红)`、`src.fill = Some(蓝)` -> 蓝；`src.fill = None` -> 仍是红。
pub(crate) fn take_style(dst: &mut Prim, src: &Prim, fields: Fields) {
    match (dst, src) {
        (Prim::Shape { paint, .. }, Prim::Shape { paint: sp, .. })
        | (Prim::Polygon { paint, .. }, Prim::Polygon { paint: sp, .. }) => {
            take_paint(paint, sp, fields)
        }
        (Prim::Path { stroke, .. }, Prim::Path { stroke: ss, .. }) => {
            if fields.contains(Fields::STROKE) {
                take_color(&mut stroke.color, ss.color);
            }
            if fields.contains(Fields::LINE_WIDTH) {
                take_width(&mut stroke.width, ss.width);
            }
        }
        (Prim::Text { color, .. }, Prim::Text { color: sc, .. })
            if fields.contains(Fields::TEXT) =>
        {
            take_color(color, *sc)
        }
        _ => {}
    }
}

/// [`take_style`] 的填充与描边部分。示例：STROKE -> 只换描边色。
fn take_paint(dst: &mut Paint, src: &Paint, fields: Fields) {
    if fields.contains(Fields::FILL) {
        take_color(&mut dst.fill, src.fill);
    }
    if fields.contains(Fields::STROKE) {
        take_color(&mut dst.stroke, src.stroke);
    }
    if fields.contains(Fields::LINE_WIDTH) {
        take_width(&mut dst.stroke_width, src.stroke_width);
    }
    if fields.contains(Fields::TEXT) {
        take_color(&mut dst.text, src.text);
    }
}

/// 颜色两边都有时取 `src`。示例：`Some(a)`、`Some(b)` -> `Some(b)`；`Some(a)`、`None` -> `Some(a)`。
fn take_color(dst: &mut Option<Rgb>, src: Option<Rgb>) {
    if dst.is_some() && src.is_some() {
        *dst = src;
    }
}

/// 线宽两边都为正时取 `src`（0 宽的描边不画，插值会改变结构）。示例：`Some(1)`、`Some(3)` -> `Some(3)`。
fn take_width(dst: &mut Option<f32>, src: Option<f32>) {
    if let (Some(a), Some(b)) = (*dst, src)
        && a > 0.0
        && b > 0.0
    {
        *dst = src;
    }
}
