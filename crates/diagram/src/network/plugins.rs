//! 静态插件的几何（G6 `title` / `legend` / `hull`）：轮廓画在所有元素下面，标题与图例摆在内容外面。
//!
//! 数据（分类、颜色、成员）由前端算好放进 [`NetPlugins`]；这里只按输出单位（像素 1:1 或字符格）摆放：
//!
//! ```text
//! hull：成员节点框（输出单位）→ 像素里的中心与半宽 → 凸包 → 向外扩（圆角 / 尖角）→ Prim::Polygon（+ 标签）
//! title / legend：内容的外接框 → 标题在上、图例按 side 摆在四周 → Prim::Text / Shape / Path（图例项带
//! `Role::Legend(i)`）
//! ```

use super::layout::{Measured, Units, measure};
use super::{
    HAlign, HullCorner, LegendMarker, LegendSide, NetHull, NetLabel, NetPlugins, Placement,
};
use vizshape::geom::{
    Align, LineKind, Marker, Paint, Point, Prim, Rect, Role, ShapeKind, Stroke, Symbol,
};
use vizshape::metrics::Metrics;
use vizshape::style::Rgb;

/// 圆角每段最多转过的角度（弧度）：15°，放大几倍也看不出折线。
const ARC_STEP: f64 = std::f64::consts::PI / 12.0;

/// 轮廓图元（画在所有元素之前）。`node_rects` 是节点框，`member_rects` 是节点框并上标签（输出单位）。
///
/// 示例：两个成员、圆角、留白 10 -> 一个胶囊形的 `Prim::Polygon`（有标签时再加一个 `Prim::Text`）。
pub(super) fn hull_prims(
    plugins: &NetPlugins,
    node_rects: &[Rect],
    member_rects: &[Rect],
    metrics: &dyn Metrics,
    u: Units,
) -> Vec<Prim> {
    let mut out = Vec::new();
    for hull in &plugins.hulls {
        let Some(points) = hull_outline(hull, node_rects, member_rects, u) else {
            continue;
        };
        let bottom = points
            .iter()
            .fold(None::<Point>, |b, p| match b {
                Some(b) if b.y >= p.y => Some(b),
                _ => Some(*p),
            })
            .unwrap_or(Point::new(0.0, 0.0));
        out.push(Prim::Polygon {
            points,
            paint: Paint {
                fill: hull.fill,
                no_fill: hull.fill.is_none(),
                stroke: hull.stroke,
                stroke_width: Some(hull.stroke_width),
                ..Paint::default()
            },
            role: Role::Decoration,
        });
        if let Some(l) = &hull.label
            && let Some(m) = measure(l, metrics, u)
        {
            // G6 `Contour` 的标签默认在轮廓最下面（`labelPlacement: bottom`、贴着轮廓）。
            let gap = if u.cells { 0.0 } else { 2.0 };
            let rect = u.snap(Rect::new(
                bottom.x - m.size.0 / 2.0,
                bottom.y + gap,
                m.size.0,
                m.size.1,
            ));
            out.extend(label_prims(l, hull.label_bg, m, rect, u));
        }
    }
    out
}

/// 标签（可带有色底）：矢量后端先画一个圆角底，字符格里底色换成文字色（格子里没有小圆角框）。
///
/// 示例：`labelBackgroundFill: #1783FF`、白字 -> 矢量 `[圆角框, 白字]`；字符格 `[蓝字]`。
fn label_prims(l: &NetLabel, bg: Option<Rgb>, m: Measured, rect: Rect, u: Units) -> Vec<Prim> {
    let role = Role::Decoration;
    let mut out = Vec::new();
    let mut color = l.color;
    if let Some(bg) = bg {
        if u.cells {
            color = Some(bg);
        } else {
            out.push(Prim::Shape {
                rect: Rect::new(rect.x - 3.0, rect.y - 1.0, rect.w + 6.0, rect.h + 2.0),
                kind: ShapeKind::Node(Symbol::Round),
                paint: Paint {
                    fill: Some(bg),
                    stroke: Some(bg),
                    stroke_width: Some(1.0),
                    ..Paint::default()
                },
                role,
            });
        }
    }
    out.push(Prim::Text {
        rect,
        label: m.label,
        align: Align::Center,
        font: m.font,
        color,
        background: false,
        angle: 0.0,
        role,
    });
    out
}

