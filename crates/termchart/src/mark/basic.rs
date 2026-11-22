//! 基础 mark：interval、line、area、point、text、lineX/lineY、rect/range。
//! 几何计算对应 G2 `src/mark/*.ts`，绘制对应 `src/shape/*` 的终端版。

use super::*;
use crate::canvas::Resolution;
use crate::raster::attr;

fn x_center(ctx: &GeomCtx<'_>, x: f64) -> f64 {
    x + ctx.bandwidth("x") / 2.0
}

fn y_center(ctx: &GeomCtx<'_>, y: f64) -> f64 {
    y + ctx.bandwidth("y") / 2.0
}

/// 柱、条、扇形（G2 interval）。
pub struct Interval;

impl Mark for Interval {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").scale(Kind::Band).required(),
                ChannelDesc::new("y").required(),
                ChannelDesc::new("series").scale(Kind::Band),
                ChannelDesc::new("size"),
            ],
            pre: vec!["maybeZeroY1", "maybeZeroX"],
            post: vec![],
            default_shape: "rect",
            tooltip: TooltipMode::OneD,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        let y1s = ctx.v("y1");
        let series = ctx.v("series");
        let group_width = ctx.bandwidth("x");
        let ratio = if series.is_some() {
            ctx.bandwidth("series")
        } else {
            1.0
        };
        let width = group_width * ratio;
        for &i in &ctx.state.index {
            let r = i as usize;
            let x = xs[r];
            let y = if ys[r].is_nan() {
                y1s.map_or(f64::NAN, |v| v[r])
            } else {
                ys[r]
            };
            let y1 = y1s.map_or(1.0, |v| v[r]);
            if x.is_nan() || y.is_nan() || y1.is_nan() {
                continue;
            }
            let offset =
                series.map_or(0.0, |s| if s[r].is_nan() { 0.0 } else { s[r] }) * group_width;
            let x0 = x + offset;
            let (x1, x2) = (x0, x0 + width);
            out.push(Geom {
                index: i,
                points: vec![(x1, y), (x2, y), (x2, y1), (x1, y1)],
                series: Vec::new(),
            });
        }
    }

    fn resolution(&self, kind: CoordKind, _shape: &str) -> Resolution {
        if kind.polar {
            Resolution::Quadrant
        } else if kind.transposed {
            Resolution::EighthsH
        } else {
            Resolution::EighthsV
        }
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        if el.norm.len() < 4 {
            return;
        }
        ctx.paint(el);
        let hollow = &*el.shape == "hollow";
        if ctx.kind.polar {
            let poly = ctx.coord.map_polygon(&el.norm);
            if hollow {
                let mut closed = poly.clone();
                closed.push(poly[0]);
                ctx.canvas.polyline(&closed);
            } else {
                ctx.canvas.fill_polygon(&poly);
                sector_separators(el, ctx);
            }
            return;
        }
        let (a, b) = (ctx.coord.map(el.norm[0]), ctx.coord.map(el.norm[2]));
        let (mut x0, mut x1) = (a.0.min(b.0), a.0.max(b.0));
        let (mut y0, mut y1) = (a.1.min(b.1), a.1.max(b.1));
        // 带方向对齐到整格：与坐标轴标签同一规则（标签在 floor(中心) 那一格），至少占一格，
        // 否则带宽不足一格时柱子和标签会错行、或者被相邻柱子覆盖。
        if ctx.kind.transposed {
            (y0, y1) = snap_band(y0, y1);
        } else {
            (x0, x1) = snap_band(x0, x1);
        }
        if hollow {
            ctx.canvas.polyline(&[
                (x0, y0),
                (x1 - 0.01, y0),
                (x1 - 0.01, y1 - 0.01),
                (x0, y1 - 0.01),
                (x0, y0),
            ]);
        } else {
            ctx.canvas.fill_rect(x0, y0, x1, y1);
        }
    }
}

