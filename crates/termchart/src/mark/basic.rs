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

/// point mark 每行的归一化位置（[`Point`] 的几何；列式快路径逐行调用，不建 [`Geom`]）。
pub struct PointPositions<'a> {
    xs: &'a [f64],
    ys: &'a [f64],
    series: Option<&'a [f64]>,
    x1s: Option<&'a [f64]>,
    y1s: Option<&'a [f64]>,
    dxs: Option<&'a [f64]>,
    dys: Option<&'a [f64]>,
    bw: f64,
    series_bw: f64,
    x_half: f64,
    y_half: f64,
}

impl<'a> PointPositions<'a> {
    /// 没有 x / y 通道时为 `None`。
    pub fn new(ctx: &'a GeomCtx<'_>) -> Option<PointPositions<'a>> {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return None;
        };
        Some(PointPositions {
            xs,
            ys,
            series: ctx.v("series"),
            // G2 point：有 x1 / y1（例如 bin 的区间）时取中点；dx / dy（jitter）是归一化偏移。
            x1s: ctx.v("x1"),
            y1s: ctx.v("y1"),
            dxs: ctx.v("dx"),
            dys: ctx.v("dy"),
            bw: ctx.bandwidth("x"),
            series_bw: ctx.bandwidth("series"),
            x_half: ctx.bandwidth("x") / 2.0,
            y_half: ctx.bandwidth("y") / 2.0,
        })
    }

    /// 第 `r` 行的归一化点；x 或 y 是 NaN 时为 `None`（跳过）。
    #[inline]
    pub fn at(&self, r: usize) -> Option<(f64, f64)> {
        let (xs, ys) = (self.xs, self.ys);
        if xs[r].is_nan() || ys[r].is_nan() {
            return None;
        }
        let mid = |a: f64, b: Option<&[f64]>| match b.map(|v| v[r]) {
            Some(b) if b.is_finite() => (a + b) / 2.0,
            _ => a,
        };
        let shift = |v: Option<&[f64]>| match v.map(|v| v[r]) {
            Some(d) if d.is_finite() => d,
            _ => 0.0,
        };
        let (x0, y0) = (mid(xs[r], self.x1s), mid(ys[r], self.y1s));
        let x = match self.series {
            Some(s) => x0 + s[r] * self.bw + self.series_bw * self.bw / 2.0,
            None => x0 + self.x_half,
        };
        Some((x + shift(self.dxs), y0 + self.y_half + shift(self.dys)))
    }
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
        let mut width = group_width * ratio;
        // 分组子柱（series 带比例尺，没有 dodgeX 时带 G2 默认 0.1 内边距）：整格对齐后内边距
        // 至少一格，组内步长只有两三格时子柱被挤成 1 格宽、中间空一格（bar-multi-measure）。
        // 子柱之间本来就靠颜色区分：这时让子柱占满整个步长（整格），组内不留缝。
        let axis_cells = if ctx.kind.transposed {
            ctx.coord.height
        } else {
            ctx.coord.width
        };
        let flex = ctx.scale("x").is_some_and(|s| s.flex_bands().is_some());
        let widened = series
            .filter(|_| !flex && !ctx.pixel)
            .and_then(|_| ctx.scale("series"))
            .and_then(|s| {
                let step_cells = (s.step() * group_width * axis_cells * 1e6).round() / 1e6;
                let bw_cells = width * axis_cells;
                (!ctx.kind.polar && bw_cells < 2.0 - 1e-9 && step_cells.floor() > bw_cells + 1e-9)
                    .then(|| step_cells.floor() / axis_cells)
            });
        let old_width = width;
        if let Some(w) = widened {
            width = w;
        }

        // size 通道（G2：像素宽度 / 坐标系宽度）：横向约 8px 一格、纵向约 16px 一行，换算成归一化宽度。
        let sizes = ctx.v("size");
        let size_scale = if ctx.pixel {
            // 像素后端：size 就是 px，除以带方向上的绘图区长度。
            let len = if ctx.kind.transposed && !ctx.kind.polar {
                ctx.coord.height
            } else {
                ctx.coord.width
            };
            1.0 / len.max(1.0)
        } else if let (true, [w, _]) = (ctx.kind.polar, ctx.state.opts.get("_chartSize").arr())
            && let Some(w) = w.num().filter(|w| *w > 0.0)
        {
            // 极坐标：G2 按坐标系的 px 宽度归一化（apple-activity：244px 的画布里 52px 的环），
            // 和 text 的 px 一样按 G2 画布尺寸折算；按 8px 一格算环只有一半粗、环间空出大缝。
            1.0 / w
        } else {
            let len = if ctx.kind.polar {
                ctx.coord.width
            } else if ctx.kind.transposed {
                ctx.coord.height * 16.0 / 8.0
            } else {
                ctx.coord.width
            };
            1.0 / (8.0 * len.max(1.0))
        };
        let start = out.len();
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
            // flexX：每个类别的带宽不同（马赛克图）。
            let (group_width, width, old_width) = if flex {
                let g = ctx.bandwidth_at("x", x);
                (g, g * ratio, g * ratio)
            } else {
                (group_width, width, old_width)
            };
            let offset =
                series.map_or(0.0, |s| if s[r].is_nan() { 0.0 } else { s[r] }) * group_width;
            let mut x0 = x + offset;
            if widened.is_some() {
                // 按原来的子柱中心放加宽后的子柱，起点落在整格上。
                let center = (x0 + old_width / 2.0) * axis_cells;
                x0 = (center - width * axis_cells / 2.0 + 0.5 + 1e-7).floor() / axis_cells;
            }
            let (x1, x2) = match sizes.map(|v| v[r]).filter(|v| v.is_finite()) {
                Some(px) => {
                    let (mid, half) = (x0 + width / 2.0, px * size_scale / 2.0);
                    (mid - half, mid + half)
                }
                None => (x0, x0 + width),
            };
            out.push(Geom {
                index: i,
                points: vec![(x1, y), (x2, y), (x2, y1), (x1, y1)],
                series: Vec::new(),
                z: Vec::new(),
            });
        }
        if !ctx.kind.polar {
            funnel_points(ctx, &mut out[start..]);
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

    fn fit(&self, elements: &mut [Element], coord: &Coordinate, kind: CoordKind, fixed: bool) {
        if elements.is_empty() || elements.iter().any(|e| e.norm.len() < 4) {
            return;
        }
        if !kind.polar {
            min_floating_thickness(elements, coord, kind);
            return;
        }
        // 极坐标的扇形 / 径向条：多数图元在带方向上不到一格厚（细径向条）时本来就是一条线，
        // 用盲文画成连续的细线；块字形会碎成零散的 `▗▖▘▝`。
        if !fixed {
            let mut widths: Vec<f64> = elements
                .iter()
                .map(|e| band_thickness(coord, &e.norm))
                .filter(|w| w.is_finite())
                .collect();
            widths.sort_by(f64::total_cmp);
            if widths.get(widths.len() / 2).is_some_and(|&w| w < 1.0) {
                for el in elements.iter_mut() {
                    el.resolution = Resolution::Braille;
                }
            }
        }
        close_subpixel_gaps(elements, coord, kind.transposed);
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        if el.norm.len() < 4 {
            return;
        }
        ctx.paint(el);
        let hollow = &*el.shape == "hollow";
        if ctx.kind.polar {
            // 径向条（radial）的白色描边是环与环之间的缝：外沿收一个子像素，不画条端的白线。
            // 只有一个环（仪表盘：带比半径的一半还宽）时没有相邻的环，按扇形处理。
            let ring_gap = ctx.kind.transposed
                && !ctx.kind.theta
                && !hollow
                && (el.norm[0].0 - el.norm[2].0).abs() < 0.5
                && super::area_outline(ctx, el) == super::Outline::Gap;
            let norm = if ring_gap {
                ring_with_gap(el, ctx)
            } else {
                el.norm.clone()
            };
            let poly = ctx.coord.map_polygon(&norm);
            if hollow {
                let mut closed = poly.clone();
                closed.push(poly[0]);
                ctx.canvas.polyline(&closed);
            } else {
                ctx.canvas.fill_polygon(&poly);
                sector_spines(el, ctx);
                if !ring_gap {
                    sector_separators(el, ctx);
                }
            }
            return;
        }
        // 漏斗 / 金字塔：几何已在 `funnel_points` 里连成梯形。条带方向一格一级（EighthsH / V），
        // 每行按像素中心取样，梯形就是逐行收窄的阶梯，宽度在 1/8 格精度上变化。
        if matches!(&*el.shape, "funnel" | "pyramid") {
            let poly = ctx.coord.map_polygon(&el.norm);
            ctx.canvas.fill_polygon(&poly);
            return;
        }
        let (a, b) = (ctx.coord.map(el.norm[0]), ctx.coord.map(el.norm[2]));
        let (mut x0, mut x1) = (a.0.min(b.0), a.0.max(b.0));
        let (mut y0, mut y1) = (a.1.min(b.1), a.1.max(b.1));
        // G2 rect 形状的 minWidth / maxWidth（带方向）与 minHeight（数值方向），像素换算成格：
        // 横向约 8px 一格、纵向约 16px 一行。宽度被限制时以带中心为准，高度不足时从基线向外长。
        let px = |key: &str| ctx.style(key).num();
        let (band_px, value_px) = if ctx.kind.transposed {
            (16.0, 8.0)
        } else {
            (8.0, 16.0)
        };
        let (min_w, max_w) = (
            px("minWidth").map_or(0.0, |v| v / band_px),
            px("maxWidth").map_or(f64::INFINITY, |v| v / band_px),
        );
        // 带方向对齐到画布在该方向的子格：通常是整格（EighthsH / EighthsV 在带方向只有 1 级），
        // 动画中跨行移动的条用半格分辨率画，对齐到半格，位置连续滑动。
        let (sub_x, sub_y) = ctx.canvas.resolution().sub();
        let n = f64::from(if ctx.kind.transposed { sub_y } else { sub_x }).max(1.0);
        let clamp_band = |lo: f64, hi: f64| -> (f64, f64) {
            let w = hi - lo;
            let cw = w.clamp(min_w.min(max_w), max_w);
            let (a, b) = if (cw - w).abs() < 1e-12 {
                snap_band(lo * n, hi * n)
            } else {
                snap_centered((lo + hi) / 2.0 * n, cw * n)
            };
            (a / n, b / n)
        };
        // 带方向对齐到整格（与坐标轴标签同一规则），至少占一格，
        // 否则带宽不足一格时柱子和标签会错行、或者被相邻柱子覆盖。
        if ctx.kind.transposed {
            (y0, y1) = clamp_band(y0, y1);
        } else {
            (x0, x1) = clamp_band(x0, x1);
        }
        if let Some(min_h) = px("minHeight").map(|v| v / value_px) {
            if ctx.kind.transposed && x1 - x0 < min_h {
                x1 = x0 + min_h;
            } else if !ctx.kind.transposed && y1 - y0 < min_h {
                y0 = y1 - min_h;
            }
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

/// 悬空的区间（两端都不在绘图区边上，也不与同一带里的别的图元共用一端：K 线实体、区间条）
/// 不到两个子像素厚时按像素中心取样会整个消失；以中点为准补到两个子像素（EighthsV 里四分之一
/// 行）。贴着基线的柱子、堆叠的段（与相邻段共用边，补了会把整根柱子撑高）不补。
fn min_floating_thickness(elements: &mut [Element], coord: &Coordinate, kind: CoordKind) {
    let len = if kind.transposed {
        coord.width
    } else {
        coord.height
    };
    if len <= 0.0 {
        return;
    }
    let span = |e: &Element| {
        let (a, b) = (e.norm[0].1, e.norm[2].1);
        (a.min(b), a.max(b))
    };
    let band = |e: &Element| {
        let (a, b) = (e.norm[0].0, e.norm[2].0);
        (a.min(b), a.max(b))
    };
    let spans: Vec<((f64, f64), (f64, f64))> =
        elements.iter().map(|e| (span(e), band(e))).collect();
    for (k, e) in elements.iter_mut().enumerate() {
        let ((lo, hi), (b0, b1)) = spans[k];
        if lo <= 1e-6 || hi >= 1.0 - 1e-6 || hi - lo <= 1e-12 {
            continue;
        }
        let (sx, sy) = e.resolution.sub();
        let sub = f64::from(if kind.transposed { sx } else { sy });
        let min = 2.0 / sub / len;
        if hi - lo >= min {
            continue;
        }
        let touches = spans.iter().enumerate().any(|(j, &((l, h), (c0, c1)))| {
            j != k
                && c0 < b1 - 1e-9
                && c1 > b0 + 1e-9
                && [l, h]
                    .iter()
                    .any(|v| (v - lo).abs() < 1e-9 || (v - hi).abs() < 1e-9)
        });
        if touches {
            continue;
        }
        let mid = (lo + hi) / 2.0;
        let (nlo, nhi) = (mid - min / 2.0, mid + min / 2.0);
        for p in &mut e.norm {
            p.1 = if (p.1 - lo).abs() < 1e-12 { nlo } else { nhi };
        }
    }
}

/// G2 `shape: 'funnel' | 'pyramid'`（shape/interval/funnel.ts、pyramid.ts）：每个条的远端
/// （x1 那一侧）接到下一个条近端的数值范围，连成梯形；pyramid 的最后一个收成一点。
/// `style.reverse` 反过来用上一个条。按数据顺序（G2 `point2d[index ± 1]`），在归一化空间里做，
/// 转置只是换轴，所以与 G2 按屏幕坐标调整等价。
fn funnel_points(ctx: &GeomCtx<'_>, geoms: &mut [Geom]) {
    let st = ctx.state;
    let shape = st
        .channel("shape")
        .filter(|c| c.constant && !c.column.is_empty())
        .map(|c| c.column.get(0).to_key().to_string())
        .or_else(|| st.opts.at("style").get("shape").str().map(str::to_string))
        .or_else(|| st.opts.get("shape").str().map(str::to_string));
    let pyramid = match shape.as_deref() {
        Some("funnel") => false,
        Some("pyramid") => true,
        _ => return,
    };
    let reverse = st.opts.at("style").get("reverse").bool() == Some(true);
    let orig: Vec<Vec<(f64, f64)>> = geoms.iter().map(|g| g.points.clone()).collect();
    let n = orig.len();
    for (k, g) in geoms.iter_mut().enumerate() {
        let p = &mut g.points;
        if p.len() != 4 {
            continue;
        }
        if reverse {
            // 近端（p0、p3）接上一个条的远端（p1、p2）。
            match k.checked_sub(1).map(|j| &orig[j]) {
                Some(prev) => {
                    p[0].1 = prev[1].1;
                    p[3].1 = prev[2].1;
                }
                None if pyramid => {
                    let mid = (p[0].1 + p[3].1) / 2.0;
                    p[0].1 = mid;
                    p[3].1 = mid;
                }
                None => {}
            }
        } else {
            match (k + 1 < n).then(|| &orig[k + 1]) {
                Some(next) => {
                    p[1].1 = next[0].1;
                    p[2].1 = next[3].1;
                }
                None if pyramid => {
                    let mid = (p[1].1 + p[2].1) / 2.0;
                    p[1].1 = mid;
                    p[2].1 = mid;
                }
                None => {}
            }
        }
    }
}

/// 径向条外沿收一个子像素（按屏幕上最大的子像素边长算），留出环与环之间的缝；
/// 条不到三个子像素厚时不收（缝会把条吃掉）。
fn ring_with_gap(el: &Element, ctx: &DrawCtx<'_>) -> Vec<(f64, f64)> {
    let n = &el.norm;
    let (sx, sy) = ctx.canvas.sub();
    let px = (1.0 / f64::from(sx)).max(1.0 / f64::from(sy) / ctx.coord.aspect);
    let thickness = band_thickness(ctx.coord, n);
    let ym = (n[0].1 + n[2].1) / 2.0;
    let unit = mapped_length(ctx.coord, (0.0, ym), (1.0, ym));
    if thickness < 3.0 * px || unit <= 1e-9 {
        return n.clone();
    }
    let ((cx, cy), _) = ctx.coord.center();
    let dist = |x: f64| {
        let p = ctx.coord.map((x, ym));
        (p.0 - cx).hypot((p.1 - cy) / ctx.coord.aspect)
    };
    let (x0, x1) = (n[0].0.min(n[2].0), n[0].0.max(n[2].0));
    let d = px / unit;
    let (outer, shrunk) = if dist(x1) >= dist(x0) {
        (x1, x1 - d)
    } else {
        (x0, x0 + d)
    };
    n.iter()
        .map(|&(x, y)| {
            if (x - outer).abs() < 1e-12 {
                (shrunk, y)
            } else {
                (x, y)
            }
        })
        .collect()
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
    let (edges, arcs) = if ctx.kind.transposed {
        ([(n[0], n[1]), (n[2], n[3])], [(n[1], n[2]), (n[3], n[0])])
    } else {
        ([(n[1], n[2]), (n[3], n[0])], [(n[0], n[1]), (n[2], n[3])])
    };
    // 外弧不到两格宽的细扇形（旭日图外圈的叶子）：分隔线比扇形本身还显眼，一圈白色毛刺。
    let arc = arcs
        .iter()
        .map(|&(a, b)| mapped_length(ctx.coord, a, b))
        .fold(0.0, f64::max);
    if arc < 2.0 {
        return;
    }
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

/// 极坐标下一条归一化线段映射后的长度（视觉格：纵向按 `aspect` 换算成列宽）。
fn mapped_length(coord: &Coordinate, a: (f64, f64), b: (f64, f64)) -> f64 {
    let mut pts = Vec::new();
    coord.map_segment(a, b, &mut pts);
    pts.windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot((w[1].1 - w[0].1) / coord.aspect))
        .sum()
}

/// 扇形 / 径向条在带方向（x）上的厚度：取两个数值端里较宽的一端（视觉格）。
fn band_thickness(coord: &Coordinate, n: &[(f64, f64)]) -> f64 {
    mapped_length(coord, n[0], n[1]).max(mapped_length(coord, n[3], n[2]))
}

/// 极坐标下带之间不到一个子像素宽的空隙（带比例尺的 padding）按像素中心取样时只有零星几个像素
/// 露出来，扇形、圆环上满是小洞。这样的空隙要么加宽到一个子像素（两侧有同色图元、加宽后带仍
/// 至少一个子像素厚时：同色的带靠缝区分），要么合上（两侧的图元各向外扩一半：颜色已经能区分，
/// 或者带本身太细）。够宽的空隙保持不变。
///
/// 只有带沿半径方向排列（`radial`，转置）时缝宽处处相同、才加宽；扇形之间的缝越往圆心越窄，
/// 加宽到一个像素也只有外圈连续、里面照样断成虚线，所以只合上。
fn close_subpixel_gaps(elements: &mut [Element], coord: &Coordinate, radial: bool) {
    struct Gap {
        lo: f64,
        hi: f64,
        /// 屏幕上的最大宽度（视觉格）。
        width: f64,
        /// 两侧图元在带方向上最薄的厚度（视觉格）。
        thin: f64,
        left: Vec<Rgb>,
        right: Vec<Rgb>,
    }
    let (sx, sy) = elements[0].resolution.sub();
    // 子像素在视觉格（列宽）里最长的一边：一行约 1 / aspect 列。宽度不小于它的缝在任何方向上
    // 每列 / 每行都能取到一个像素中心。
    let pixel = (1.0 / f64::from(sx)).max(1.0 / coord.aspect / f64::from(sy));
    let band = |e: &Element| {
        let (a, b) = (e.norm[0].0, e.norm[1].0);
        (a.min(b), a.max(b))
    };
    let mut edges: Vec<(f64, f64)> = elements.iter().map(band).collect();
    edges.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    edges.dedup();
    let mut gaps: Vec<Gap> = edges
        .windows(2)
        .filter(|w| w[1].0 > w[0].1 + 1e-12)
        .map(|w| Gap {
            lo: w[0].1,
            hi: w[1].0,
            width: 0.0,
            thin: f64::INFINITY,
            left: Vec::new(),
            right: Vec::new(),
        })
        .collect();
    if gaps.is_empty() {
        return;
    }
    // 空隙在屏幕上的宽度随半径变化（扇形之间的缝越往外越宽）：取紧挨着它的图元两个数值端里最宽的。
    for el in elements.iter() {
        let (lo, hi) = band(el);
        let thick = band_thickness(coord, &el.norm);
        for g in gaps.iter_mut() {
            let (left, right) = ((g.lo - hi).abs() < 1e-12, (g.hi - lo).abs() < 1e-12);
            if !(left || right) {
                continue;
            }
            for y in [el.norm[0].1, el.norm[2].1] {
                g.width = g.width.max(mapped_length(coord, (g.lo, y), (g.hi, y)));
            }
            g.thin = g.thin.min(thick);
            if left {
                g.left.push(el.color);
            } else {
                g.right.push(el.color);
            }
        }
    }
    // 每个空隙的新边界：(原左边, 原右边, 新左边, 新右边)。
    let moves: Vec<(f64, f64, f64, f64)> = gaps
        .iter()
        .filter(|g| g.width < pixel && g.width > 0.0)
        .map(|g| {
            let mid = (g.lo + g.hi) / 2.0;
            let same_color = g.left.iter().any(|c| g.right.contains(c));
            if radial && same_color && g.thin - (pixel - g.width) >= pixel {
                let half = (g.hi - g.lo) * pixel / g.width / 2.0;
                (g.lo, g.hi, mid - half, mid + half)
            } else {
                (g.lo, g.hi, mid, mid)
            }
        })
        .collect();
    if moves.is_empty() {
        return;
    }
    for el in elements.iter_mut() {
        let (lo, hi) = band(el);
        let (mut new_lo, mut new_hi) = (lo, hi);
        for &(g_lo, g_hi, to_lo, to_hi) in &moves {
            if (g_lo - hi).abs() < 1e-12 {
                new_hi = to_lo;
            }
            if (g_hi - lo).abs() < 1e-12 {
                new_lo = to_hi;
            }
        }
        if new_lo == lo && new_hi == hi {
            continue;
        }
        for p in el.norm.iter_mut() {
            if (p.0 - lo).abs() < 1e-12 {
                p.0 = new_lo;
            } else if (p.0 - hi).abs() < 1e-12 {
                p.0 = new_hi;
            }
        }
        el.points = el.norm.iter().map(|&p| coord.map(p)).collect();
        el.bbox = el
            .points
            .iter()
            .filter(|p| p.0.is_finite() && p.1.is_finite())
            .fold(
                (
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ),
                |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)),
            );
    }
}

/// 很细的扇形 / 径向条补中线：按像素中心填充时，不到两个子像素宽的部分只能取到零散的像素
/// （碎成 `▗▖▘▝`）。在细的那一段沿中线以填充颜料画一条线，保证形状连续；粗的部分不画，
/// 免得线端探出扇形边缘。
fn sector_spines(el: &Element, ctx: &mut DrawCtx<'_>) {
    let n = &el.norm;
    let (sx, sy) = ctx.canvas.sub();
    let (sx, sy) = (f64::from(sx), f64::from(sy));
    let coord = ctx.coord;
    // 映射后长度（子像素）。
    let px_len = |a: (f64, f64), b: (f64, f64)| -> f64 {
        let mut pts = Vec::new();
        coord.map_segment(a, b, &mut pts);
        pts.windows(2)
            .map(|w| ((w[1].0 - w[0].0) * sx).hypot((w[1].1 - w[0].1) * sy))
            .sum()
    };
    const THIN: f64 = 2.0;
    let lerp =
        |a: (f64, f64), b: (f64, f64), t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    // 两个方向：沿数值方向的中线（跨带方向细），沿带方向的中线（跨数值方向细）。
    // 每条中线只画厚度小于 THIN 的那一段（厚度沿中线线性变化：极坐标下与半径成正比）。
    let spines = [
        // 中线从数值起点到终点，两端的厚度是两条带方向边的长度。
        (
            lerp(n[0], n[1], 0.5),
            lerp(n[3], n[2], 0.5),
            px_len(n[0], n[1]),
            px_len(n[3], n[2]),
        ),
        // 中线从带的一边到另一边，两端的厚度是两条数值方向边的长度。
        (
            lerp(n[0], n[3], 0.5),
            lerp(n[1], n[2], 0.5),
            px_len(n[0], n[3]),
            px_len(n[1], n[2]),
        ),
    ];
    let mut path = Vec::new();
    for (a, b, wa, wb) in spines {
        if wa >= THIN && wb >= THIN {
            continue;
        }
        let (mut t0, mut t1) = if wa < THIN && wb < THIN {
            (0.0, 1.0)
        } else {
            let t = (THIN - wa) / (wb - wa);
            if wa < THIN { (0.0, t) } else { (t, 1.0) }
        };
        // 收成一点的一端（扇形的尖、圆心）是相邻扇形共用的像素，中线不画到那里，
        // 否则最后画的扇形在圆心染上一个杂色像素。
        let len = px_len(a, b);
        if len > 0.0 {
            let tip = 1.0 / len;
            if wa < 0.5 {
                t0 = t0.max(tip);
            }
            if wb < 0.5 {
                t1 = t1.min(1.0 - tip);
            }
        }
        if t1 <= t0 {
            continue;
        }
        path.clear();
        coord.map_segment(lerp(a, b, t0), lerp(a, b, t1), &mut path);
        ctx.canvas.fill_polyline(&path);
    }
}

/// 把带区间 `[a, b)`（格）对齐到整格：两条边各自取整（x.5 进位，带容差吸收浮点误差），至少一格。
///
/// 带比例尺已经对齐整格时（`Scale::snap_to_cells`）输入本来就是整数，这里不改变；
/// 无内边距、步长不是整数的带（热力格、直方图）按边取整，相邻带共用同一条边，不重叠也不留缝。
/// 坐标轴标签在带中心所在格，总落在这个区间里。
pub fn snap_band(a: f64, b: f64) -> (f64, f64) {
    let (lo, hi) = (a.min(b), a.max(b));
    let start = cell_edge(lo);
    (start, cell_edge(hi).max(start + 1.0))
}

/// 以 `center` 为中心放一个 `width` 格宽的带：宽度取整（至少一格），起点按中心取整。
/// 中心相同小数部分的带（同一带比例尺）宽度、对齐方式一致。
pub fn snap_centered(center: f64, width: f64) -> (f64, f64) {
    let cells = (width + 1e-9).round().max(1.0);
    let start = cell_edge(center - cells / 2.0);
    (start, start + cells)
}

/// 格边界取整：`round`，但 x.5 附近的浮点误差统一进位，共用的边两侧算出同一个整数。
pub fn cell_edge(x: f64) -> f64 {
    (x + 0.5 + 1e-7).floor()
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
    if ctx.kind.polar {
        return points.iter().map(|&p| ctx.coord.map(p)).collect();
    }
    points
        .iter()
        .map(|&p| onto_plot(ctx.coord, ctx.coord.map(p)))
        .collect()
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
        // 像素后端按物理像素列（每列首 / 末 / 最小 / 最大；坐标宽 × pixel_ratio）。
        let columns = if ctx.pixel {
            ctx.pixel_columns()
        } else {
            (ctx.coord.width.max(1.0) * 2.0) as usize
        };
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
                z: Vec::new(),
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
        let segs = segments(&el.norm);
        // G2 `style.connect`：用 connectStroke（默认同色）把缺失值两侧的段连起来，
        // `connectLineDash` 时画成虚线。渐变线、trail 同样连接，所以先画。
        if ctx.style("connect").bool() == Some(true) && segs.len() > 1 {
            if let Some(c) = ctx.style("connectStroke").str().and_then(Rgb::parse) {
                ctx.canvas
                    .set_paint(Paint::opaque(c, ctx.priority, el.id).with_opacity(ctx.opacity));
            }
            let dashed = !ctx.style("connectLineDash").arr().is_empty();
            for w in segs.windows(2) {
                let (Some(&a), Some(&b)) = (w[0].last(), w[1].first()) else {
                    continue;
                };
                let path = map_path(ctx, &[a, b]);
                if dashed {
                    dashed_polyline(ctx.canvas, &path);
                } else {
                    ctx.canvas.polyline(&path);
                }
            }
            ctx.paint(el);
        }
        // 渐变（`style.gradient`）：逐段换颜色；交互状态改了颜色（变暗、高亮）时用统一颜色。
        if el.point_colors.len() == el.norm.len() && ctx.fill == el.color {
            draw_gradient_line(el, ctx, close, width);
            return;
        }
        if &*el.shape == "trail" && el.point_sizes.len() == el.norm.len() && !ctx.kind.polar {
            draw_trail(el, ctx);
            return;
        }
        // `lineDash`：按格隔一格画（见 `dashed_polyline`）。
        let dashed = ctx
            .style("lineDash")
            .arr()
            .iter()
            .any(|v| v.num() > Some(0.0));
        for mut seg in segs {
            if close && seg.len() > 2 && seg.len() == el.norm.len() {
                seg.push(closing_point(ctx, seg[0]));
            }
            let path = map_path(ctx, &curve(&seg, &el.shape));
            let stroke = |canvas: &mut crate::canvas::Canvas, p: &[(f64, f64)]| {
                if dashed {
                    dashed_polyline(canvas, p);
                } else {
                    canvas.polyline(p);
                }
            };
            stroke(ctx.canvas, &path);
            if width >= 2.0 {
                // 加粗：向下偏移一个子像素再画一遍。
                let (_, sy) = ctx.canvas.sub();
                let dy = 1.0 / f64::from(sy);
                let shifted: Vec<(f64, f64)> = path.iter().map(|&(x, y)| (x, y + dy)).collect();
                stroke(ctx.canvas, &shifted);
            }
        }
    }
}