/// 轮廓的顶点（输出单位）。成员没有画出来（下标越界、全部被折叠）时 `None`。
///
/// 为什么在像素里算：字符格的列宽与行高不同（1:2），圆角在格子里要按像素是圆的，换回去才不扁。
///
/// 示例：一个成员、半宽 16、留白 10 -> 以节点中心为圆心、半径 26 的圆（24 段）。
fn hull_outline(
    hull: &NetHull,
    node_rects: &[Rect],
    member_rects: &[Rect],
    u: Units,
) -> Option<Vec<Point>> {
    let mut centers: Vec<Point> = Vec::new();
    let mut half = 0.0f64;
    for &i in &hull.members {
        let c = node_rects.get(i)?.center();
        let m = member_rects.get(i)?;
        centers.push(Point::new(c.x / u.sx, c.y / u.sy));
        // G6：成员渲染框（含标签）从节点位置量出的半边长的最大值 + padding。
        let reach = [
            (c.x - m.x) / u.sx,
            (m.right() - c.x) / u.sx,
            (c.y - m.y) / u.sy,
            (m.bottom() - c.y) / u.sy,
        ];
        half = reach.into_iter().fold(half, f64::max);
    }
    if centers.is_empty() {
        return None;
    }
    let pad = half + hull.padding.clamp(0.0, 1_000.0);
    let pts = convex_hull(centers);
    let outline = match hull.corner {
        HullCorner::Rounded => rounded(&pts, pad),
        HullCorner::Sharp => sharp(&pts, pad),
    };
    let out: Vec<Point> = outline
        .into_iter()
        .map(|p| Point::new(p.x * u.sx, p.y * u.sy))
        .collect();
    out.iter()
        .all(|p| p.x.is_finite() && p.y.is_finite())
        .then_some(out)
}