/// 扇形的 `style.stroke`：只画两条径向边作分隔线（同色扇形——玫瑰图、单色饼——否则连成一片）。
/// 外弧不画：G2 常用与背景同色的白色描边表示"缝"，深色终端上一圈白边反而突兀。
fn sector_separators(el: &Element, ctx: &mut DrawCtx<'_>) {
    let Some(stroke) = ctx.style("stroke").str().and_then(Rgb::parse) else {
        return;
    };
    if stroke == ctx.fill || ctx.style("lineWidth").num() == Some(0.0) {
        return;
    }
    let n = &el.norm;
    // 角度来自 y（theta / radial，转置）时径向边是 y 不变的两条边，否则是 x 不变的两条。
    let edges = if ctx.kind.transposed {
        [(n[0], n[1]), (n[2], n[3])]
    } else {
        [(n[1], n[2]), (n[3], n[0])]
    };
    ctx.canvas
        .set_paint(Paint::opaque(stroke, ctx.priority, el.id).with_opacity(ctx.opacity));
    let full = ctx.coord.full_turn();
    for (a, b) in edges {
        // 不满一圈时（仪表、半圆）起止角上的边不与别的扇形相邻，不画。
        let angle = if ctx.kind.transposed { a.1 } else { a.0 };
        if !full && !(1e-9..=1.0 - 1e-9).contains(&angle) {
            continue;
        }
        let (pa, pb) = (ctx.coord.map(a), ctx.coord.map(b));
        ctx.canvas.line(pa.0, pa.1, pb.0, pb.1);
    }
}

/// 把带区间 `[a, b)`（格）对齐到整格：占 `max(1, round(宽))` 格，以 `floor(中心)` 为中心。
pub fn snap_band(a: f64, b: f64) -> (f64, f64) {
    let (lo, hi) = (a.min(b), a.max(b));
    let cells = (hi - lo).round().max(1.0);
    // 以精确中心为准；一格时等价于 floor(中心)，与坐标轴标签所在行一致。
    let start = ((lo + hi) / 2.0 - cells / 2.0).round();
    (start, start + cells)
}

/// 曲线插值：把一段归一化折线按形状变换（阶梯、平滑）。
fn curve(points: &[(f64, f64)], shape: &str) -> Vec<(f64, f64)> {
    match shape {
        "hv" | "step" => {
            let mut out = Vec::with_capacity(points.len() * 2);
            for w in points.windows(2) {
                out.push(w[0]);
                out.push((w[1].0, w[0].1));
            }
            out.extend(points.last());
            out
        }
        "vh" => {
            let mut out = Vec::with_capacity(points.len() * 2);
            for w in points.windows(2) {
                out.push(w[0]);
                out.push((w[0].0, w[1].1));
            }
            out.extend(points.last());
            out
        }
        "hvh" => {
            let mut out = Vec::with_capacity(points.len() * 3);
            for w in points.windows(2) {
                let mid = (w[0].0 + w[1].0) / 2.0;
                out.push(w[0]);
                out.push((mid, w[0].1));
                out.push((mid, w[1].1));
            }
            out.extend(points.last());
            out
        }
        "smooth" => monotone(points),
        _ => points.to_vec(),
    }
}

/// 单调三次插值（d3 `curveMonotoneX`），按 x 采样。
fn monotone(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let n = points.len();
    if n < 3 || points.windows(2).any(|w| w[1].0 <= w[0].0) {
        return points.to_vec();
    }
    let dx: Vec<f64> = points.windows(2).map(|w| w[1].0 - w[0].0).collect();
    let slope: Vec<f64> = points
        .windows(2)
        .zip(&dx)
        .map(|(w, d)| (w[1].1 - w[0].1) / d)
        .collect();
    let mut t = vec![0.0; n];
    t[0] = slope[0];
    t[n - 1] = slope[n - 2];
    for i in 1..n - 1 {
        t[i] = if slope[i - 1] * slope[i] <= 0.0 {
            0.0
        } else {
            let (a, b) = (dx[i - 1], dx[i]);
            3.0 * (a + b) / ((2.0 * b + a) / slope[i - 1] + (b + 2.0 * a) / slope[i])
        };
    }
    let mut out = Vec::with_capacity(n * 8);
    for i in 0..n - 1 {
        let (p0, p1) = (points[i], points[i + 1]);
        let h = dx[i];
        for s in 0..8 {
            let u = s as f64 / 8.0;
            let (h00, h10, h01, h11) = (
                2.0 * u.powi(3) - 3.0 * u.powi(2) + 1.0,
                u.powi(3) - 2.0 * u.powi(2) + u,
                -2.0 * u.powi(3) + 3.0 * u.powi(2),
                u.powi(3) - u.powi(2),
            );
            out.push((
                p0.0 + u * h,
                h00 * p0.1 + h10 * h * t[i] + h01 * p1.1 + h11 * h * t[i + 1],
            ));
        }
    }
    out.push(points[n - 1]);
    out
}

