//! 坐标轴（G2 `component/axis.ts` + @antv/component Axis 的默认外观）：刻度、标签、网格、轴线、标题。
//! 直角坐标的横竖轴、平行坐标轴、极坐标的圆弧轴（axisArc）与径向轴（axisLinear）、雷达轴。

use crate::canvas::{Cap, LineStyle};
use crate::plan::{Comp, CompKind, Side, Tick};
use crate::scene::Sink;
use crate::text::Measure;
use crate::theme::{num, style_color};
use egui::{Pos2, Rect, Vec2, pos2, vec2};
use std::f32::consts::{FRAC_PI_2, PI};
use termchart::color::Rgb;
use termchart::coord::{CoordKind, Coordinate};
use termchart::model::ViewPrep;
use termchart::opts::Opt;
use termchart::scale::Scale;

const BLACK: Rgb = Rgb(0x1D, 0x21, 0x29);

fn p(x: (f64, f64)) -> Pos2 {
    pos2(x.0 as f32, x.1 as f32)
}

fn tick_len(c: &Comp) -> f32 {
    if c.style.get("tick").is_false() {
        0.0
    } else {
        num(&c.style, "tickLength", 4.0) as f32
    }
}

/// `tickLength` 是回调（表达式或 Rust 闭包，G2 `(datum, index, data)`）时每个刻度的长度；
/// 常量或没写时返回 `None`（都用 [`tick_len`]）。回调里 `d.value` / `d.label` 是刻度的值与文字，
/// `i` 是刻度序号（全部刻度一张表，行号就是序号）。
/// 例：`tickLength: "i % 2 === 0 ? 15 : 5"`、三个刻度 → `Some([15, 5, 15])`。
pub(crate) fn tick_lengths(
    c: &Comp,
    labels: &[(termchart::Value, f64, String)],
) -> Option<Vec<f32>> {
    let o = c.style.get("tickLength");
    if c.style.get("tick").is_false() || matches!(o, Opt::Null | Opt::Num(_)) {
        return None;
    }
    let table = termchart::Table::from_rows(labels.iter().map(|(v, _, l)| {
        vec![
            ("value", v.clone()),
            ("label", termchart::Value::from(l.as_str())),
        ]
    }));
    let expr = o
        .expr_src()
        .and_then(|s| termchart::expr::Expr::parse(s).ok());
    let lengths = (0..labels.len())
        .map(|i| {
            let row = termchart::data::Row {
                table: &table,
                index: i,
            };
            let v = match (o, &expr) {
                (Opt::Func(f), _) => f(row, None),
                (_, Some(e)) => e.eval(&termchart::expr::RowScope { row, value: None }),
                _ => termchart::Value::Null,
            };
            v.as_f64().map_or(4.0, |x| x as f32)
        })
        .collect();
    Some(lengths)
}

fn label_size(c: &Comp) -> f32 {
    num(&c.style, "labelFontSize", 12.0) as f32
}

/// 刻度的像素位置：x 通道映射 (t, 0)，y 通道映射 (0, t)。
fn tick_point(s: &Scale, coord: &Coordinate, t: f64) -> Pos2 {
    if s.name.starts_with('x') {
        p(coord.map((t, 0.0)))
    } else {
        p(coord.map((0.0, t)))
    }
}