/// 虚线（`lineDash` 一类选项）：终端里不按 px 复现划线长度，按格隔一格画一格
/// （大体横向的线按列、大体纵向的线按行），空出的格子是整格空白，读得出是虚线。
fn dashed_polyline(canvas: &mut crate::canvas::Canvas, points: &[(f64, f64)]) {
    for w in points.windows(2) {
        let ((ax, ay), (bx, by)) = (w[0], w[1]);
        if !(ax.is_finite() && ay.is_finite() && bx.is_finite() && by.is_finite()) {
            continue;
        }
        let horizontal = (bx - ax).abs() >= (by - ay).abs() * 2.0;
        let (a, b) = if horizontal { (ax, bx) } else { (ay, by) };
        if (b - a).abs() < 1e-9 {
            canvas.line(ax, ay, bx, by);
            continue;
        }
        let (lo, hi) = (a.min(b), a.max(b));
        let mut cell = lo.floor();
        while cell < hi {
            if (cell as i64).rem_euclid(2) == 0 {
                let (u0, u1) = (
                    ((cell.max(lo) - a) / (b - a)).clamp(0.0, 1.0),
                    (((cell + 1.0).min(hi) - 1e-6 - a) / (b - a)).clamp(0.0, 1.0),
                );
                canvas.line(
                    ax + (bx - ax) * u0,
                    ay + (by - ay) * u0,
                    ax + (bx - ax) * u1,
                    ay + (by - ay) * u1,
                );
            }
            cell += 1.0;
        }
    }
}

