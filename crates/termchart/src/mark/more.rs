//! 其余 mark：cell、link、vector、polygon、box、boxplot（复合）。

use super::*;
use crate::canvas::Resolution;
use crate::data::{Column, Table};
use crate::opt;

/// 热力格（G2 cell）：x、y 都是带比例尺，整格填背景色。
pub struct Cell;

impl Mark for Cell {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").scale(Kind::Band).required(),
                ChannelDesc::new("y").scale(Kind::Band).required(),
            ],
            pre: vec!["maybeZeroX", "maybeZeroY", "maybeZeroPadding"],
            post: vec![],
            default_shape: "cell",
            tooltip: TooltipMode::TwoD,
            label_position: "inside",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        let (bwx, bwy) = (ctx.bandwidth("x"), ctx.bandwidth("y"));
        for &i in &ctx.state.index {
            let r = i as usize;
            let (x, y) = (xs[r], ys[r]);
            if x.is_nan() || y.is_nan() {
                continue;
            }
            out.push(Geom {
                index: i,
                points: vec![(x, y), (x + bwx, y), (x + bwx, y + bwy), (x, y + bwy)],
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, kind: CoordKind, _shape: &str) -> Resolution {
        // 热力格按整格填背景色：每格一个颜色，不会出现半块条纹，上面叠标签也清楚。
        if kind.polar {
            Resolution::Quadrant
        } else {
            Resolution::Cell
        }
    }

    fn resolution_with(&self, kind: CoordKind, shape: &str, opts: &Opt) -> Resolution {
        // 要留缝（inset / 描边）时用半块：竖向能留半行的缝，2 行高的格子也分得开。
        if !kind.polar && cell_gap(opts.get("style")) {
            Resolution::HalfBlock
        } else {
            self.resolution(kind, shape)
        }
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        ctx.paint(el);
        if ctx.kind.polar {
            let poly = ctx.coord.map_polygon(&el.norm);
            ctx.canvas.fill_polygon(&poly);
            return;
        }
        let (a, b) = (ctx.coord.map(el.norm[0]), ctx.coord.map(el.norm[2]));
        let (x0, y0, mut x1, mut y1) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
        // G2 的 inset / 描边在相邻格之间留出缝：px 级的缝在终端里取整成 0，按格留——右边空一列
        // （格子至少 3 列宽）、下边空一个子像素（至少 3 个子像素高），太小的格子不留。
        if cell_gap(ctx.opts.get("style")) {
            let (sx, sy) = ctx.canvas.sub();
            let (px, py) = (1.0 / f64::from(sx), 1.0 / f64::from(sy));
            if x1 - x0 >= 3.0 - 1e-9 {
                x1 = (x1 - 1.0).max(x0 + px);
            }
            if y1 - y0 >= 3.0 * py - 1e-9 {
                y1 -= py;
            }
        }
        ctx.canvas.fill_rect(x0, y0, x1, y1);
    }
}

/// cell 的 `inset`（≥ 1px）或描边是否要在格子之间留缝。
fn cell_gap(style: &Opt) -> bool {
    let inset = [
        "inset",
        "insetLeft",
        "insetRight",
        "insetTop",
        "insetBottom",
    ]
    .iter()
    .any(|k| style.get(k).num().is_some_and(|v| v >= 1.0));
    let stroke =
        style.get("stroke").str().is_some() && style.get("lineWidth").num().is_none_or(|w| w > 0.0);
    inset || stroke
}

/// 连线（G2 link）：从 (x, y) 到 (x1, y1)。
pub struct Link;

impl Mark for Link {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").required(),
                ChannelDesc::new("y").required(),
            ],
            pre: vec!["maybeIdentityY", "maybeIdentityX"],
            post: vec![],
            default_shape: "link",
            tooltip: TooltipMode::TwoD,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        let x1s = ctx.v("x1").unwrap_or(xs);
        let y1s = ctx.v("y1").unwrap_or(ys);
        let (bwx, bwy) = (ctx.bandwidth("x") / 2.0, ctx.bandwidth("y") / 2.0);
        for &i in &ctx.state.index {
            let r = i as usize;
            let p = [(xs[r] + bwx, ys[r] + bwy), (x1s[r] + bwx, y1s[r] + bwy)];
            if p.iter().any(|q| q.0.is_nan() || q.1.is_nan()) {
                continue;
            }
            out.push(Geom {
                index: i,
                points: p.to_vec(),
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        ctx.paint(el);
        let mut path = Vec::new();
        ctx.coord.map_segment(el.norm[0], el.norm[1], &mut path);
        if path.len() < 2 {
            return;
        }
        let (from, to) = (path[0], path[path.len() - 1]);
        match &*el.shape {
            "smooth" => path = super::relation::smooth_path(from, to),
            "vhv" => path = vhv_path(from, to, ctx.kind.transposed, 1.0 / 3.0),
            "arc" if ctx.kind.polar => {
                path = quadratic_path(from, ctx.coord.center().0, to);
            }
            "arc" => path = half_circle_path(from, to, ctx.coord.aspect),
            _ => {}
        }
        thick_polyline(
            ctx.canvas,
            &path,
            ctx.style("lineWidth").num().unwrap_or(1.0),
        );
        // G2 link 形状的 style.arrow：终点画箭头（smooth / vhv / arc 形状没有箭头）。
        let arrow =
            matches!(&*el.shape, "link" | "line") && ctx.style("arrow").bool() == Some(true);
        if &*el.shape == "arrow" || arrow {
            arrow_head(
                el,
                ctx,
                path[path.len().saturating_sub(2)],
                path[path.len() - 1],
            );
        }
    }
}

/// 按 `lineWidth`（px，横向约 8px 一格）加粗的折线：每段沿与它垂直的轴多画几遍、
/// 每遍错开一个子像素（大体竖直的段横向加粗，否则纵向加粗）。比默认线宽（1px）粗的线
/// 至少两个子像素宽——盲文一个子像素已是半格，按比例换算会和 1px 的线一样细
/// （K 线的实体和影线分不出来）。
pub(crate) fn thick_polyline(canvas: &mut crate::canvas::Canvas, path: &[(f64, f64)], width: f64) {
    let (sx, sy) = canvas.sub();
    let copies = |vertical: bool| -> (i32, f64) {
        let per_cell = if vertical {
            f64::from(sx)
        } else {
            f64::from(sy)
        };
        let cells = if vertical { width / 8.0 } else { width / 16.0 };
        let mut n = (cells * per_cell).round().max(1.0) as i32;
        if width >= 2.5 {
            n = n.max(2);
        }
        (n, 1.0 / per_cell)
    };
    if path.len() == 1 || copies(true).0 == 1 && copies(false).0 == 1 {
        canvas.polyline(path);
        return;
    }
    for w in path.windows(2) {
        let ((ax, ay), (bx, by)) = (w[0], w[1]);
        let vertical = (by - ay).abs() * 2.0 > (bx - ax).abs();
        let (n, step) = copies(vertical);
        let first = -f64::from(n - 1) / 2.0;
        for k in 0..n {
            let off = (first + f64::from(k)) * step;
            if vertical {
                canvas.line(ax + off, ay, bx + off, by);
            } else {
                canvas.line(ax, ay + off, bx, by + off);
            }
        }
    }
}

/// G2 link `vhv`：先沿纵向走 `ratio`，横向到终点所在列，再纵向到终点（转置时横纵互换）。
fn vhv_path(from: (f64, f64), to: (f64, f64), transposed: bool, ratio: f64) -> Vec<(f64, f64)> {
    if transposed {
        let mx = from.0 + (to.0 - from.0) * ratio;
        vec![from, (mx, from.1), (mx, to.1), to]
    } else {
        let my = from.1 + (to.1 - from.1) * ratio;
        vec![from, (from.0, my), (to.0, my), to]
    }
}

/// G2 link `arc`（直角坐标）：以两点为直径的半圆，按屏幕方向顺时针从起点画到终点。
/// 格子不是正方形：先把纵向换算成与横向同一尺度（除以宽高比），算完再换回来。
fn half_circle_path(from: (f64, f64), to: (f64, f64), aspect: f64) -> Vec<(f64, f64)> {
    let aspect = if aspect > 0.0 { aspect } else { 0.5 };
    let (fx, fy) = (from.0, from.1 / aspect);
    let (tx, ty) = (to.0, to.1 / aspect);
    let (cx, cy) = ((fx + tx) / 2.0, (fy + ty) / 2.0);
    let r = ((tx - fx).powi(2) + (ty - fy).powi(2)).sqrt() / 2.0;
    if r < 1e-9 {
        return vec![from, to];
    }
    let a0 = (fy - cy).atan2(fx - cx);
    let steps = ((r * 2.0) as usize).clamp(12, 96);
    (0..=steps)
        .map(|k| {
            let a = a0 + std::f64::consts::PI * k as f64 / steps as f64;
            (cx + r * a.cos(), (cy + r * a.sin()) * aspect)
        })
        .collect()
}

/// 二次贝塞尔曲线（G2 link `arc` 在极坐标下以圆心为控制点）。
fn quadratic_path(a: (f64, f64), c: (f64, f64), b: (f64, f64)) -> Vec<(f64, f64)> {
    (0..=32)
        .map(|k| {
            let t = f64::from(k) / 32.0;
            let u = 1.0 - t;
            (
                u * u * a.0 + 2.0 * u * t * c.0 + t * t * b.0,
                u * u * a.1 + 2.0 * u * t * c.1 + t * t * b.1,
            )
        })
        .collect()
}

fn arrow_head(el: &Element, ctx: &mut DrawCtx<'_>, from: (f64, f64), to: (f64, f64)) {
    let dx = to.0 - from.0;
    let dy = (to.1 - from.1) / ctx.coord.aspect;
    let angle = dy.atan2(dx);
    let glyph = match ((angle.to_degrees() + 360.0 + 22.5) % 360.0 / 45.0) as u32 {
        0 => '→',
        1 => '↘',
        2 => '↓',
        3 => '↙',
        4 => '←',
        5 => '↖',
        6 => '↑',
        _ => '↗',
    };
    // 终点恰好在绘图区右 / 下边界上时收进来（否则箭头落在坐标轴那一格、被裁掉）。
    let to = onto_plot(ctx.coord, to);
    ctx.glyph(to.0.floor() as i32, to.1.floor() as i32, glyph, el);
}

/// 向量场（G2 vector）：从 (x, y) 出发，按 rotate（弧度）和 size（px）画箭头。
pub struct Vector;

impl Mark for Vector {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").required(),
                ChannelDesc::new("y").required(),
                ChannelDesc::new("rotate").scale(Kind::Identity),
                ChannelDesc::new("size").scale(Kind::Identity),
            ],
            pre: vec![],
            post: vec![],
            default_shape: "vector",
            tooltip: TooltipMode::TwoD,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        let rot = ctx.v("rotate");
        let size = ctx.v("size");
        for &i in &ctx.state.index {
            let r = i as usize;
            let (x, y) = (xs[r], ys[r]);
            if x.is_nan() || y.is_nan() {
                continue;
            }
            // G2 vector：rotate 是角度（度），以 (x, y) 为中点，长度 size（px）。
            let angle = rot.map_or(0.0, |v| v[r]).to_radians();
            let s = size.map_or(6.0, |s| s[r]);
            // 像素后端直接用 px；终端按横 8px 一列、纵 `8 / 宽高比` px 一行换算成格。
            let (sx, sy) = if ctx.pixel {
                (s, s)
            } else {
                (s / 8.0, s / 8.0 * ctx.coord.aspect)
            };
            let vx = sx / ctx.coord.width.max(1e-9) * angle.cos();
            let vy = -sy / ctx.coord.height.max(1e-9) * angle.sin();
            out.push(Geom {
                index: i,
                points: vec![(x - vx / 2.0, y - vy / 2.0), (x + vx / 2.0, y + vy / 2.0)],
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        ctx.paint(el);
        let (a, b) = (ctx.coord.map(el.norm[0]), ctx.coord.map(el.norm[1]));
        ctx.canvas.line(a.0, a.1, b.0, b.1);
        arrow_head(el, ctx, a, b);
    }
}

/// 多边形（G2 polygon）：按 series（或 color）分组，每组的点围成一个多边形。
pub struct Polygon;

impl Mark for Polygon {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").required(),
                ChannelDesc::new("y").required(),
                ChannelDesc::new("series").scale(Kind::Identity),
            ],
            pre: vec!["maybeSeries"],
            post: vec![],
            default_shape: "polygon",
            tooltip: TooltipMode::TwoD,
            label_position: "inside",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        // 顶点是数组字段（`x: [x0, x1, …]`，载入后展开成 x、x1、x2…）：每行一个多边形（G2 同，
        // voronoi、hexjson 等布局回调的输出）。
        let mut vx = vec![xs];
        let mut vy = vec![ys];
        for i in 1.. {
            match (ctx.v(&format!("x{i}")), ctx.v(&format!("y{i}"))) {
                (Some(a), Some(b)) => {
                    vx.push(a);
                    vy.push(b);
                }
                _ => break,
            }
        }
        if vx.len() >= 3 {
            for &r in &ctx.state.index {
                let points: Vec<(f64, f64)> = vx
                    .iter()
                    .zip(&vy)
                    .map(|(a, b)| (a[r as usize], b[r as usize]))
                    .filter(|p| !p.0.is_nan() && !p.1.is_nan())
                    .collect();
                if points.len() >= 3 {
                    out.push(Geom {
                        index: r,
                        points,
                        series: Vec::new(),
                        z: Vec::new(),
                    });
                }
            }
            return;
        }
        for group in ctx.series_groups() {
            let points: Vec<(f64, f64)> = group
                .iter()
                .map(|&r| (xs[r as usize], ys[r as usize]))
                .filter(|p| !p.0.is_nan() && !p.1.is_nan())
                .collect();
            if !points.is_empty() {
                out.push(Geom {
                    index: group[0],
                    points,
                    series: group,
                    z: Vec::new(),
                });
            }
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Quadrant
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        ctx.paint(el);
        if &*el.shape == "ribbon" && el.norm.len() == 4 {
            let poly = super::relation::ribbon_polygon(&el.norm, ctx.coord, ctx.kind.polar);
            ctx.canvas.fill_polygon(&poly);
            return;
        }
        let poly = ctx.coord.map_polygon(&el.norm);
        if &*el.shape == "hollow" {
            let mut closed = poly.clone();
            closed.extend(poly.first());
            ctx.canvas.polyline(&closed);
            return;
        }
        match super::area_outline(ctx, el) {
            super::Outline::Gap => {
                let (sx, sy) = ctx.canvas.sub();
                ctx.canvas
                    .fill_polygon(&super::shrink_polygon(&poly, (sx, sy), GAP_PX));
            }
            super::Outline::Line(paint) => {
                ctx.canvas.fill_polygon(&poly);
                ctx.canvas.set_paint(paint);
                let mut closed = poly.clone();
                closed.extend(poly.first());
                ctx.canvas.polyline(&closed);
            }
            super::Outline::None => ctx.canvas.fill_polygon(&poly),
        }
    }
}

/// 与页面同色的描边在终端里画成缝：多边形每个顶点向内收的子像素数（两侧各收一点，合起来
/// 至少空出一排像素中心）。
const GAP_PX: f64 = 1.2;

/// 直角坐标的箱线图：箱体是实心四分块，中位线是一个子像素（半格）厚的横条（转置时竖条），
/// 颜色取描边色（G2 默认黑色），与箱体颜色太接近时换成白色；须线、端线用制表符字形。
/// `m` 是映射后的 14 个点（见 `Boxplot::geometry`）。
fn draw_box_cells(el: &Element, ctx: &mut DrawCtx<'_>, m: &[(f64, f64)]) {
    let vertical = !ctx.kind.transposed;
    // 箱体。
    let (bx0, bx1) = (m[2].0.min(m[4].0), m[2].0.max(m[4].0));
    let (by0, by1) = (m[2].1.min(m[4].1), m[2].1.max(m[4].1));
    ctx.canvas.fill_rect(bx0, by0, bx1, by1);
    // 中位线：一个子像素厚，落在中位数所在的子像素上。
    let stroke = ctx
        .style("stroke")
        .str()
        .and_then(Rgb::parse)
        .unwrap_or(Rgb(0, 0, 0));
    let median_color = if stroke.contrast(ctx.fill) < 2.0 {
        if ctx.fill.luminance() > 0.5 {
            Rgb(0, 0, 0)
        } else {
            Rgb(255, 255, 255)
        }
    } else {
        stroke
    };
    let (sx, sy) = ctx.canvas.sub();
    ctx.canvas
        .set_paint(Paint::opaque(median_color, ctx.priority + 1, el.id));
    if vertical {
        let s = f64::from(sy);
        let py = (m[6].1 * s)
            .floor()
            .clamp(by0 * s, (by1 * s - 1.0).max(by0 * s));
        ctx.canvas.fill_rect(bx0, py / s, bx1, (py + 1.0) / s);
    } else {
        let s = f64::from(sx);
        let px = (m[6].0 * s)
            .floor()
            .clamp(bx0 * s, (bx1 * s - 1.0).max(bx0 * s));
        ctx.canvas.fill_rect(px / s, by0, (px + 1.0) / s, by1);
    }
    // 须线与端线：只画在箱体之外整格空着的格子上。
    let cell = |v: f64| v.floor() as i32;
    if vertical {
        let col = cell(m[0].0);
        // 按屏幕坐标取上下端（y 轴反向时最大值在下面）；两条端线的横向范围相同。
        let (top, q3, q1, bottom) = (m[0].1.min(m[9].1), by0, by1, m[0].1.max(m[9].1));
        let caps = |ctx: &mut DrawCtx<'_>, row: i32, a: (f64, f64), b: (f64, f64), mid: char| {
            for c in cell(a.0.min(b.0))..=cell(a.0.max(b.0) - 1e-9) {
                ctx.glyph(c, row, if c == col { mid } else { '─' }, el);
            }
        };
        // 一行里箱体有没有画到像素（按像素中心）：没有的行才放须线字形。
        let half = 0.5 / f64::from(sy);
        let above = |r: i32| q3 > f64::from(r + 1) - half;
        let below = |r: i32| q1 <= f64::from(r) + half;
        let (r_top, r_bottom) = (cell(top), cell(bottom - 1e-9));
        let upper: Vec<i32> = ((r_top + 1)..=cell(q3)).filter(|&r| above(r)).collect();
        let lower: Vec<i32> = (cell(q1)..r_bottom).filter(|&r| below(r)).collect();
        for &r in upper.iter().chain(&lower) {
            ctx.glyph(col, r, '│', el);
        }
        if above(r_top) {
            caps(
                ctx,
                r_top,
                m[12],
                m[13],
                if upper.is_empty() { '─' } else { '┬' },
            );
        }
        if below(r_bottom) && r_bottom > r_top {
            caps(
                ctx,
                r_bottom,
                m[10],
                m[11],
                if lower.is_empty() { '─' } else { '┴' },
            );
        }
    } else {
        let row = cell(m[0].1);
        // 转置后数值轴横向：最大值在右、最小值在左（与坐标轴方向无关，按屏幕坐标取）。
        let (lo_x, hi_x) = (m[0].0.min(m[9].0), m[0].0.max(m[9].0));
        let caps = |ctx: &mut DrawCtx<'_>, col: i32, a: (f64, f64), b: (f64, f64), mid: char| {
            for r in cell(a.1.min(b.1))..=cell(a.1.max(b.1) - 1e-9) {
                ctx.glyph(col, r, if r == row { mid } else { '│' }, el);
            }
        };
        let half = 0.5 / f64::from(sx);
        let left = |c: i32| bx0 > f64::from(c + 1) - half;
        let right = |c: i32| bx1 <= f64::from(c) + half;
        let (c_lo, c_hi) = (cell(lo_x), cell(hi_x - 1e-9));
        let lower: Vec<i32> = ((c_lo + 1)..=cell(bx0)).filter(|&c| left(c)).collect();
        let upper: Vec<i32> = (cell(bx1)..c_hi).filter(|&c| right(c)).collect();
        for &c in lower.iter().chain(&upper) {
            ctx.glyph(c, row, '─', el);
        }
        if left(c_lo) {
            caps(
                ctx,
                c_lo,
                m[10],
                m[11],
                if lower.is_empty() { '│' } else { '├' },
            );
        }
        if right(c_hi) && c_hi > c_lo {
            caps(
                ctx,
                c_hi,
                m[12],
                m[13],
                if upper.is_empty() { '│' } else { '┤' },
            );
        }
    }
}