/// 直角坐标轴（以及平行坐标的竖轴）。
pub fn finish_linear(
    c: &mut Comp,
    scales: &[Scale],
    coord: &Coordinate,
    kind: CoordKind,
    plot: Rect,
    m: &Measure<'_>,
) {
    let Some(&si) = c.scales.first() else { return };
    let s = &scales[si];
    let fs = label_size(c);
    let b = c.bbox;
    let (line_a, line_b, normal) = match c.side {
        Side::Bottom => (
            pos2(b.min.x, b.min.y),
            pos2(b.max.x, b.min.y),
            vec2(0.0, 1.0),
        ),
        Side::Top => (
            pos2(b.min.x, b.max.y),
            pos2(b.max.x, b.max.y),
            vec2(0.0, -1.0),
        ),
        Side::Left => (
            pos2(b.max.x, b.max.y),
            pos2(b.max.x, b.min.y),
            vec2(-1.0, 0.0),
        ),
        Side::Right => (
            pos2(b.min.x, b.max.y),
            pos2(b.min.x, b.min.y),
            vec2(1.0, 0.0),
        ),
        _ => (
            pos2(plot.min.x, plot.max.y),
            pos2(plot.min.x, plot.min.y),
            vec2(-1.0, 0.0),
        ),
    };
    let horizontal = matches!(c.side, Side::Bottom | Side::Top);
    c.line = vec![line_a, line_b];
    // 网格：连续比例尺默认画（G2 inferGrid：有 getTicks 的比例尺），离散不画。
    let grid_default = !s.is_discrete() && !kind.parallel;
    c.grid = c.style.get("grid").bool().unwrap_or(grid_default);
    let labels = crate::layout_ticks(s, &c.style);
    let tl = tick_len(c);
    let spacing = num(&c.style, "labelSpacing", 4.0) as f32;
    let points: Vec<Pos2> = labels
        .iter()
        .map(|(_, t, _)| tick_point(s, coord, *t))
        .collect();
    let stride = tick_stride(&points);
    // `tickLength` 回调：每个刻度自己的长度，标签跟着刻度线末端走（G2 的 J 标签更靠下）。
    let lengths = tick_lengths(c, &labels);
    c.tick_lengths.clear();
    let mut ticks = Vec::with_capacity(labels.len() / stride + 1);
    for (i, ((value, _, label), q)) in labels.into_iter().zip(points).enumerate().step_by(stride) {
        let tl = lengths.as_ref().map_or(tl, |l| l[i]);
        if lengths.is_some() {
            c.tick_lengths.push(tl);
        }
        let anchor = if horizontal {
            pos2(q.x, line_a.y)
        } else {
            pos2(line_a.x, q.y)
        };
        let grid = if horizontal {
            vec![pos2(q.x, plot.max.y), pos2(q.x, plot.min.y)]
        } else {
            vec![pos2(plot.min.x, q.y), pos2(plot.max.x, q.y)]
        };
        let (w, h) = m.size(&label, fs, false);
        let at = anchor + normal * (tl + spacing);
        let bbox = label_box(at, vec2(w, h), normal, c.label_rotate);
        ticks.push(Tick {
            value,
            anchor,
            normal,
            label,
            bbox,
            rotate: c.label_rotate,
            show: true,
            grid,
        });
    }
    if c.style.get("label").is_false() {
        for t in &mut ticks {
            t.show = false;
        }
    }
    // 标签避让：G2 自动留白时默认 hide（等步长隐藏，直到相邻不重叠）；ellipsis 截断。
    if let Some(max) = c.style.get("labelAutoEllipsis").num().or_else(|| {
        (c.style.get("labelAutoEllipsis").bool() == Some(true))
            .then_some(f64::from(b.height().max(b.width())))
    }) {
        let _ = max;
    }
    if c.style.get("labelAutoHide").bool() != Some(false) {
        hide_overlap(&mut ticks, horizontal);
    }
    c.ticks = ticks;
    // 标题（G2 axisBottom：titleSpacing 12，基线在区域底；左轴竖排 rotate(-90)）。
    if let Some(title) = &c.title {
        let tfs = num(&c.style, "titleFontSize", 12.0) as f32;
        let th = m.height(tfs);
        let mid_x = (line_a.x + line_b.x) / 2.0;
        let mid_y = (line_a.y + line_b.y) / 2.0;
        c.title_at = Some(match c.side {
            Side::Bottom => (pos2(mid_x, b.max.y - th + 8.0), 0.0),
            Side::Top => (pos2(mid_x, b.min.y + th / 2.0), 0.0),
            Side::Left => (pos2(b.min.x + th / 2.0 - 7.0, mid_y), -FRAC_PI_2),
            Side::Right => (pos2(b.max.x - th / 2.0, mid_y), -FRAC_PI_2),
            _ => (pos2(line_b.x, line_b.y - th), 0.0),
        });
        let _ = title;
    }
}

/// 相邻刻度至少相隔的像素（测试用；算法在 [`vizcomp::axis::thin_stride`]）。
#[cfg(test)]
const THIN_TICK_PITCH: f32 = vizcomp::axis::THIN_TICK_PITCH;