/// G2 trail：线宽随 size 通道变化的折线，画成填充多边形（沿法线两侧各偏移半个线宽）。
/// 线宽是 px：先换算到"方格"单位（横向 8px、纵向 16px 一格）算法线，再换回格坐标。
fn draw_trail(el: &Element, ctx: &mut DrawCtx<'_>) {
    ctx.paint(el);
    // 缺失值（x / y 或 size 不是有限数）把轨迹切成多段，和 line 一样不跨过缺口连接。
    let ok = |i: usize| {
        let p = el.norm[i];
        p.0.is_finite() && p.1.is_finite() && el.point_sizes.get(i).is_none_or(|s| s.is_finite())
    };
    let mut start = 0;
    let n = el.norm.len();
    while start < n {
        while start < n && !ok(start) {
            start += 1;
        }
        let mut end = start;
        while end < n && ok(end) {
            end += 1;
        }
        if end > start {
            draw_trail_run(el, ctx, start..end);
        }
        start = end;
    }
}

fn draw_trail_run(el: &Element, ctx: &mut DrawCtx<'_>, run: std::ops::Range<usize>) {
    let sizes = &el.point_sizes[run.start.min(el.point_sizes.len())..];
    let pts: Vec<(f64, f64)> = el.norm[run].iter().map(|&p| ctx.coord.map(p)).collect();
    let n = pts.len();
    let mut upper = Vec::with_capacity(n);
    let mut lower = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (pts[i.saturating_sub(1)], pts[(i + 1).min(n - 1)]);
        // px 空间里的切线与法线。
        let (tx, ty) = ((b.0 - a.0) * 8.0, (b.1 - a.1) * 16.0);
        let len = tx.hypot(ty);
        let (nx, ny) = if len > 1e-9 {
            (-ty / len, tx / len)
        } else {
            (0.0, 1.0)
        };
        let half = sizes.get(i).copied().unwrap_or(1.0).max(1.0) / 2.0;
        let (ox, oy) = (nx * half / 8.0, ny * half / 16.0);
        let p = pts[i];
        if !(p.0.is_finite() && p.1.is_finite()) {
            continue;
        }
        upper.push((p.0 + ox, p.1 + oy));
        lower.push((p.0 - ox, p.1 - oy));
    }
    let mut poly = upper.clone();
    poly.extend(lower.iter().rev());
    ctx.canvas.fill_polygon(&poly);
    // 很细的部分填充不出像素：再沿中线画一条，保证连续。
    ctx.canvas.polyline(&pts);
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
            // G2 area：preInference 里有 maybeZeroPadding，离散 x 的面积从左边铺到右边。
            pre: vec!["maybeSeries", "maybeZeroY1", "maybeZeroPadding"],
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
        let y1 = |r: u32| y1s.map_or(1.0, |v| v[r as usize]);
        // 像素后端：点数远超像素列时按列 M4 降采样，上下两条边各保留每列的首 / 末 / 最小 / 最大，
        // 外观不变，三角化与绘制的开销与宽度成正比（与折线一致）。字符后端不降采样。
        // 列数是物理像素列（坐标宽 × pixel_ratio）。
        let columns = ctx.pixel_columns();
        for group in ctx.series_groups() {
            let group = if ctx.pixel
                && group.len() > columns * 8
                && ctx.state.opts.at("terminal.sample").bool() != Some(false)
            {
                crate::stat::m4_by(
                    &group,
                    |r| xs[r as usize],
                    |r| [ys[r as usize], y1(r)],
                    columns,
                )
            } else {
                group
            };
            let mut points: Vec<(f64, f64)> = group
                .iter()
                .map(|&r| (x_center(ctx, xs[r as usize]), ys[r as usize]))
                .collect();
            points.extend(
                group
                    .iter()
                    .map(|&r| (x_center(ctx, xs[r as usize]), y1(r))),
            );
            out.push(Geom {
                index: group[0],
                points,
                series: group,
                z: Vec::new(),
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
        // G2 `style.connect`：缺失值两侧的段之间补一块面积。有 `connect*` 样式（connectFill、
        // connectFillOpacity…）时用它画，否则与面积本身同色（等于跳过缺失值连成一块）。
        if ctx.style("connect").bool() == Some(true) {
            let defined: Vec<usize> = (0..n)
                .filter(|&i| !top[i].1.is_nan() && !bottom[i].1.is_nan())
                .collect();
            let fill = ctx
                .style("connectFill")
                .str()
                .and_then(Rgb::parse)
                .unwrap_or(ctx.fill);
            let opacity = ctx
                .style("connectFillOpacity")
                .num()
                .or_else(|| ctx.style("connectOpacity").num())
                .map_or(ctx.opacity, |o| o.clamp(0.0, 1.0) * ctx.opacity);
            ctx.canvas
                .set_paint(Paint::opaque(fill, ctx.priority, el.id).with_opacity(opacity));
            for w in defined.windows(2) {
                let (i, j) = (w[0], w[1]);
                if j == i + 1 {
                    continue;
                }
                let mut poly = map_path(ctx, &[top[i], top[j]]);
                poly.extend(map_path(ctx, &[bottom[j], bottom[i]]));
                ctx.canvas.fill_polygon(&poly);
            }
            ctx.paint(el);
        }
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
            // G2 point.ts：默认形状是空心圆（hollow），实心要显式写 `shape: 'point'`。
            default_shape: "hollow",
            tooltip: TooltipMode::TwoD,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let Some(pos) = PointPositions::new(ctx) else {
            return;
        };
        for &i in &ctx.state.index {
            let Some(p) = pos.at(i as usize) else {
                continue;
            };
            out.push(Geom {
                index: i,
                points: vec![p],
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn fit(&self, elements: &mut [Element], _coord: &Coordinate, _kind: CoordKind, fixed: bool) {
        // 按形状画的实心大点：盲文的 ⣿ 点之间有缝，比旁边的 `●` 字形还"轻"，大小编码读反了
        // （bin-size 最大的格子最淡）。整个 mark 改用四分块，实心符号是实心的；空心符号保持
        // 盲文的细轮廓。
        let big_filled = |e: &Element| {
            e.size / 8.0 >= 0.9
                && !e.shape.starts_with("hollow")
                && !matches!(
                    &*e.shape,
                    "line" | "tick" | "hyphen" | "dash" | "dot" | "plus" | "cross"
                )
                && e.texture.is_none()
        };
        // 只在大点都不太大（半径 < 2 格）时换：更大的气泡用盲文轮廓更圆，点阵的稀疏也不明显。
        let largest = elements
            .iter()
            .filter(|e| big_filled(e))
            .map(|e| e.size / 8.0)
            .fold(0.0, f64::max);
        if !fixed && largest > 0.0 && largest < 2.0 {
            for e in elements.iter_mut() {
                e.resolution = Resolution::Quadrant;
            }
        }
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let Some(&p) = el.norm.first() else { return };
        let (x, y) = onto_plot(ctx.coord, ctx.coord.map(p));
        if !(x.is_finite() && y.is_finite()) {
            return;
        }
        // 大小：G2 半径单位是 px；横向按约 8px 一格换算，纵向再乘格子宽高比。
        // 半径不足一格时画字形（按半径分大小档），否则按形状画。
        let radius = el.size / 8.0;
        let shape = &*el.shape;
        let (col, row) = (x.floor() as i32, y.floor() as i32);
        // pack 的单位比一格小（[`Element::packed`]）：G2 把图形缩进单位格，这里画成单位格里
        // 一块子像素（四周留一个子像素的缝），每个单位都看得见、互不覆盖。
        if let Some(unit) = el.packed {
            let (sx, sy) = ctx.canvas.sub();
            let (sx, sy) = (f64::from(sx), f64::from(sy));
            let w = ((unit * sx).floor() - 1.0).max(1.0) / sx;
            let h = ((unit * ctx.coord.aspect * sy).floor() - 1.0).max(1.0) / sy;
            let (x0, y0) = (
                ((x - w / 2.0) * sx).round() / sx,
                ((y - h / 2.0) * sy).round() / sy,
            );
            ctx.paint(el);
            ctx.canvas.fill_rect(x0, y0, x0 + w, y0 + h);
            return;
        }
        if radius < 0.9 {
            ctx.glyph(col, row, point_glyph_sized(shape, el.size), el);
            return;
        }
        let (rx, ry) = (radius, radius * ctx.coord.aspect);
        // 线形符号的格范围：至少包含中心所在格。
        let cols = || ((x - rx).round() as i32).min(col)..=((x + rx).round() as i32 - 1).max(col);
        let rows = || ((y - ry).round() as i32).min(row)..=((y + ry).round() as i32 - 1).max(row);
        match shape {
            // 竖线 / 横线 / 加号：用制表符，一格一个，比子像素线清楚，也不会变成圆斑。
            "line" | "tick" => {
                for yy in rows() {
                    ctx.glyph(col, yy, '│', el);
                }
            }
            "hyphen" | "dash" | "dot" => {
                for xx in cols() {
                    ctx.glyph(xx, row, '─', el);
                }
            }
            "plus" => {
                for xx in cols() {
                    ctx.glyph(xx, row, '─', el);
                }
                for yy in rows() {
                    ctx.glyph(col, yy, if yy == row { '┼' } else { '│' }, el);
                }
            }
            _ => {
                ctx.paint(el);
                let hollow = shape.starts_with("hollow");
                match marker_polygon(shape, x, y, rx, ry) {
                    Some(poly) if hollow => {
                        let mut closed = poly.clone();
                        closed.push(poly[0]);
                        ctx.canvas.polyline(&closed);
                    }
                    Some(poly) => {
                        ctx.canvas.fill_polygon(&poly);
                        // 有颜色的描边（point-style 的黄色虚线圈）：填充作底、描边画成一圈点。
                        // 白色描边按 G2 白色页面的"缝"处理，不画。虚线在两三格大的符号上读不出来，画实线。
                        if let super::Outline::Line(paint) = point_outline(ctx, el) {
                            ctx.canvas.set_paint(paint);
                            let mut closed = poly.clone();
                            closed.push(poly[0]);
                            ctx.canvas.polyline(&closed);
                        }
                    }
                    None if shape == "cross" => {
                        ctx.canvas.line(x - rx, y - ry, x + rx, y + ry);
                        ctx.canvas.line(x + rx, y - ry, x - rx, y + ry);
                    }
                    None if hollow => draw_ellipse(ctx, x, y, rx, ry, true),
                    None => match point_outline(ctx, el) {
                        super::Outline::Line(paint) => {
                            ctx.canvas.set_fill(true);
                            draw_ellipse(ctx, x, y, rx, ry, false);
                            ctx.canvas.set_paint(paint);
                            draw_ellipse_outline(ctx, x, y, rx, ry);
                        }
                        _ => draw_ellipse(ctx, x, y, rx, ry, false),
                    },
                }
            }
        }
    }
}

/// 按形状画的实心点的轮廓：`style.stroke`（见 [`super::area_outline`]），或者 G2 point 形状的
/// 描边色就是图元颜色——写了 `lineWidth` 而填充半透明（3D 散点 `fillOpacity: 0.6`）时，
/// 不透明的同色轮廓包着半透明的填充。
fn point_outline(ctx: &DrawCtx<'_>, el: &Element) -> super::Outline {
    match super::area_outline(ctx, el) {
        super::Outline::None
            if ctx.style("stroke").is_null()
                && ctx.style("lineWidth").num().is_some_and(|w| w > 0.0)
                && ctx.opacity < 0.999 =>
        {
            let alpha = ctx.style("strokeOpacity").num().unwrap_or(1.0);
            super::Outline::Line(Paint::opaque(ctx.fill, ctx.priority, el.id).with_opacity(alpha))
        }
        other => other,
    }
}

/// 实心 / 空心椭圆（子像素；`rx`、`ry` 是格坐标下的横纵半径）。
fn draw_ellipse(ctx: &mut DrawCtx<'_>, x: f64, y: f64, rx: f64, ry: f64, hollow: bool) {
    let (sx, sy) = ctx.canvas.sub();
    let (rx, ry) = (rx * f64::from(sx), ry * f64::from(sy));
    let (mut cx, mut cy) = (x * f64::from(sx), y * f64::from(sy));
    // 四分块里一个像素是半格：圆心落在像素中间时，两三格大的圆左右上下不对称（缺一角）。
    // 圆心对齐到像素角，形状对称。
    if (sx, sy) == (2, 2) {
        (cx, cy) = (cx.round(), cy.round());
    }
    let (x0, x1) = ((cx - rx).floor() as i64, (cx + rx).ceil() as i64);
    let (y0, y1) = ((cy - ry).floor() as i64, (cy + ry).ceil() as i64);
    for py in y0..=y1 {
        for px in x0..=x1 {
            let d = ((px as f64 + 0.5 - cx) / rx).powi(2) + ((py as f64 + 0.5 - cy) / ry).powi(2);
            let edge = d <= 1.0 && d >= (1.0 - 2.0 / rx.max(1.0)).powi(2);
            if (hollow && edge) || (!hollow && d <= 1.0) {
                ctx.canvas.plot(px, py);
            }
        }
    }
}

/// 椭圆的一像素轮廓：在椭圆内、且上下左右有一个邻居在椭圆外的子像素。小符号（两三格）里
/// 留出内部的像素，描边画在填充的底色上（point-style：天蓝底、黄色描边点）。
fn draw_ellipse_outline(ctx: &mut DrawCtx<'_>, x: f64, y: f64, rx: f64, ry: f64) {
    let (sx, sy) = ctx.canvas.sub();
    let (rx, ry) = (rx * f64::from(sx), ry * f64::from(sy));
    let (cx, cy) = (x * f64::from(sx), y * f64::from(sy));
    let inside = |px: i64, py: i64| {
        ((px as f64 + 0.5 - cx) / rx).powi(2) + ((py as f64 + 0.5 - cy) / ry).powi(2) <= 1.0
    };
    let (x0, x1) = ((cx - rx).floor() as i64, (cx + rx).ceil() as i64);
    let (y0, y1) = ((cy - ry).floor() as i64, (cy + ry).ceil() as i64);
    for py in y0..=y1 {
        for px in x0..=x1 {
            if inside(px, py)
                && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .any(|(dx, dy)| !inside(px + dx, py + dy))
            {
                ctx.canvas.plot(px, py);
            }
        }
    }
}

/// G2 `utils/marker.ts` 的多边形符号（格坐标，`rx`、`ry` 是横纵半径）。圆形与线形返回 `None`。
fn marker_polygon(shape: &str, x: f64, y: f64, rx: f64, ry: f64) -> Option<Vec<(f64, f64)>> {
    let base = shape.strip_prefix("hollow").unwrap_or(shape);
    Some(match base.to_ascii_lowercase().as_str() {
        "square" | "rect" => vec![
            (x - rx, y - ry),
            (x + rx, y - ry),
            (x + rx, y + ry),
            (x - rx, y + ry),
        ],
        "diamond" => {
            let hr = rx * 0.618;
            vec![(x - hr, y), (x, y - ry), (x + hr, y), (x, y + ry)]
        }
        "triangle" => {
            let d = ry * (std::f64::consts::PI / 3.0).sin();
            vec![(x - rx, y + d), (x, y - d), (x + rx, y + d)]
        }
        "triangledown" => {
            let d = ry * (std::f64::consts::PI / 3.0).sin();
            vec![(x - rx, y - d), (x + rx, y - d), (x, y + d)]
        }
        "hexagon" => (0..6)
            .map(|k| {
                let a = std::f64::consts::PI / 3.0 * f64::from(k) + std::f64::consts::PI / 6.0;
                (x + rx * a.cos(), y + ry * a.sin())
            })
            .collect(),
        "bowtie" => vec![
            (x - rx, y + ry),
            (x + rx, y - ry),
            (x + rx, y + ry),
            (x - rx, y - ry),
        ],
        _ => return None,
    })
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
            // G2 text 没有 maybeZeroX / maybeZeroY：缺 x / y 时放在中间，不往共享比例尺里塞 0。
            pre: vec!["maybeTuple", "maybeVisualPosition"],
            post: vec![],
            default_shape: "text",
            tooltip: TooltipMode::None,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        if visual_geometry(ctx, out) {
            return;
        }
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
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    /// 画 text mark（终端）：按对齐、px 偏移放到格上；锚点在文字区里的文字块整块收进文字区，
    /// 不压住坐标轴标签。例：y 轴旁 1977 年的居中文字 "Knuth 开始写 TeX" -> 左端贴着绘图区左边。
    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let (Some(text), Some(&p)) = (el.text.as_deref(), el.norm.first()) else {
            return;
        };
        let (x, y) = ctx.coord.map(p);
        if &*el.shape == "badge" {
            draw_badge(el, ctx, text, (x, y));
            return;
        }
        let (sx, sy) = text_px_scale(ctx.opts, ctx.coord);
        let px = |key: &str| ctx.style(key).num().filter(|v| v.is_finite());
        let wrap = ctx.style("wordWrap").bool() == Some(true);
        // 多行：`\n` 拆行；`wordWrap` 按 `wordWrapWidth`（px，同样按画布比例换算）折行。
        let lines: Vec<String> = text
            .split('\n')
            .flat_map(|line| match px("wordWrapWidth").filter(|_| wrap) {
                Some(w) => wrap_text(line, ((w * sx).round() as usize).max(4)),
                None => vec![line.to_string()],
            })
            .collect();
        let width = lines
            .iter()
            .map(|l| unicode_width::UnicodeWidthStr::width(l.as_str()))
            .max()
            .unwrap_or(0) as f64;
        // 旋转（`style.transform: rotate(…)`、`style.rotate`，度）：接近 ±90° 时竖排，其余按水平写。
        let angle = ctx.style("transform").str().map_or(0.0, |t| {
            crate::shape::parse_transform(t, (0.0, 0.0)).angle()
        }) + ctx.style("rotate").num().unwrap_or(0.0);
        // 终端里文字整格盖住坐标轴标签：锚点在文字区里的文字整块收进文字区（见 `fit_text_block`）。
        let area = ctx.text_area;
        let fit = anchored_in(area, (x, y));
        let single = lines.len() == 1 && !wrap && ctx.style("background").bool() != Some(true);
        if single
            && let crate::shape::TextPlacement::Column { x: cx, y: cy, text } =
                crate::shape::place_text(
                    &lines[0],
                    (
                        x + px("dx").unwrap_or(0.0) * sx,
                        y + px("dy").unwrap_or(0.0) * sy,
                    ),
                    width,
                    ctx.style("textAlign").str().unwrap_or("center"),
                    "middle",
                    0.0,
                    angle,
                )
        {
            let style = Style {
                fg: Some(ctx.color),
                bg: None,
                attrs: ctx.attrs,
            };
            // 竖排：一行一个字，列宽取最宽的字。
            let (cx, cy) = if fit {
                let cols = text
                    .chars()
                    .filter_map(unicode_width::UnicodeWidthChar::width)
                    .max()
                    .unwrap_or(1);
                let rows = text.chars().count();
                let (cx, cy) = fit_text_block(
                    area,
                    (f64::from(cx), f64::from(cy), cols as f64, rows as f64),
                );
                (cx as i32, cy as i32)
            } else {
                (cx, cy)
            };
            ctx.effects.vertical.push((cx, cy, text, style, el.id));
            return;
        }
        // 大字号（统计卡片、饼图中心的数字）：放大两倍，占 2 × 宽度列、两行；
        // 收进文字区时放不下就按一行写。
        let big = single
            && el.texture.is_none()
            && ctx.style("fontSize").num().unwrap_or(12.0) >= crate::shape::BIG_FONT
            && !(fit && (width * 2.0 > f64::from(area.2) || 2 > area.3));
        let (width, scale) = if big {
            (width * 2.0, 2.0)
        } else {
            (width, 1.0)
        };
        let block = lines.len() as f64 * scale;
        // G2 文字默认 textAlign 是 start；终端默认居中（文字比像素粗，居中更不容易压住旁边的图元），
        // 但折行的段落按 G2 的 start 排（dx 通常按段落左边写）。
        let align = ctx
            .style("textAlign")
            .str()
            .unwrap_or(if wrap { "start" } else { "center" })
            .to_string();
        let align = align.as_str();
        let (dx, dy) = (px("dx").unwrap_or(0.0), px("dy").unwrap_or(0.0));
        let left = offset_round(
            match align {
                "start" | "left" => x,
                "end" | "right" => x - width,
                _ => x - width / 2.0,
            },
            dx,
            sx,
        );
        let baseline = ctx.style("textBaseline").str().unwrap_or("middle");
        let top = offset_round(
            match baseline {
                "top" | "hanging" => y,
                "bottom" | "alphabetic" => y - block,
                _ => y - block / 2.0,
            },
            dy,
            sy,
        );
        let (left, top) = if fit {
            fit_text_block(area, (left, top, width, block))
        } else {
            (left, top)
        };
        // G2 `connector`：从文字块边上连到数据点；`startMarker` 在文字一端、`endMarker` 在数据点。
        if ctx.style("connector").bool() == Some(true) {
            draw_text_connector(el, ctx, (x, y), (left, top, width, block));
        }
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
        for (k, line) in lines.iter().enumerate() {
            // 有背景时每行补齐到块宽，背景是一整块。
            let line = if bg.is_some() {
                format!(
                    "{line}{}",
                    " ".repeat(
                        width as usize - unicode_width::UnicodeWidthStr::width(line.as_str())
                    )
                )
            } else {
                line.clone()
            };
            let lw = unicode_width::UnicodeWidthStr::width(line.as_str()) as f64;
            let lx = match align {
                "start" | "left" => left,
                "end" | "right" => left + width - lw,
                _ => left + ((width - lw) / 2.0).floor(),
            };
            // 收进文字区仍放不下（比文字区宽 / 高）：超出的行不画，超出的列截断加 `…`。
            let row = top as i32 + k as i32;
            let line = match fit.then_some(area) {
                Some((_, ay, _, ah)) if row < ay || row >= ay + ah => continue,
                Some((ax, _, aw, _)) if lx + lw > f64::from(ax + aw) => {
                    crate::layout::truncate(&line, ax + aw - lx as i32)
                }
                _ => line,
            };
            match el.texture.as_ref().filter(|_| bg.is_none()) {
                // 渐变文字（G `fill: 'l(270) …'`）：每个字按它在文字块里的位置取色。
                Some(texture) => {
                    let texture = texture.clone();
                    ctx.text_textured(
                        (lx as i32, top as i32 + k as i32),
                        &line,
                        style,
                        el,
                        &texture,
                        (left, top, left + width, top + block),
                    );
                }
                None if big => {
                    ctx.effects
                        .scaled
                        .push((lx as i32, top as i32, line, style, el.id));
                }
                None => ctx.text(lx as i32, top as i32 + k as i32, &line, style, el),
            }
        }
    }
}

/// 锚点（格）是否在文字区 `(x, y, w, h)` 里（含边界：定义域最大值落在绘图区右 / 下边上）。
/// 区外的锚点是故意放在留边里的标注，文字不挪。
/// 例：区 (20, 1, 100, 14)，锚点 (22.5, 4.0) -> true；锚点 (5.0, 4.0) -> false。
fn anchored_in((ax, ay, aw, ah): (i32, i32, i32, i32), (x, y): (f64, f64)) -> bool {
    const EPS: f64 = 1e-6;
    x >= f64::from(ax) - EPS
        && x <= f64::from(ax + aw) + EPS
        && y >= f64::from(ay) - EPS
        && y <= f64::from(ay + ah) + EPS
}

/// 把文字块 `(left, top, w, h)`（格）整块平移进文字区 `(x, y, w, h)`，返回新的左上角：
/// 终端一格只能有一个字，越过绘图区左边 / 下边的文字会和坐标轴标签互相盖掉（G2 里只是叠在一起）。
/// 同 G2 `exceedAdjust`：哪边超出就往回挪多少。比文字区还宽 / 高时只把越过左边 / 上边的
/// 起点挪回区内（不往上顶到别的文字上），尾部多出的部分由调用方裁掉。
/// 例：区 (20, 1, 100, 14)，块 (14, 3, 16, 1) -> (20, 3)；块 (110, 14, 16, 1) -> (104, 14)；
/// 块 (30, 5, 10, 20) -> (30, 5)。
fn fit_text_block(
    (ax, ay, aw, ah): (i32, i32, i32, i32),
    (left, top, w, h): (f64, f64, f64, f64),
) -> (f64, f64) {
    let shift = |lo: f64, len: f64, a0: i32, alen: i32| {
        let (a0, a1) = (f64::from(a0), f64::from(a0 + alen));
        if len > a1 - a0 {
            lo.max(a0)
        } else {
            lo.clamp(a0, a1 - len)
        }
    };
    (shift(left, w, ax, aw), shift(top, h, ay, ah))
}

/// 文字位置 `base`（格）加 px 偏移后取整。几 px 的微调（< 4px）忽略；更大的偏移至少挪动一格
/// ——否则换算成格之后与 `base` 一起四舍五入可能纹丝不动（例如峰值文字 `dy: -15` 仍压在点上）。
fn offset_round(base: f64, px: f64, cells_per_px: f64) -> f64 {
    let at = base.round();
    if !px.is_finite() || px.abs() < 4.0 {
        return at;
    }
    let moved = (base + px * cells_per_px).round();
    if moved == at { at + px.signum() } else { moved }
}

/// style.x / style.y（G2 visualMark）：绘图区内的像素或百分比，不经过比例尺和坐标变换；只画一个。
/// 返回是否按这种方式定位。
pub(crate) fn visual_geometry(ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) -> bool {
    let visual = ctx.state.opts.get("_visual");
    if visual.is_null() {
        return false;
    }
    let c = ctx.coord;
    // 像素后端（eguichart）里坐标单位就是 px；终端按图表尺寸把 px 换算成格。
    let (sx, sy) = if ctx.pixel {
        (1.0, 1.0)
    } else {
        text_px_scale(&ctx.state.opts, c)
    };
    let along = |o: &Opt, len: f64, cells_per_px: f64| match o {
        Opt::Str(s) => s.strip_suffix('%').map_or_else(
            || s.trim().parse::<f64>().map_or(0.0, |px| px * cells_per_px),
            |p| p.trim().parse::<f64>().map_or(0.0, |p| p / 100.0 * len),
        ),
        o => o.num().map_or(0.0, |px| px * cells_per_px),
    };
    let cell = (
        c.x + along(visual.get("x"), c.width, sx),
        c.y + along(visual.get("y"), c.height, sy),
    );
    if let Some(&i) = ctx.state.index.first() {
        out.push(Geom {
            index: i,
            points: vec![c.invert(cell)],
            series: Vec::new(),
            z: Vec::new(),
        });
    }
    true
}

/// G2 text 的 `badge` 形状：气球形标记（`marker*` 样式）尖端指着数据点，文字在气球里。
/// 终端里画成"上两行是带底色的文字块（左右各留一格），上一行是指向数据点的 `▼`"，
/// 不压住数据点本身。底色取 `markerFill`（`markerFillOpacity` 与背景混合），文字色取
/// `style.fill`，没有时按底色亮度选黑 / 白。文字块横向收进文字区。
/// 例：数据点在 (30.5, 8.2)、文字 "max" -> 第 6 行 " max " 从第 28 列起，第 7 行第 30 列 `▼`。
fn draw_badge(el: &Element, ctx: &mut DrawCtx<'_>, text: &str, (x, y): (f64, f64)) {
    let base = ctx
        .style("markerFill")
        .str()
        .and_then(Rgb::parse)
        .unwrap_or(ctx.color);
    let alpha = ctx.style("markerFillOpacity").num().unwrap_or(1.0) * ctx.opacity;
    let fill = ctx.theme.apply_opacity(base, alpha).0;
    let fg = ctx
        .style("fill")
        .str()
        .and_then(Rgb::parse)
        .filter(|c| c.contrast(fill) >= 2.0)
        .unwrap_or(if fill.luminance() > 0.5 {
            Rgb(0, 0, 0)
        } else {
            Rgb(255, 255, 255)
        });
    let label = format!(" {} ", text.replace('\n', " "));
    let w = unicode_width::UnicodeWidthStr::width(label.as_str()) as i32;
    let (col, row) = (x.floor() as i32, y.floor() as i32);
    let left = col - (w - 1) / 2;
    // 文字块横向收进文字区（不压 y 轴标签）；`▼` 仍指着数据点。
    let left = if anchored_in(ctx.text_area, (x, y)) {
        fit_text_block(ctx.text_area, (f64::from(left), 0.0, f64::from(w), 0.0)).0 as i32
    } else {
        left
    };
    let style = Style {
        fg: Some(fg),
        bg: Some(fill),
        attrs: ctx.attrs,
    };
    ctx.text(left, row - 2, &label, style, el);
    let tip = Style {
        fg: Some(fill),
        bg: None,
        attrs: ctx.attrs,
    };
    ctx.text(col, row - 1, "▼", tip, el);
}

/// text mark 的 px → 格：按 G2 画布尺寸（prepare 写进 `_chartSize`，默认 640×480）
/// 换算成绘图区的比例；没有尺寸信息时按 8px 一格宽、16px 一行。
pub(crate) fn text_px_scale(opts: &Opt, coord: &Coordinate) -> (f64, f64) {
    match opts.get("_chartSize").arr() {
        [w, h] => match (w.num(), h.num()) {
            (Some(w), Some(h)) if w > 0.0 && h > 0.0 => (coord.width / w, coord.height / h),
            _ => (1.0 / 8.0, 1.0 / 16.0),
        },
        _ => (1.0 / 8.0, 1.0 / 16.0),
    }
}

/// 按显示宽度折行（G2 `wordWrap`）：在空格处断开，宽字符（中文）之间可以断开，
/// 比一行还长的词硬断。
pub(crate) fn wrap_text(text: &str, max: usize) -> Vec<String> {
    use unicode_width::UnicodeWidthChar;
    let max = max.max(1);
    // 词：连续的窄字符；每个宽字符单独成词；空格是分隔。
    let mut words: Vec<(String, bool)> = Vec::new(); // (词, 前面有空格)
    let mut space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            space = true;
            continue;
        }
        let wide = ch.width().unwrap_or(0) > 1;
        match words.last_mut() {
            Some((w, _))
                if !space
                    && !wide
                    && !w.chars().last().is_some_and(|c| c.width().unwrap_or(0) > 1) =>
            {
                w.push(ch);
            }
            _ => words.push((ch.to_string(), space)),
        }
        space = false;
    }
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;
    for (word, spaced) in words {
        let ww = unicode_width::UnicodeWidthStr::width(word.as_str());
        let gap = usize::from(spaced && !cur.is_empty());
        if cur_w + gap + ww <= max {
            if gap == 1 {
                cur.push(' ');
            }
            cur.push_str(&word);
            cur_w += gap + ww;
            continue;
        }
        if !cur.is_empty() {
            lines.push(std::mem::take(&mut cur));
            cur_w = 0;
        }
        // 比一行还长：硬断。
        for ch in word.chars() {
            let cw = ch.width().unwrap_or(0);
            if cur_w + cw > max && !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                cur_w = 0;
            }
            cur.push(ch);
            cur_w += cw;
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

/// G2 text 的 `connector`：从文字块（`left, top, 宽, 行数`，格）边上离数据点最近的地方
/// 连一条线到数据点 `anchor`；`startMarker` 画在文字一端、`endMarker` 画在数据点上。
fn draw_text_connector(
    el: &Element,
    ctx: &mut DrawCtx<'_>,
    anchor: (f64, f64),
    (left, top, w, h): (f64, f64, f64, f64),
) {
    let (ax, ay) = anchor;
    let from = (ax.clamp(left, left + w), ay.clamp(top, top + h));
    let (vx, vy) = (ax - from.0, (ay - from.1) * 2.0);
    let len = vx.hypot(vy);
    if len < 1.0 {
        return;
    }
    let color = ctx
        .style("connectorStroke")
        .str()
        .and_then(Rgb::parse)
        .unwrap_or(ctx.fill);
    let opacity = ctx.style("connectorStrokeOpacity").num().unwrap_or(1.0) * ctx.opacity;
    ctx.canvas
        .set_paint(Paint::opaque(color, ctx.priority, el.id).with_opacity(opacity));
    // 起点挪出文字块半格，线不压到文字上。
    let (ux, uy) = (vx / len, vy / len / 2.0);
    let start = (from.0 + ux * 0.6, from.1 + uy * 0.6);
    ctx.canvas.line(start.0, start.1, ax, ay);
    let inside_box = |(x, y): (i32, i32)| {
        f64::from(x) >= left
            && f64::from(x) < left + w
            && f64::from(y) >= top
            && f64::from(y) < top + h
    };
    if ctx.style("startMarker").bool() == Some(true) {
        let cell = (start.0.floor() as i32, start.1.floor() as i32);
        if !inside_box(cell) {
            ctx.glyph(cell.0, cell.1, '•', el);
        }
    }
    if ctx.style("endMarker").bool() == Some(true) {
        ctx.glyph(ax.floor() as i32, ay.floor() as i32, '•', el);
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
                z: Vec::new(),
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
                RectKind::RangeX => vec!["maybeDefaultX"],
                RectKind::RangeY => vec!["maybeDefaultY"],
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
                z: Vec::new(),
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
            // 与 interval 的扇形一样：描边画成径向分隔线（旭日图同一祖先的兄弟节点同色）。
            sector_separators(el, ctx);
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
        // G2 直方图常用的 `style.stroke`（通常是白色）在相邻矩形之间画出"缝"。终端里
        // 一格只有一个前景色，描边画不出来：沿相邻方向（竖条的右边、横条的下边）收一个
        // 子像素留缝，矩形不足 3 个子像素宽时不收（缝会吃掉矩形本身）。
        if self.kind == RectKind::Rect
            && &*el.shape != "hollow"
            && ctx.style("stroke").str().is_some()
            && ctx.style("lineWidth").num().is_none_or(|w| w > 0.0)
        {
            let (sx, sy) = ctx.canvas.sub();
            if ctx.kind.transposed {
                let px = 1.0 / f64::from(sy);
                if y1 - y0 >= 3.0 * px {
                    y1 -= px;
                }
            } else {
                let px = 1.0 / f64::from(sx);
                if x1 - x0 >= 3.0 * px {
                    x1 -= px;
                }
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

#[cfg(test)]
#[path = "basic_test.rs"]
mod tests;