/// 凸包（Andrew 单调链），去掉重合与共线的点；结果按屏幕坐标逆时针（数学坐标顺时针）。
///
/// 示例：正方形四角加中心 -> 四个角。
fn convex_hull(mut pts: Vec<Point>) -> Vec<Point> {
    pts.retain(|p| p.x.is_finite() && p.y.is_finite());
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    pts.dedup_by(|a, b| (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9);
    if pts.len() < 3 {
        return pts;
    }
    let cross =
        |o: Point, a: Point, b: Point| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut lower: Vec<Point> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<Point> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// 从圆心 `c` 沿角度 `a0` 到 `a1`（取短的方向）的圆弧点（含两端）。示例：0 到 π/2 -> 7 个点。
fn arc(out: &mut Vec<Point>, c: Point, r: f64, a0: f64, a1: f64) {
    let mut d = a1 - a0;
    while d > std::f64::consts::PI {
        d -= std::f64::consts::TAU;
    }
    while d < -std::f64::consts::PI {
        d += std::f64::consts::TAU;
    }
    let n = ((d.abs() / ARC_STEP).ceil() as usize).max(1);
    for k in 0..=n {
        let a = a0 + d * k as f64 / n as f64;
        out.push(Point::new(c.x + r * a.cos(), c.y + r * a.sin()));
    }
}

/// 凸包每条边朝外的单位法向（按顶点平均值判断朝外）。示例：底边 -> 向下。
fn normals(pts: &[Point]) -> Vec<(f64, f64)> {
    let n = pts.len();
    let (mx, my) = pts.iter().fold((0.0, 0.0), |(x, y), p| {
        (x + p.x / n as f64, y + p.y / n as f64)
    });
    (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let len = dx.hypot(dy).max(1e-12);
            let (mut nx, mut ny) = (dy / len, -dx / len);
            let (ex, ey) = ((a.x + b.x) / 2.0 - mx, (a.y + b.y) / 2.0 - my);
            if nx * ex + ny * ey < 0.0 {
                (nx, ny) = (-nx, -ny);
            }
            (nx, ny)
        })
        .collect()
}

/// 圆角轮廓：凸包与半径 `r` 的圆的 Minkowski 和（边外移 `r`，拐角是以顶点为圆心的圆弧）。
/// 一个点是圆，两个点是胶囊（G6 `genSinglePointHullPath` / `genTwoPointsHullPath`）。
///
/// 示例：两点 `(0,0)`、`(10,0)`、`r 5` -> 上下两条长 10 的直边加两个半圆。
fn rounded(pts: &[Point], r: f64) -> Vec<Point> {
    let mut out = Vec::new();
    match pts {
        [] => {}
        [c] => {
            arc(&mut out, *c, r, 0.0, std::f64::consts::PI);
            out.pop();
            arc(&mut out, *c, r, std::f64::consts::PI, std::f64::consts::TAU);
            out.pop();
        }
        [a, b] => {
            let t = (b.y - a.y).atan2(b.x - a.x);
            let half = std::f64::consts::FRAC_PI_2;
            arc(&mut out, *b, r, t - half, t);
            arc(&mut out, *b, r, t, t + half);
            arc(&mut out, *a, r, t + half, t + std::f64::consts::PI);
            arc(&mut out, *a, r, t + std::f64::consts::PI, t + 3.0 * half);
        }
        _ => {
            let n = pts.len();
            let ns = normals(pts);
            for i in 0..n {
                let (p0, p1) = (ns[(i + n - 1) % n], ns[i]);
                arc(&mut out, pts[i], r, p0.1.atan2(p0.0), p1.1.atan2(p1.0));
            }
        }
    }
    out
}

/// 尖角轮廓：凸包的边外移 `r`、相邻两边延长相交（斜接长度最多 4r）。一个点是正方形，两个点是沿连线
/// 两头各伸出 `r` 的矩形（G6 `sharp`）。
///
/// 示例：一个点 `(0,0)`、`r 5` -> `(-5,-5) (5,-5) (5,5) (-5,5)`。
fn sharp(pts: &[Point], r: f64) -> Vec<Point> {
    match pts {
        [] => Vec::new(),
        [c] => vec![
            Point::new(c.x - r, c.y - r),
            Point::new(c.x + r, c.y - r),
            Point::new(c.x + r, c.y + r),
            Point::new(c.x - r, c.y + r),
        ],
        [a, b] => {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let len = dx.hypot(dy).max(1e-12);
            let (ux, uy) = (dx / len * r, dy / len * r);
            let (nx, ny) = (-uy, ux);
            vec![
                Point::new(a.x - ux + nx, a.y - uy + ny),
                Point::new(b.x + ux + nx, b.y + uy + ny),
                Point::new(b.x + ux - nx, b.y + uy - ny),
                Point::new(a.x - ux - nx, a.y - uy - ny),
            ]
        }
        _ => {
            let n = pts.len();
            let ns = normals(pts);
            (0..n)
                .map(|i| {
                    let (p0, p1) = (ns[(i + n - 1) % n], ns[i]);
                    // 斜接：沿两法向的角平分线走 r / cos(半角)；很尖的角限在 4r。
                    let (bx, by) = (p0.0 + p1.0, p0.1 + p1.1);
                    let k = (1.0 + p0.0 * p1.0 + p0.1 * p1.1).max(0.125);
                    Point::new(pts[i].x + bx * r / k, pts[i].y + by * r / k)
                })
                .collect()
        }
    }
}

/// 标题与图例（摆在内容外接框 `content` 的四周，输出单位）。
///
/// 示例：标题 + 底部图例两项 -> 内容上方一行粗体字；下方一行"标记 名字  标记 名字"。
pub(super) fn frame_prims(
    plugins: &NetPlugins,
    content: Rect,
    metrics: &dyn Metrics,
    u: Units,
) -> Vec<Prim> {
    let mut out = Vec::new();
    // 内容上方已经占用的高度（标题、上方的图例依次往上叠）。
    let mut top = content.y;
    let gap = if u.cells { 1.0 } else { 8.0 };
    let legend = plugins
        .legend
        .as_ref()
        .map(|l| legend_block(l, content, metrics, u));
    if let Some((side, (w, h), prims)) = legend {
        let (dx, dy) = match side {
            LegendSide::Bottom => (content.x + (content.w - w) / 2.0, content.bottom() + gap),
            LegendSide::Top => {
                top -= h + gap;
                (content.x + (content.w - w) / 2.0, top)
            }
            LegendSide::Left => (content.x - w - gap * 2.0, content.y + (content.h - h) / 2.0),
            LegendSide::Right => (
                content.right() + gap * 2.0,
                content.y + (content.h - h) / 2.0,
            ),
        };
        let (dx, dy) = if u.cells {
            (dx.round(), dy.round())
        } else {
            (dx, dy)
        };
        out.extend(prims.into_iter().map(|mut p| {
            shift(&mut p, dx, dy);
            p
        }));
    }
    if let Some(t) = &plugins.title {
        let lines: Vec<(Measured, bool)> = std::iter::once((&t.title, true))
            .chain(t.subtitle.iter().map(|s| (s, false)))
            .filter_map(|(l, bold)| Some((measure(l, metrics, u)?, bold)))
            .collect();
        let spacing = if u.cells {
            0.0
        } else {
            t.spacing.clamp(0.0, 200.0)
        };
        let h: f64 = lines.iter().map(|(m, _)| m.size.1).sum::<f64>()
            + spacing * lines.len().saturating_sub(1) as f64;
        let title_gap = if u.cells {
            1.0
        } else {
            t.gap.clamp(0.0, 200.0)
        };
        let mut y = top - title_gap - h;
        for (m, bold) in lines {
            let (w, lh) = m.size;
            let x = match t.align {
                HAlign::Left => content.x,
                HAlign::Center => content.x + (content.w - w) / 2.0,
                HAlign::Right => content.right() - w,
            };
            let color = if bold {
                t.title.color
            } else {
                t.subtitle.as_ref().and_then(|s| s.color)
            };
            let mut font = m.font;
            font.bold = bold;
            out.push(Prim::Text {
                rect: u.snap(Rect::new(x, y, w, lh)),
                label: m.label,
                align: Align::Left,
                font,
                color,
                background: false,
                angle: 0.0,
                role: Role::Title,
            });
            y += lh + spacing;
        }
    }
    out
}

/// 图例块：(位置, 尺寸, 以块左上角为原点的图元)。上下方的图例横排、按内容宽度（至少 240px / 30 列）折行；
/// 左右的竖排。有 `title` 时第一行是粗体标题。
///
/// 示例：两项、底部、宽度够 -> 一行：`●` `A` 间隔 `●` `B`。
fn legend_block(
    legend: &super::NetLegend,
    content: Rect,
    metrics: &dyn Metrics,
    u: Units,
) -> (LegendSide, (f64, f64), Vec<Prim>) {
    let mut prims = Vec::new();
    let horizontal = matches!(legend.side, LegendSide::Top | LegendSide::Bottom);
    let (marker, inner, spacing) = if u.cells {
        (1.0, 1.0, 3.0)
    } else {
        (
            legend.marker_size.clamp(4.0, 64.0),
            4.0,
            legend.spacing.clamp(0.0, 100.0),
        )
    };
    let max_w = if horizontal {
        content.w.max(if u.cells { 30.0 } else { 240.0 })
    } else {
        f64::INFINITY
    };
    let (mut x, mut y, mut row_h, mut w) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    if let Some(title) = &legend.title
        && let Some(m) = measure(title, metrics, u)
    {
        let (tw, th) = m.size;
        let mut font = m.font;
        font.bold = true;
        prims.push(Prim::Text {
            rect: u.snap(Rect::new(0.0, 0.0, tw, th)),
            label: m.label,
            align: Align::Left,
            font,
            color: Some(legend.text),
            background: false,
            angle: 0.0,
            role: Role::Decoration,
        });
        w = tw;
        y = th + if u.cells { 0.0 } else { spacing / 2.0 };
    }
    for (k, item) in legend.items.iter().enumerate() {
        // 每一项的标记与文字带 `Role::Legend(k)`：交互式宿主按它命中、改外观。
        let role = Role::Legend(k);
        let l = NetLabel {
            text: item.label.clone(),
            placement: Placement::Right,
            offset: (0.0, 0.0),
            font_size: legend.font_size,
            bold: false,
            color: Some(legend.text),
            background: false,
            wrap: None,
            turn: super::LabelTurn::None,
        };
        let Some(m) = measure(&l, metrics, u) else {
            continue;
        };
        let (lw, lh) = m.size;
        let iw = marker + inner + lw;
        let ih = lh.max(if u.cells { 1.0 } else { marker });
        if horizontal && x > 0.0 && x + iw > max_w {
            x = 0.0;
            y += row_h + if u.cells { 0.0 } else { spacing };
            row_h = 0.0;
        }
        let cy = y + ih / 2.0;
        if u.cells {
            let glyph = match item.marker {
                LegendMarker::Line => "─",
                LegendMarker::Shape(Symbol::Rect | Symbol::Round) => "■",
                LegendMarker::Shape(
                    Symbol::Triangle
                    | Symbol::FlippedTriangle
                    | Symbol::TriangleLeft
                    | Symbol::TriangleRight,
                ) => "▲",
                LegendMarker::Shape(Symbol::Diamond) => "◆",
                LegendMarker::Shape(Symbol::Star) => "★",
                LegendMarker::Shape(_) => "●",
            };
            prims.push(Prim::Text {
                rect: Rect::new(x, y, 1.0, 1.0),
                label: vizshape::text::Label::plain(glyph),
                align: Align::Left,
                font: m.font,
                color: Some(item.color),
                background: false,
                angle: 0.0,
                role,
            });
        } else {
            match item.marker {
                LegendMarker::Line => prims.push(Prim::Path {
                    points: vec![Point::new(x, cy), Point::new(x + marker, cy)],
                    stroke: Stroke {
                        kind: LineKind::Solid,
                        color: Some(item.color),
                        width: Some(2.0),
                    },
                    start: Marker::None,
                    end: Marker::None,
                    role,
                }),
                LegendMarker::Shape(symbol) => {
                    let s = marker * 0.75;
                    prims.push(Prim::Shape {
                        rect: Rect::new(x + (marker - s) / 2.0, cy - s / 2.0, s, s),
                        kind: ShapeKind::Node(symbol),
                        paint: Paint {
                            fill: Some(item.color),
                            stroke: Some(item.color),
                            stroke_width: Some(1.0),
                            ..Paint::default()
                        },
                        role,
                    });
                }
            }
        }
        prims.push(Prim::Text {
            rect: u.snap(Rect::new(x + marker + inner, cy - lh / 2.0, lw, lh)),
            label: m.label,
            align: Align::Left,
            font: m.font,
            color: Some(legend.text),
            background: false,
            angle: 0.0,
            role,
        });
        row_h = row_h.max(ih);
        if horizontal {
            x += iw + spacing;
            w = w.max(x - spacing);
        } else {
            w = w.max(iw);
            y += ih + if u.cells { 0.0 } else { spacing / 2.0 };
        }
    }
    let h = if horizontal {
        y + row_h
    } else {
        y - if u.cells { 0.0 } else { spacing / 2.0 }
    };
    (legend.side, (w, h.max(0.0)), prims)
}

/// 平移一个图元。示例：文字框 `(0,0)` 平移 `(3,4)` -> `(3,4)`。
fn shift(p: &mut Prim, dx: f64, dy: f64) {
    match p {
        Prim::Shape { rect, .. } | Prim::Text { rect, .. } => {
            rect.x += dx;
            rect.y += dy;
        }
        Prim::Path { points, .. } | Prim::Polygon { points, .. } => {
            for q in points {
                q.x += dx;
                q.y += dy;
            }
        }
    }
}