/// 刻度抽稀步长（[`vizcomp::axis::thin_stride`]）：间距按首末刻度的距离算（平行坐标的轴可横可竖，
/// 不看 `Side`）。少于 3 个刻度不抽稀。
///
/// 示例：900px 上 30 万个刻度 -> 2000；600px 上 50 个 -> 1。
fn tick_stride(points: &[Pos2]) -> usize {
    let n = points.len();
    // 少于 3 个时 vizcomp 不看距离（也避免空切片取下标）。
    let span = if n < 3 {
        0.0
    } else {
        points[n - 1].distance(points[0])
    };
    vizcomp::axis::thin_stride(span, n)
}

/// 标签框（[`vizcomp::axis::label_box`]）：`at` 是刻度外侧的起点，`normal` 指向外侧。
///
/// 示例：`label_box((50, 100), 20×10, 向下, 0)` -> 左上 (40, 100)、20×10。
fn label_box(at: Pos2, size: Vec2, normal: Vec2, rotate: f32) -> Rect {
    let (x, y, w, h) =
        vizcomp::axis::label_box((at.x, at.y), (size.x, size.y), (normal.x, normal.y), rotate);
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

/// 斜放的线性轴（极坐标 / 雷达的径向轴）的标签框：@antv/component `getLabelStyle` 只在标签方向
/// 取整后正好是 0° / 90° / 180° / 270° 时按方向对齐（start / end / top / bottom），其余角度
/// 文字居中在 `at` 上（textAlign center、baseline middle）。斜轴若照横竖轴的规则贴边对齐，
/// 标签整体偏到轴的一侧，离刻度远、跟 G2 错开半个字。
///
/// 例：`radial_label_box((50, 50), (20, 10), (−1, 1e-17))` -> 右端贴 (50, 50)、竖直居中；
/// `radial_label_box((50, 50), (20, 10), (−0.31, −0.95))` -> 中心在 (50, 50)。
fn radial_label_box(at: Pos2, size: Vec2, normal: Vec2) -> Rect {
    let deg = (normal
        .y
        .atan2(normal.x)
        .to_degrees()
        .rem_euclid(360.0)
        .round() as i32)
        % 360;
    match deg {
        // 取整后正好横竖：用整的方向，免得 1e-17 的 y 分量把右对齐判成顶对齐。
        0 | 90 | 180 | 270 => {
            let r = (deg as f32).to_radians();
            label_box(at, size, vec2(r.cos().round(), r.sin().round()), 0.0)
        }
        _ => Rect::from_center_size(at, size),
    }
}

/// 等步长隐藏重叠标签（@antv/component overlap `hide`；步长由 [`vizcomp::axis::hide_stride`] 算）。
///
/// 示例：三个相邻相撞的横轴标签 -> 留第 1、3 个。
fn hide_overlap(ticks: &mut [Tick], horizontal: bool) {
    let visible: Vec<usize> = (0..ticks.len()).filter(|&i| ticks[i].show).collect();
    if visible.len() < 2 {
        return;
    }
    let spans: Vec<(f32, f32)> = visible
        .iter()
        .map(|&i| {
            let b = ticks[i].bbox;
            if horizontal {
                (b.min.x, b.max.x)
            } else {
                (b.min.y, b.max.y)
            }
        })
        .collect();
    let stride = vizcomp::axis::hide_stride(&spans, horizontal);
    for (k, &i) in visible.iter().enumerate() {
        ticks[i].show = vizcomp::axis::show(k, stride);
    }
}

/// 极坐标的圆弧轴（角度）：标签沿外圈、平行于切线（G2 arc outer `labelAlign: parallel`）。
pub fn finish_arc(
    c: &mut Comp,
    scales: &[Scale],
    coord: &Coordinate,
    kind: CoordKind,
    m: &Measure<'_>,
) {
    let Some(&si) = c.scales.first() else { return };
    let s = &scales[si];
    let fs = label_size(c);
    let ((cx, cy), r) = coord.center();
    let center = pos2(cx as f32, cy as f32);
    let r = r as f32;
    c.grid = c.style.get("grid").bool().unwrap_or(false);
    let tl = tick_len(c);
    let spacing = num(&c.style, "labelSpacing", 4.0) as f32;
    let labels = crate::layout_ticks(s, &c.style);
    // 轴线：外圈圆弧。
    // 外圈：另一维取 0 或 1 中离圆心更远的那端（极坐标先做了 y 翻转，radial 还有转置）。
    let outer_v = {
        let d = |v: f64| {
            let q = if s.name.starts_with('x') {
                coord.map((0.5, v))
            } else {
                coord.map((v, 0.5))
            };
            (q.0 - cx).hypot(q.1 - cy)
        };
        if d(0.0) >= d(1.0) { 0.0 } else { 1.0 }
    };
    let along = |t: f64| -> Pos2 {
        if s.name.starts_with('x') {
            p(coord.map((t, outer_v)))
        } else {
            p(coord.map((outer_v, t)))
        }
    };
    c.line = (0..=128).map(|i| along(i as f64 / 128.0)).collect();
    let inner = coord_inner(coord);
    let mut ticks = Vec::new();
    let n = labels.len();
    for (i, (value, t, label)) in labels.into_iter().enumerate() {
        // 整圈时最后一个刻度与第一个重合（连续比例尺），跳过。
        if !s.is_discrete() && coord.full_turn() && i + 1 == n && n > 1 && (t - 1.0).abs() < 1e-9 {
            continue;
        }
        let q = along(t);
        let dir = (q - center).normalized();
        let normal = if dir.length() > 0.0 {
            dir
        } else {
            vec2(0.0, -1.0)
        };
        let (w, h) = m.size(&label, fs, false);
        let at = q + normal * (tl + spacing + h / 2.0);
        // 平行于切线：角度 = 法向角 + 90°，保持文字朝上。
        let mut rot = normal.y.atan2(normal.x) + FRAC_PI_2;
        if rot > FRAC_PI_2 {
            rot -= PI;
        }
        if rot < -FRAC_PI_2 {
            rot += PI;
        }
        let align = c.style.get("labelAlign").str().unwrap_or("parallel");
        let rotate = match align {
            "horizontal" => 0.0,
            "perpendicular" => {
                let mut r2 = normal.y.atan2(normal.x);
                if r2 > FRAC_PI_2 {
                    r2 -= PI;
                }
                if r2 < -FRAC_PI_2 {
                    r2 += PI;
                }
                r2
            }
            _ => rot,
        };
        let bbox = Rect::from_center_size(at, vec2(w, h));
        let grid = if inner < 1.0 {
            vec![center + (q - center) * (inner as f32), q]
        } else {
            vec![center, q]
        };
        ticks.push(Tick {
            value,
            anchor: q,
            normal,
            label,
            bbox,
            rotate,
            show: true,
            grid,
        });
    }
    if c.style.get("label").is_false() {
        for t in &mut ticks {
            t.show = false;
        }
    }
    c.ticks = ticks;
    let _ = (kind, r);
}

fn coord_inner(coord: &Coordinate) -> f64 {
    coord
        .ops()
        .iter()
        .find_map(|op| match op {
            termchart::coord::Op::Polar(_, _, r0, r1) => {
                Some(if *r1 > 0.0 { r0 / r1 } else { 0.0 })
            }
            _ => None,
        })
        .unwrap_or(0.0)
}

/// 极坐标的径向轴（半径方向，画在起始角的射线上）：网格是同心圆（或多边形）。
/// `radar` 是雷达坐标系里这条轴的维度（序号 k，维度数 n）：轴画在角度 k / n 的射线上，
/// 网格是经过各维度的 n 边形；没有时按 polar 的 y / radial 的 x 画在起始角上。
/// 例：`radar = Some((1, 5))` → 第二条轴在 1/5 圈处。
pub fn finish_radius(
    c: &mut Comp,
    scales: &[Scale],
    coord: &Coordinate,
    kind: CoordKind,
    m: &Measure<'_>,
    radar: Option<(usize, usize)>,
) {
    let Some(&si) = c.scales.first() else { return };
    let s = &scales[si];
    let fs = label_size(c);
    c.grid = c.style.get("grid").bool().unwrap_or(!s.is_discrete());
    let labels = crate::layout_ticks(s, &c.style);
    // 半径方向的映射：polar 的 y、radial 的 x。
    let ((cx, cy), _) = coord.center();
    let _center = pos2(cx as f32, cy as f32);
    // 雷达的维度轴：角度是维度位置 k / n（与 termchart `parallel_geometry` 相同），半径是刻度值。
    // 不能走 polar 的分支：position 比例尺的名字不是 y，会把刻度值当成角度，所有轴挤在一起。
    let angle0 = radar.map_or(0.0, |(k, n)| k as f64 / n.max(1) as f64);
    let at = |t: f64, a: f64| -> Pos2 {
        if radar.is_some() || s.name.starts_with('y') {
            p(coord.map((a + angle0, t)))
        } else {
            p(coord.map((t, a)))
        }
    };
    let ((cx, cy), _) = coord.center();
    let center = pos2(cx as f32, cy as f32);
    // 轴线从圆心（或内半径）指向外圈。
    let (mut start, mut end) = (at(0.0, 0.0), at(1.0, 0.0));
    if (start - center).length() > (end - center).length() {
        std::mem::swap(&mut start, &mut end);
    }
    c.line = vec![start, end];
    let dir = (end - start).normalized();
    // 雷达轴（G2 axisRadar）从外圈指向圆心（`startPos` 是外端），标签在 `labelDirection:
    // positive` 一侧：切向 (−dir) 逆时针转 90° = (dir.y, −dir.x)。竖直向上的轴文字在左边，
    // 向右偏上的轴（第二维）文字在轴线上方——按 dir.y 翻成固定一侧会让一半维度的标签落到
    // 轴的另一边。polar / radial 的径向轴（axisY、axisLinear）G2 的文字在轴线右 / 上侧，保持原样。
    let normal = if radar.is_some() {
        vec2(dir.y, -dir.x)
    } else {
        vec2(-dir.y, dir.x) * if dir.y < 0.0 { 1.0 } else { -1.0 }
    };
    let tl = tick_len(c);
    let spacing = num(&c.style, "labelSpacing", 4.0) as f32;
    let gridpoly = c.style.get("gridConnect").str() == Some("line");
    let mut ticks = Vec::new();
    for (value, t, label) in labels {
        let q = at(t, 0.0);
        let (w, h) = m.size(&label, fs, false);
        let lp = q + normal * (tl + spacing);
        let bbox = if radar.is_some() {
            radial_label_box(lp, vec2(w, h), normal)
        } else {
            label_box(lp, vec2(w, h), normal, 0.0)
        };
        // 同心网格：沿角度一圈。
        let grid: Vec<Pos2> = if let Some((_, n)) = radar.filter(|_| gridpoly) {
            // 雷达：网格多边形经过每个维度（从本轴的角度起绕一圈）。
            (0..=n).map(|i| at(t, i as f64 / n as f64)).collect()
        } else if gridpoly {
            let n = scales
                .iter()
                .find(|x| {
                    x.name
                        .starts_with(if s.name.starts_with('y') { 'x' } else { 'y' })
                        && x.is_discrete()
                })
                .map_or(8, |x| x.cats.len().max(3));
            (0..=n).map(|i| at(t, i as f64 / n as f64)).collect()
        } else {
            (0..=96).map(|i| at(t, i as f64 / 96.0)).collect()
        };
        ticks.push(Tick {
            value,
            anchor: q,
            normal,
            label,
            bbox,
            rotate: 0.0,
            show: true,
            grid,
        });
    }
    if c.style.get("label").is_false() {
        for t in &mut ticks {
            t.show = false;
        }
    }
    hide_overlap(&mut ticks, dir.x.abs() > dir.y.abs());
    c.ticks = ticks;
    // 标题在轴线末端外侧（G2 axisLinear `titlePosition: top`）。
    if c.title.is_some() {
        let th = m.height(num(&c.style, "titleFontSize", 12.0) as f32);
        c.title_at = Some((end + dir * (th / 2.0 + 4.0), 0.0));
    }
    let _ = (kind, center);
}

/// 雷达轴：每个维度一条径向轴。
pub fn finish_radar(
    c: &mut Comp,
    view: &ViewPrep,
    scales: &[Scale],
    coord: &Coordinate,
    kind: CoordKind,
    m: &Measure<'_>,
) {
    // 维度序号：`position` → 0，`positionK` → K；维度数 = 视图里 position* 比例尺的个数。
    let dim = |name: &str| -> Option<usize> {
        let rest = name.strip_prefix("position")?;
        if rest.is_empty() {
            Some(0)
        } else {
            rest.parse().ok()
        }
    };
    let n = view
        .scales
        .iter()
        .filter(|d| dim(&d.name).is_some())
        .count();
    let k = c
        .scales
        .first()
        .and_then(|&si| dim(&scales[si].name))
        .unwrap_or(0);
    // G2 axisRadar 的 important 样式：多边形网格（gridConnect line），只有第一维 `position` 画网格。
    c.style.obj_mut().set("gridConnect", Opt::from("line"));
    finish_radius(c, scales, coord, kind, m, (n > 0).then_some((k, n)));
    c.grid = k == 0 && c.style.get("grid").bool() != Some(false);
    // 标题在轴末端外侧，按朝向往外让半个标题宽（G2 `inferTitleTransform`：右半边 translate(50%, 0)，
    // 左半边 translate(-50%, 0)），否则左右两侧的标题压在轴线末端上。
    if let (Some(title), Some((at, rot)), [a, b]) = (&c.title, c.title_at, c.line.as_slice()) {
        let dir = (*b - *a).normalized();
        let (w, _) = m.size(title, num(&c.style, "titleFontSize", 12.0) as f32, false);
        let shift = if dir.x > 1e-3 {
            w / 2.0
        } else if dir.x < -1e-3 {
            -w / 2.0
        } else {
            0.0
        };
        c.title_at = Some((at + vec2(shift, 0.0), rot));
    }
}

fn label_color(c: &Comp) -> egui::Color32 {
    style_color(
        &c.style,
        "labelFill",
        &["labelOpacity", "labelFillOpacity"],
        BLACK,
    )
    .unwrap_or(egui::Color32::TRANSPARENT)
}

/// 画网格（在图元之下）。
pub fn paint_grid(c: &Comp, canvas: &mut dyn Sink<'_>) {
    if !c.grid || !c.kind.is_axis() {
        return;
    }
    let color = style_color(&c.style, "gridStroke", &["gridStrokeOpacity"], BLACK)
        .unwrap_or(egui::Color32::TRANSPARENT);
    let width = num(&c.style, "gridLineWidth", 0.5) as f32;
    let dash: Vec<f32> = match c.style.get("gridLineDash") {
        Opt::Arr(a) => a.iter().filter_map(|v| v.num().map(|x| x as f32)).collect(),
        _ => Vec::new(),
    };
    let style = LineStyle {
        width,
        color,
        dash,
        cap: Cap::Butt,
    };
    // 网格带（gridAreaFill）：相邻两条网格线之间隔一个填一个。
    let area = match c.style.get("gridAreaFill") {
        Opt::Str(s) => vec![s.to_string()],
        Opt::Arr(a) => a
            .iter()
            .filter_map(|v| v.str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    };
    if !area.is_empty() {
        let grids: Vec<&Vec<egui::Pos2>> = c
            .ticks
            .iter()
            .map(|t| &t.grid)
            .filter(|g| g.len() >= 2)
            .collect();
        for (i, w) in grids.windows(2).enumerate() {
            let fill = if area.len() > 1 {
                Some(&area[i % area.len()])
            } else if i % 2 == 0 {
                Some(&area[0])
            } else {
                None
            };
            let Some(f) = fill.and_then(|s| crate::style::parse_paint(s, 1.0)) else {
                continue;
            };
            let mut poly: Vec<egui::Pos2> = w[0].clone();
            poly.extend(w[1].iter().rev());
            crate::shape::fill_paint(canvas, &poly, &f);
        }
    }
    for t in &c.ticks {
        if t.grid.len() >= 2 {
            canvas.stroke(&t.grid, false, &style);
        }
    }
}

/// 画坐标轴（轴线、刻度、标签、标题）。
pub fn paint(c: &Comp, canvas: &mut dyn Sink<'_>) {
    let st = &c.style;
    // 轴线：主题 `line: false` 时不画（G2 画成透明）。
    if st.get("line").bool() == Some(true) && c.line.len() >= 2 {
        let color = style_color(
            st,
            "lineStroke",
            &["lineStrokeOpacity", "lineOpacity"],
            BLACK,
        )
        .unwrap_or(egui::Color32::TRANSPARENT);
        let width = num(st, "lineLineWidth", 0.5) as f32;
        canvas.stroke(&c.line, false, &LineStyle::solid(width, color));
        if st.get("arrow").bool() == Some(true) {
            let n = c.line.len();
            let (a, b) = (c.line[n - 2], c.line[n - 1]);
            let d = (b - a).normalized();
            let size = num(st, "lineArrowSize", 6.0) as f32;
            let nrm = vec2(-d.y, d.x);
            canvas.fill(
                &[
                    b + d * size * 0.5,
                    b - d * size * 0.5 + nrm * size * 0.5,
                    b - d * size * 0.5 - nrm * size * 0.5,
                ],
                color,
            );
        }
    }
    // 刻度线。
    let tl = tick_len(c);
    if tl > 0.0 && st.get("tick").bool() != Some(false) && c.kind != CompKind::AxisRadar {
        let color = style_color(
            st,
            "tickStroke",
            &["tickOpacity", "tickStrokeOpacity"],
            BLACK,
        )
        .unwrap_or(egui::Color32::TRANSPARENT);
        let width = num(st, "tickLineWidth", 1.0) as f32;
        let style = LineStyle::solid(width, color);
        for (i, t) in c.ticks.iter().enumerate() {
            let tl = c.tick_lengths.get(i).copied().unwrap_or(tl);
            canvas.line(t.anchor, t.anchor + t.normal * tl, &style);
        }
    }
    // 标签。
    let color = label_color(c);
    let fs = label_size(c);
    for t in c.ticks.iter().filter(|t| t.show) {
        let center = t.bbox.center();
        if t.rotate.abs() > 1e-3 && c.kind == CompKind::Axis {
            // 横轴旋转 90°：文字从靠轴一端开始。
            let start = if t.normal.y > 0.0 {
                pos2(center.x, t.bbox.min.y)
            } else {
                pos2(center.x, t.bbox.max.y)
            };
            // 文字沿旋转方向离开轴：下方轴顺时针转（+）从起点往下写；逆时针转（`rotate(-90)`）
            // 要以终点对齐起点，否则文字朝上写进绘图区、压在柱子上。上方轴相反。
            let anchor = if (t.normal.y > 0.0) == (t.rotate > 0.0) {
                vec2(0.0, 0.5)
            } else {
                vec2(1.0, 0.5)
            };
            canvas.text(&t.label, start, fs, color, anchor, t.rotate, false);
        } else {
            canvas.text(&t.label, center, fs, color, vec2(0.5, 0.5), t.rotate, false);
        }
    }
    // 标题。
    if let (Some(title), Some((at, rot))) = (&c.title, c.title_at) {
        let color = style_color(
            st,
            "titleFill",
            &["titleOpacity", "titleFillOpacity"],
            BLACK,
        )
        .unwrap_or(egui::Color32::TRANSPARENT);
        let fs = num(st, "titleFontSize", 12.0) as f32;
        canvas.text(title, at, fs, color, vec2(0.5, 0.5), rot, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(n: usize, len: f32) -> Vec<Pos2> {
        (0..n)
            .map(|i| pos2(len * i as f32 / (n - 1) as f32, 0.0))
            .collect()
    }

    #[test]
    fn band_ticks_denser_than_the_pixel_grid_are_thinned_to_a_nice_stride() {
        // 30 万个分类挤在 900px：抽到相隔 ≥ 4px，步长取整齐的 1/2/5×10ⁿ。
        let k = tick_stride(&row(300_000, 900.0));
        assert_eq!(k, 2000);
        assert!(900.0 / 300_000.0 * k as f32 >= THIN_TICK_PITCH);
        // 竖轴同样（按首末刻度的距离算）。
        let col: Vec<Pos2> = row(1000, 300.0).iter().map(|p| pos2(0.0, p.x)).collect();
        assert_eq!(tick_stride(&col), 20);
    }

    #[test]
    fn readable_ticks_keep_every_category_like_g2() {
        assert_eq!(tick_stride(&row(50, 600.0)), 1);
        // K 线图那样约 2.5px 一根：照画。
        assert_eq!(tick_stride(&row(220, 550.0)), 1);
        assert_eq!(tick_stride(&row(2, 1.0)), 1);
        assert_eq!(tick_stride(&[pos2(5.0, 0.0); 4]), 4);
    }
}