/// 箱线（G2 box）：y..y4 依次为最小、下四分位、中位、上四分位、最大。
pub struct Boxplot {
    /// 复合版（boxplot）：从原始值计算统计量。
    pub composite: bool,
}

impl Mark for Boxplot {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").scale(Kind::Band).required(),
                ChannelDesc::new("y").required(),
                ChannelDesc::new("series").scale(Kind::Band),
            ],
            pre: vec!["maybeZeroX"],
            post: vec![],
            default_shape: "box",
            tooltip: TooltipMode::OneD,
            label_position: "top",
        }
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        if !self.composite {
            return Vec::new();
        }
        let Some(table) = crate::opts::table_of(mark.get("data")) else {
            return Vec::new();
        };
        let encode = mark.get("encode");
        // G2 boxplot：`style.point: false` 不画离群点，须线到最小 / 最大值，style 原样给箱子；
        // 否则 `box*` 给箱子、`point*` 给离群点（subObject）。
        let style = mark.get("style");
        let with_points = style.get("point").bool() != Some(false);
        let x_field = encode.get("x").str().map(str::to_string);
        let y_field = encode.get("y").str().unwrap_or("y").to_string();
        let color_field = encode.get("color").str().map(str::to_string);
        let series_field = encode.get("series").str().map(str::to_string);
        // 按 (x, color, series) 分组计算五数与离群点（G2 groupX 的分组通道）。
        let mut groups: Vec<((Value, Value, Value), Vec<f64>)> = Vec::new();
        for r in 0..table.len() {
            // 没有 x 时所有值一组；类别名为空，坐标轴上不出现虚构的 "0"。
            let x = x_field
                .as_deref()
                .map_or(Value::Str("".into()), |f| table.get(r, f));
            let c = color_field
                .as_deref()
                .map_or(Value::Null, |f| table.get(r, f));
            let s = series_field
                .as_deref()
                .map_or(Value::Null, |f| table.get(r, f));
            let Some(y) = table.get(r, &y_field).as_f64() else {
                continue;
            };
            match groups
                .iter_mut()
                .find(|(k, _)| k.0 == x && k.1 == c && k.2 == s)
            {
                Some((_, v)) => v.push(y),
                None => groups.push(((x, c, s), vec![y])),
            }
        }
        let mut boxes: Vec<Vec<(String, Value)>> = Vec::new();
        let mut outliers: Vec<Vec<(String, Value)>> = Vec::new();
        for ((x, c, s), mut values) in groups {
            values.sort_by(f64::total_cmp);
            let q = |p: f64| {
                let h = (values.len() - 1) as f64 * p;
                let (lo, hi) = (h.floor() as usize, h.ceil() as usize);
                values[lo] + (values[hi] - values[lo]) * (h - lo as f64)
            };
            let (q1, q2, q3) = (q(0.25), q(0.5), q(0.75));
            let iqr = q3 - q1;
            let (lo, hi) = if with_points {
                (q1 - 1.5 * iqr, q3 + 1.5 * iqr)
            } else {
                (f64::NEG_INFINITY, f64::INFINITY)
            };
            let inside: Vec<f64> = values
                .iter()
                .copied()
                .filter(|v| *v >= lo && *v <= hi)
                .collect();
            let min = inside.first().copied().unwrap_or(q1);
            let max = inside.last().copied().unwrap_or(q3);
            let mut row = vec![
                ("x".to_string(), x.clone()),
                ("min".into(), Value::Num(min)),
                ("q1".into(), Value::Num(q1)),
                ("median".into(), Value::Num(q2)),
                ("q3".into(), Value::Num(q3)),
                ("max".into(), Value::Num(max)),
            ];
            if color_field.is_some() {
                row.push(("color".into(), c.clone()));
            }
            if series_field.is_some() {
                row.push(("series".into(), s.clone()));
            }
            boxes.push(row);
            for v in values.iter().filter(|v| **v < lo || **v > hi) {
                let mut row = vec![("x".to_string(), x.clone()), ("y".into(), Value::Num(*v))];
                if color_field.is_some() {
                    row.push(("color".into(), c.clone()));
                }
                if series_field.is_some() {
                    row.push(("series".into(), s.clone()));
                }
                outliers.push(row);
            }
        }
        let mut box_encode = opt! {"x" => "x", "y" => vec!["min", "q1", "median", "q3", "max"]};
        let mut point_encode = opt! {"x" => "x", "y" => "y"};
        if color_field.is_some() {
            box_encode = box_encode.with("color", "color").with("series", "color");
            point_encode = point_encode.with("color", "color").with("series", "color");
        }
        if series_field.is_some() {
            box_encode = box_encode.with("series", "series");
            point_encode = point_encode.with("series", "series");
        }
        // 坐标轴标题用原始字段（G2 显示 y 字段名，而不是 min, q1, … 这些中间列）。
        let mut axis = mark.get("axis").clone();
        if !axis.is_false() {
            for (ch, field) in [("y", Some(y_field.clone())), ("x", x_field.clone())] {
                let mut a = axis.get(ch).clone();
                if a.is_false() || !a.get("title").is_null() {
                    continue;
                }
                a.obj_mut().set(
                    "title",
                    field.map_or(Opt::Bool(false), |f| Opt::from(f.as_str())),
                );
                axis.obj_mut().set(ch, a);
            }
        }
        // 形状（例如 G2 小提琴图里叠在 density 上的 'violin' 细箱）保留到 box 子 mark。
        if !encode.get("shape").is_null() {
            box_encode
                .obj_mut()
                .set("shape", encode.get("shape").clone());
        }
        let mut box_mark = mark.clone();
        let o = box_mark.obj_mut();
        o.set("type", Opt::from("box"));
        o.set("data", Opt::Table(Arc::new(Table::from_rows(boxes))));
        o.set("encode", box_encode);
        o.set("axis", axis);
        if !with_points {
            let mut st = style.clone();
            if st.as_obj().is_some() {
                st.obj_mut().remove("point");
            }
            o.set("style", st);
            return vec![box_mark];
        }
        o.set("style", super::hierarchy::sub_object(style, "box"));
        let mut point_mark = opt! {"type" => "point", "encode" => point_encode, "tooltip" => false};
        point_mark
            .obj_mut()
            .set("data", Opt::Table(Arc::new(Table::from_rows(outliers))));
        point_mark.obj_mut().set(
            "style",
            opt! {"shape" => "hollow"}.merged(&super::hierarchy::sub_object(style, "point")),
        );
        vec![box_mark, point_mark]
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let Some(xs) = ctx.v("x") else { return };
        let ys: Vec<&[f64]> = ["y", "y1", "y2", "y3", "y4"]
            .iter()
            .filter_map(|n| ctx.v(n))
            .collect();
        if ys.len() < 5 {
            return;
        }
        let series = ctx.v("series");
        let gw = ctx.bandwidth("x");
        let ratio = if series.is_some() {
            ctx.bandwidth("series")
        } else {
            1.0
        };
        let w = gw * ratio;
        for &i in &ctx.state.index {
            let r = i as usize;
            let x0 = xs[r] + series.map_or(0.0, |s| s[r] * gw);
            let v: Vec<f64> = ys.iter().map(|c| c[r]).collect();
            if x0.is_nan() || v.iter().any(|y| y.is_nan()) {
                continue;
            }
            let (x1, xm, x2) = (x0, x0 + w / 2.0, x0 + w);
            // 点序：须线上端、箱体四角、中位线、须线下端（与 G2 box 的点集合等价）。
            let points = vec![
                (xm, v[4]),
                (xm, v[3]),
                (x1, v[3]),
                (x2, v[3]),
                (x2, v[1]),
                (x1, v[1]),
                (x1, v[2]),
                (x2, v[2]),
                (xm, v[1]),
                (xm, v[0]),
                (x1 + w * 0.25, v[0]),
                (x1 + w * 0.75, v[0]),
                (x1 + w * 0.25, v[4]),
                (x1 + w * 0.75, v[4]),
            ];
            out.push(Geom {
                index: i,
                points,
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, kind: CoordKind, shape: &str) -> Resolution {
        // 直角坐标的箱子：实心四分块（半格精度），中位线是半格厚的一条；须线、端线用制表符。
        // 盲文的箱体是一片点阵，中位线又是实心的，看起来像两种东西。
        if kind.polar || shape == "violin" {
            Resolution::Braille
        } else {
            Resolution::Quadrant
        }
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        if el.norm.len() < 14 {
            return;
        }
        ctx.paint(el);
        let m: Vec<(f64, f64)> = el.norm.iter().map(|&p| ctx.coord.map(p)).collect();
        let line = |c: &mut Canvas, a: (f64, f64), b: (f64, f64)| c.line(a.0, a.1, b.0, b.1);
        let median_color = ctx.theme.background.unwrap_or(Rgb(255, 255, 255));
        // G2 box 的 violin 形状：叠在小提琴（density）上的细箱——中线贯穿须线，
        // q1..q3 一个约 1 格（8px）宽的窄条，中位数一个背景色的点；不画整宽箱体，免得盖住小提琴。
        if &*el.shape == "violin" && !ctx.kind.polar {
            line(ctx.canvas, m[0], m[9]);
            let (q3, q1) = (m[1], m[8]);
            let off = if ctx.kind.transposed {
                (0.0, 0.25)
            } else {
                (0.5, 0.0)
            };
            ctx.canvas.fill_polygon(&[
                (q3.0 - off.0, q3.1 - off.1),
                (q3.0 + off.0, q3.1 + off.1),
                (q1.0 + off.0, q1.1 + off.1),
                (q1.0 - off.0, q1.1 - off.1),
            ]);
            let med = ((m[6].0 + m[7].0) / 2.0, (m[6].1 + m[7].1) / 2.0);
            ctx.canvas
                .set_paint(Paint::opaque(median_color, ctx.priority + 1, el.id));
            line(ctx.canvas, med, med);
            return;
        }
        if !ctx.kind.polar {
            draw_box_cells(el, ctx, &m);
            return;
        }
        // 箱体（填充）、中位线、上下须线与端线。
        ctx.canvas.fill_polygon(&[m[2], m[3], m[4], m[5]]);
        line(ctx.canvas, m[0], m[1]);
        line(ctx.canvas, m[8], m[9]);
        line(ctx.canvas, m[10], m[11]);
        line(ctx.canvas, m[12], m[13]);
        ctx.canvas
            .set_paint(Paint::opaque(median_color, ctx.priority + 1, el.id));
        line(ctx.canvas, m[6], m[7]);
    }
}

/// 注册复合 mark 与别名。
pub fn register_composites(r: &mut Registry) {
    let _ = (r, Column::Num(Vec::new()));
}