/// 把归一化折线映射到格坐标。极坐标下与 G2（`lineRadial` / `areaRadial` + `curveLinear`）
/// 一样相邻点之间连直线（弦），不沿圆弧细分：四个等半径的点是正方形而不是圆。
fn map_path(ctx: &DrawCtx<'_>, points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    points.iter().map(|&p| ctx.coord.map(p)).collect()
}

/// 极坐标闭合路径（G2 `curveLinearClosed`）的终点：角度方向整圈时用 `x + 1`
/// （映射到同一点，平滑插值时 x 仍单调递增），否则回到起点。
fn closing_point(ctx: &DrawCtx<'_>, first: (f64, f64)) -> (f64, f64) {
    if !ctx.kind.transposed && ctx.coord.full_turn() {
        (first.0 + 1.0, first.1)
    } else {
        first
    }
}

/// 按 NaN 切成连续段。
fn segments(points: &[(f64, f64)]) -> Vec<Vec<(f64, f64)>> {
    let mut out = Vec::new();
    let mut current = Vec::new();
    for &p in points {
        if p.0.is_nan() || p.1.is_nan() {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
        } else {
            current.push(p);
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// 折线（G2 line）。每个系列一个图元。
pub struct Line;

impl Mark for Line {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").required(),
                ChannelDesc::new("y").required(),
                ChannelDesc::new("position").independent(),
                ChannelDesc::new("series").scale(Kind::Identity),
                ChannelDesc::new("size"),
            ],
            pre: vec!["maybeSeries"],
            post: vec![],
            default_shape: "line",
            tooltip: TooltipMode::OneD,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        if ctx.kind.parallel && ctx.v("position").is_some() {
            component::parallel_geometry(ctx, out);
            return;
        }
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        // 点数远超像素列时自动 M4 降采样（盲文每格 2 列），外观不变、开销与宽度成正比。
        let columns = (ctx.coord.width.max(1.0) * 2.0) as usize;
        for group in ctx.series_groups() {
            let group = if group.len() > columns * 8
                && ctx.state.opts.at("terminal.sample").bool() != Some(false)
            {
                crate::stat::m4(&group, |r| xs[r as usize], |r| ys[r as usize], columns)
            } else {
                group
            };
            let points: Vec<(f64, f64)> = group
                .iter()
                .map(|&r| (x_center(ctx, xs[r as usize]), y_center(ctx, ys[r as usize])))
                .collect();
            out.push(Geom {
                index: group[0],
                points,
                series: group,
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        ctx.paint(el);
        let close =
            ctx.kind.polar && !ctx.kind.helix && ctx.opts.get("closed").bool() != Some(false);
        let width = ctx.style("lineWidth").num().unwrap_or(1.0);
        // 渐变（`style.gradient`）：逐段换颜色；交互状态改了颜色（变暗、高亮）时用统一颜色。
        if el.point_colors.len() == el.norm.len() && ctx.fill == el.color {
            draw_gradient_line(el, ctx, close, width);
            return;
        }
        for mut seg in segments(&el.norm) {
            if close && seg.len() > 2 && seg.len() == el.norm.len() {
                seg.push(closing_point(ctx, seg[0]));
            }
            let path = map_path(ctx, &curve(&seg, &el.shape));
            ctx.canvas.polyline(&path);
            if width >= 2.0 {
                // 加粗：向下偏移一个子像素再画一遍。
                let (_, sy) = ctx.canvas.sub();
                let dy = 1.0 / f64::from(sy);
                let shifted: Vec<(f64, f64)> = path.iter().map(|&(x, y)| (x, y + dy)).collect();
                ctx.canvas.polyline(&shifted);
            }
        }
    }
}

/// 逐段着色的折线（G2 `style.gradient`）。终端里每格只有一个前景色，所以不做连续渐变：
/// 每段按 `gradientColor` 取色——`start` 用段起点色，`end` 用终点色，默认 `between`
/// 在两点中间换色。
fn draw_gradient_line(el: &Element, ctx: &mut DrawCtx<'_>, close: bool, width: f64) {
    let mode = ctx
        .style("gradientColor")
        .str()
        .unwrap_or("between")
        .to_string();
    let mut runs: Vec<Vec<usize>> = Vec::new();
    let mut run: Vec<usize> = Vec::new();
    for (i, p) in el.norm.iter().enumerate() {
        if p.0.is_nan() || p.1.is_nan() {
            if !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
        } else {
            run.push(i);
        }
    }
    if !run.is_empty() {
        runs.push(run);
    }
    let closed = close && runs.len() == 1 && runs[0].len() == el.norm.len() && el.norm.len() > 2;
    let (_, sy) = ctx.canvas.sub();
    let dy = 1.0 / f64::from(sy);
    for run in runs {
        let mut seg: Vec<(f64, f64)> = run.iter().map(|&i| el.norm[i]).collect();
        let mut colors: Vec<Rgb> = run.iter().map(|&i| el.point_colors[i]).collect();
        if closed {
            seg.push(closing_point(ctx, seg[0]));
            colors.push(colors[0]);
        }
        let xs: Vec<f64> = seg.iter().map(|p| p.0).collect();
        let curved = curve(&seg, &el.shape);
        let path = map_path(ctx, &curved);
        for (k, w) in path.windows(2).enumerate() {
            // 曲线点所在的原始区间（按归一化 x）。
            let mid = (curved[k].0 + curved[k + 1].0) / 2.0;
            let i = xs
                .partition_point(|&x| x <= mid)
                .saturating_sub(1)
                .min(colors.len().saturating_sub(2));
            let j = (i + 1).min(colors.len() - 1);
            let color = match mode.as_str() {
                "start" => colors[i],
                "end" => colors[j],
                _ if mid < (xs[i] + xs[j]) / 2.0 => colors[i],
                _ => colors[j],
            };
            ctx.canvas
                .set_paint(Paint::opaque(color, ctx.priority, el.id).with_opacity(ctx.opacity));
            ctx.canvas.line(w[0].0, w[0].1, w[1].0, w[1].1);
            if width >= 2.0 {
                ctx.canvas.line(w[0].0, w[0].1 + dy, w[1].0, w[1].1 + dy);
            }
        }
        if path.len() == 1 {
            ctx.canvas
                .set_paint(Paint::opaque(colors[0], ctx.priority, el.id));
            ctx.canvas.polyline(&path);
        }
    }
}

/// 面积（G2 area）。
pub struct Area;

impl Mark for Area {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").required(),
                ChannelDesc::new("y").required(),
                ChannelDesc::new("series").scale(Kind::Identity),
                ChannelDesc::new("size"),
            ],
            pre: vec!["maybeSeries", "maybeZeroY1"],
            post: vec![],
            default_shape: "area",
            tooltip: TooltipMode::OneD,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        let y1s = ctx.v("y1");
        for group in ctx.series_groups() {
            let mut points: Vec<(f64, f64)> = group
                .iter()
                .map(|&r| (x_center(ctx, xs[r as usize]), ys[r as usize]))
                .collect();
            points.extend(group.iter().map(|&r| {
                (
                    x_center(ctx, xs[r as usize]),
                    y1s.map_or(1.0, |v| v[r as usize]),
                )
            }));
            out.push(Geom {
                index: group[0],
                points,
                series: group,
            });
        }
    }

    fn resolution(&self, kind: CoordKind, _shape: &str) -> Resolution {
        if kind.polar {
            Resolution::Quadrant
        } else {
            Resolution::HalfBlock
        }
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        ctx.paint(el);
        let n = el.norm.len() / 2;
        let (top, bottom) = el.norm.split_at(n);
        let shape: &str = if &*el.shape == "area" {
            "line"
        } else {
            &el.shape
        };
        let close = ctx.kind.polar && !ctx.kind.helix;
        // 缺失值把面积切成多段。
        let mut start = 0;
        while start < n {
            while start < n && (top[start].1.is_nan() || bottom[start].1.is_nan()) {
                start += 1;
            }
            let mut end = start;
            while end < n && !top[end].1.is_nan() && !bottom[end].1.is_nan() {
                end += 1;
            }
            if end > start {
                let mut t: Vec<(f64, f64)> = top[start..end].to_vec();
                let mut b: Vec<(f64, f64)> = bottom[start..end].to_vec();
                if close && start == 0 && end == n && n > 2 {
                    t.push(closing_point(ctx, t[0]));
                    b.push(closing_point(ctx, b[0]));
                }
                let t = map_path(ctx, &curve(&t, shape));
                let mut b = map_path(ctx, &curve(&b, shape));
                b.reverse();
                let mut poly = t;
                poly.extend(b);
                ctx.canvas.fill_polygon(&poly);
            }
            start = end;
        }
    }
}

/// 散点（G2 point）。
pub struct Point;

impl Mark for Point {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").required(),
                ChannelDesc::new("y").required(),
                ChannelDesc::new("series").scale(Kind::Band),
                ChannelDesc::new("size"),
            ],
            pre: vec!["maybeZeroX", "maybeZeroY"],
            post: vec!["maybeSize"],
            default_shape: "point",
            tooltip: TooltipMode::TwoD,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        let series = ctx.v("series");
        let bw = ctx.bandwidth("x");
        for &i in &ctx.state.index {
            let r = i as usize;
            if xs[r].is_nan() || ys[r].is_nan() {
                continue;
            }
            let offset = series.map_or(0.0, |s| s[r] * bw);
            let x = if series.is_some() {
                xs[r] + offset + ctx.bandwidth("series") * bw / 2.0
            } else {
                x_center(ctx, xs[r])
            };
            out.push(Geom {
                index: i,
                points: vec![(x, y_center(ctx, ys[r]))],
                series: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let Some(&p) = el.norm.first() else { return };
        let (x, y) = ctx.coord.map(p);
        // 大小：G2 半径单位是 px；按约 8px 一格换算。半径不足一格时画字形。
        let radius = el.size / 8.0;
        if radius >= 0.9 {
            ctx.paint(el);
            let hollow = el.shape.starts_with("hollow");
            let (sx, sy) = ctx.canvas.sub();
            let (rx, ry) = (
                radius * f64::from(sx),
                radius * ctx.coord.aspect * f64::from(sy),
            );
            let (cx, cy) = (x * f64::from(sx), y * f64::from(sy));
            let (x0, x1) = ((cx - rx).floor() as i64, (cx + rx).ceil() as i64);
            let (y0, y1) = ((cy - ry).floor() as i64, (cy + ry).ceil() as i64);
            for py in y0..=y1 {
                for px in x0..=x1 {
                    let d = ((px as f64 + 0.5 - cx) / rx).powi(2)
                        + ((py as f64 + 0.5 - cy) / ry).powi(2);
                    let edge = d <= 1.0 && d >= (1.0 - 2.0 / rx.max(1.0)).powi(2);
                    if (hollow && edge) || (!hollow && d <= 1.0) {
                        ctx.canvas.plot(px, py);
                    }
                }
            }
            return;
        }
        ctx.glyph(
            x.floor() as i32,
            y.floor() as i32,
            point_glyph(&el.shape),
            el,
        );
    }
}

/// 文字（G2 text）。
pub struct Text;

impl Mark for Text {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x"),
                ChannelDesc::new("y"),
                ChannelDesc::new("text").scale(Kind::Identity),
                ChannelDesc::new("fontSize").scale(Kind::Identity),
                ChannelDesc::new("rotate").scale(Kind::Identity),
            ],
            pre: vec!["maybeTuple", "maybeZeroX", "maybeZeroY"],
            post: vec![],
            default_shape: "text",
            tooltip: TooltipMode::None,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let xs = ctx.v("x");
        let ys = ctx.v("y");
        for &i in &ctx.state.index {
            let r = i as usize;
            let x = xs.map_or(0.5, |v| x_center(ctx, v[r]));
            let y = ys.map_or(0.5, |v| y_center(ctx, v[r]));
            if x.is_nan() || y.is_nan() {
                continue;
            }
            out.push(Geom {
                index: i,
                points: vec![(x, y)],
                series: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let (Some(text), Some(&p)) = (el.text.as_deref(), el.norm.first()) else {
            return;
        };
        let (x, y) = ctx.coord.map(p);
        let width = unicode_width::UnicodeWidthStr::width(text) as f64;
        let align = ctx.style("textAlign").str().unwrap_or("center");
        let dx = px_to_cells(ctx.opts.at("style"), "dx", 8.0);
        let dy = px_to_cells(ctx.opts.at("style"), "dy", 16.0);
        let left = match align {
            "start" | "left" => x,
            "end" | "right" => x - width,
            _ => x - width / 2.0,
        } + dx;
        let baseline = ctx.style("textBaseline").str().unwrap_or("middle");
        let top = match baseline {
            "top" | "hanging" => y,
            "bottom" | "alphabetic" => y - 1.0,
            _ => y - 0.5,
        } + dy;
        let mut attrs = ctx.attrs;
        if ctx
            .style("fontWeight")
            .str()
            .is_some_and(|w| w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 600))
            || ctx.style("fontWeight").num().is_some_and(|n| n >= 600.0)
        {
            attrs |= attr::BOLD;
        }
        let bg = ctx
            .style("background")
            .bool()
            .unwrap_or(false)
            .then_some(ctx.color);
        let style = if bg.is_some() {
            Style {
                fg: ctx.theme.background.or(Some(Rgb(0, 0, 0))),
                bg,
                attrs,
            }
        } else {
            Style {
                fg: Some(ctx.color),
                bg: None,
                attrs,
            }
        };
        ctx.text(left.round() as i32, top.round() as i32, text, style, el);
    }
}

/// 参考线（G2 lineX / lineY）。
pub struct LineXY {
    /// lineX（竖线）为真。
    pub vertical: bool,
}

impl Mark for LineXY {
    fn props(&self) -> MarkProps {
        let name = if self.vertical { "x" } else { "y" };
        MarkProps {
            channels: vec![ChannelDesc::new(name).required()],
            pre: vec![if self.vertical {
                "maybeTupleX"
            } else {
                "maybeTupleY"
            }],
            post: vec![],
            default_shape: "line",
            tooltip: TooltipMode::None,
            label_position: if self.vertical { "top" } else { "right" },
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let name = if self.vertical { "x" } else { "y" };
        let Some(vs) = ctx.v(name) else { return };
        let bw = ctx.bandwidth(name);
        for &i in &ctx.state.index {
            let v = vs[i as usize] + bw / 2.0;
            if v.is_nan() {
                continue;
            }
            let points = if self.vertical {
                vec![(v, 0.0), (v, 1.0)]
            } else {
                vec![(0.0, v), (1.0, v)]
            };
            out.push(Geom {
                index: i,
                points,
                series: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        if el.norm.len() < 2 {
            return;
        }
        let dashed = !ctx.style("lineDash").arr().is_empty();
        if ctx.kind.polar {
            ctx.paint(el);
            // 参考线在极坐标下沿圆弧 / 半径方向（细分映射）。
            let mut path = Vec::new();
            ctx.coord.map_segment(el.norm[0], el.norm[1], &mut path);
            ctx.canvas.polyline(&path);
            return;
        }
        let (a, b) = (ctx.coord.map(el.norm[0]), ctx.coord.map(el.norm[1]));
        if (a.0 - b.0).abs() < 1e-9 {
            let x = a.0.floor().min(ctx.coord.x + ctx.coord.width - 1.0) as i32;
            let (y0, y1) = (a.1.min(b.1).floor() as i32, a.1.max(b.1).ceil() as i32);
            for y in y0..y1 {
                if !dashed || (y - y0) % 2 == 0 {
                    ctx.glyph(x, y, '│', el);
                }
            }
        } else {
            let y = a.1.floor().min(ctx.coord.y + ctx.coord.height - 1.0) as i32;
            let (x0, x1) = (a.0.min(b.0).floor() as i32, a.0.max(b.0).ceil() as i32);
            for x in x0..x1 {
                let ch = if dashed {
                    if (x - x0) % 2 == 0 { '╌' } else { ' ' }
                } else {
                    '─'
                };
                if ch != ' ' {
                    ctx.glyph(x, y, ch, el);
                }
            }
        }
    }
}

/// rect / range 的变体。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RectKind {
    /// x、x1、y、y1 都可编码。
    Rect,
    /// x、y 为区间。
    Range,
    /// 只有 x 区间，纵向铺满。
    RangeX,
    /// 只有 y 区间，横向铺满。
    RangeY,
}

/// 矩形（G2 rect / range / rangeX / rangeY）。
pub struct Rect {
    /// 变体。
    pub kind: RectKind,
}

impl Mark for Rect {
    fn props(&self) -> MarkProps {
        let channels = match self.kind {
            RectKind::RangeX => vec![ChannelDesc::new("x").required()],
            RectKind::RangeY => vec![ChannelDesc::new("y").required()],
            _ => vec![
                ChannelDesc::new("x").required(),
                ChannelDesc::new("y").required(),
            ],
        };
        MarkProps {
            channels,
            pre: match self.kind {
                RectKind::Rect => vec!["maybeTupleX", "maybeZeroY1"],
                RectKind::RangeX => vec!["maybeTupleX", "maybeTuple"],
                RectKind::RangeY => vec!["maybeTupleY", "maybeTuple"],
                _ => vec!["maybeTuple"],
            },
            post: vec![],
            default_shape: "rect",
            tooltip: TooltipMode::OneD,
            label_position: "inside",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (bwx, bwy) = (ctx.bandwidth("x"), ctx.bandwidth("y"));
        // 起点取通道值；终点取 x1/y1 通道，没有时起点加带宽（带比例尺）或铺满。
        let span = |start: &str, end: &str, band: f64, r: usize| -> (f64, f64) {
            match (ctx.v(start), ctx.v(end)) {
                (Some(a), Some(b)) => (a[r], b[r]),
                (Some(a), None) => (a[r], a[r] + band),
                _ => (0.0, 1.0),
            }
        };
        for &i in &ctx.state.index {
            let r = i as usize;
            let (x0, x1) = if self.kind == RectKind::RangeY {
                (0.0, 1.0)
            } else {
                span("x", "x1", bwx, r)
            };
            let (y0, y1) = if self.kind == RectKind::RangeX {
                (0.0, 1.0)
            } else {
                span("y", "y1", bwy, r)
            };
            if [x0, x1, y0, y1].iter().any(|v| v.is_nan()) {
                continue;
            }
            out.push(Geom {
                index: i,
                points: vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
                series: Vec::new(),
            });
        }
    }

    fn resolution(&self, kind: CoordKind, _shape: &str) -> Resolution {
        if kind.polar {
            Resolution::Quadrant
        } else if self.kind == RectKind::Rect {
            if kind.transposed {
                Resolution::EighthsH
            } else {
                Resolution::EighthsV
            }
        } else {
            Resolution::HalfBlock
        }
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        if el.norm.len() < 4 {
            return;
        }
        ctx.paint(el);
        if ctx.kind.polar {
            let poly = ctx.coord.map_polygon(&el.norm);
            ctx.canvas.fill_polygon(&poly);
            return;
        }
        let (a, b) = (ctx.coord.map(el.norm[0]), ctx.coord.map(el.norm[2]));
        let (x0, mut x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, mut y1) = (a.1.min(b.1), a.1.max(b.1));
        // `_gap`（treemap / partition 内部用）：右、下边各收一个子像素，相邻色块之间留缝，
        // 代替 G2 的白色描边 / inset（px 级的 inset 在终端里看不出来）。
        if ctx.style("_gap").bool() == Some(true) {
            let (sx, sy) = ctx.canvas.sub();
            x1 -= 1.0 / f64::from(sx);
            y1 -= 1.0 / f64::from(sy);
            if x1 <= x0 || y1 <= y0 {
                return;
            }
        }
        if &*el.shape == "hollow" {
            ctx.canvas
                .polyline(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]);
        } else {
            ctx.canvas.fill_rect(x0, y0, x1, y1);
        }
    }
}
