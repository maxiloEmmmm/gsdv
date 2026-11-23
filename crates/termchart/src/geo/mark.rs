//! 地理 mark：`geoPath`（要素路径，填充 + 描边）与包装器（让 point / text / link 等 mark 的
//! 经纬度通道经过投影）。对应 G2 `geoView.ts` 里的 `GeoPath`（path mark + `d3.geoPath`）与
//! 自定义 Geo 坐标系。
//!
//! 投影在 prepare 阶段按参考缩放（150，平移 0）算好，存进 mark 选项里的两张表；布局时只做
//! d3 `fitExtent` 那样的线性缩放（终端格子的宽高比计入视觉尺寸），再按子像素网格吸附去重，
//! 所以大量要素也很快，相邻要素共享的边吸附后仍然重合。

use super::projection::Projection;
use crate::canvas::{Paint, Resolution};
use crate::color::Rgb;
use crate::coord::{CoordKind, Coordinate};
use crate::data::{Column, Value};
use crate::mark::{ChannelDesc, DrawCtx, GeomCtx, Mark, MarkProps, TooltipMode};
use crate::model::{Element, Geom};
use crate::opts::Opt;
use std::collections::HashMap;
use std::sync::Arc;

/// 线性 fit：参考投影坐标 → 归一化坐标。
#[derive(Debug, Clone, Copy)]
pub struct Fit {
    k: f64,
    ox: f64,
    oy: f64,
    w: f64,
    h: f64,
}

impl Fit {
    /// 把参考坐标包围盒 `b` 放进绘图区（d3 `fitExtent`，四周各留 0.25 格）。
    pub fn new(b: &[f64], coord: &Coordinate) -> Fit {
        let aspect = coord.aspect.max(0.05);
        let w = coord.width.max(1e-6);
        let h = (coord.height / aspect).max(1e-6);
        let (mx, my) = (0.25f64.min(w / 4.0), (0.25 / aspect).min(h / 4.0));
        let (ew, eh) = (w - 2.0 * mx, h - 2.0 * my);
        let (b0, b1, b2, b3) = match b {
            [a, b, c, d, ..] => (*a, *b, *c, *d),
            _ => (0.0, 0.0, 1.0, 1.0),
        };
        let (bw, bh) = (b2 - b0, b3 - b1);
        let k = match (bw > 1e-12, bh > 1e-12) {
            (true, true) => (ew / bw).min(eh / bh),
            (true, false) => ew / bw,
            (false, true) => eh / bh,
            _ => 1.0,
        };
        Fit {
            k,
            ox: mx + (ew - k * (b0 + b2)) / 2.0,
            oy: my + (eh - k * (b1 + b3)) / 2.0,
            w,
            h,
        }
    }

    /// 参考坐标 → 归一化坐标。
    pub fn norm(&self, x: f64, y: f64) -> (f64, f64) {
        (
            (self.k * x + self.ox) / self.w,
            (self.k * y + self.oy) / self.h,
        )
    }
}

fn num_column<'a>(t: &'a Opt, name: &str) -> &'a [f64] {
    match t {
        Opt::Table(t) => match t.column(name) {
            Some(Column::Num(v)) => v,
            _ => &[],
        },
        _ => &[],
    }
}

/// 路径段的分隔点：x 为 NaN，y 为 1 表示后面一段闭合（多边形的环）。
fn separator(closed: bool) -> (f64, f64) {
    (f64::NAN, if closed { 1.0 } else { 0.0 })
}

/// `geoPath`：每行一个要素。
pub struct GeoPath;

impl Mark for GeoPath {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("color"),
                ChannelDesc::new("opacity"),
                ChannelDesc::new("shape"),
                ChannelDesc::new("key"),
            ],
            pre: vec![],
            post: vec![],
            default_shape: "path",
            tooltip: TooltipMode::None,
            label_position: "inside",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let opts = &ctx.state.opts;
        let geo = opts.get("__geo");
        let bounds: Vec<f64> = geo
            .get("bounds")
            .arr()
            .iter()
            .filter_map(Opt::num)
            .collect();
        let fit = Fit::new(&bounds, ctx.coord);
        let feats = opts.get("__geo_features");
        let (p0, p1) = (num_column(feats, "p0"), num_column(feats, "p1"));
        let parts = opts.get("__geo_parts");
        let (vs, ve, closed) = (
            num_column(parts, "v0"),
            num_column(parts, "v1"),
            num_column(parts, "closed"),
        );
        let verts = opts.get("__geo_verts");
        let (xs, ys) = (num_column(verts, "x"), num_column(verts, "y"));
        let Some(fcol) = ctx.state.data.column("__geo") else {
            return;
        };
        // 吸附到半个盲文点：x 1/4 格、y 1/8 行。
        let su = 0.25 / ctx.coord.width.max(1e-6);
        let sv = 0.125 / ctx.coord.height.max(1e-6);
        for &row in &ctx.state.index {
            let f = fcol.num(row as usize);
            if f.is_nan() {
                continue;
            }
            let f = f as usize;
            let (Some(&a), Some(&b)) = (p0.get(f), p1.get(f)) else {
                continue;
            };
            let mut points = Vec::new();
            for part in a as usize..b as usize {
                let is_closed = closed.get(part).copied().unwrap_or(0.0) != 0.0;
                points.push(separator(is_closed));
                let mut last = (f64::NAN, f64::NAN);
                for v in vs[part] as usize..ve[part] as usize {
                    let (u, w) = fit.norm(xs[v], ys[v]);
                    let p = ((u / su).round() * su, (w / sv).round() * sv);
                    if p != last {
                        points.push(p);
                        last = p;
                    }
                }
            }
            if points.len() > 1 {
                out.push(Geom {
                    index: row,
                    points,
                    series: Vec::new(),
                    z: Vec::new(),
                });
            }
        }
    }

    fn resolution(&self, _kind: CoordKind, shape: &str) -> Resolution {
        if shape == "hollow" {
            Resolution::Braille
        } else {
            Resolution::Quadrant
        }
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let mut parts: Vec<(bool, Vec<(f64, f64)>)> = Vec::new();
        for &p in &el.norm {
            if p.0.is_nan() {
                parts.push((p.1 != 0.0, Vec::new()));
            } else if let Some(last) = parts.last_mut() {
                last.1.push(ctx.coord.map(p));
            }
        }
        let style = ctx.opts.get("style");
        let parse = |key: &str| style.get(key).str().and_then(Rgb::parse);
        let fill_none = style.get("fill").str() == Some("none") || &*el.shape == "hollow";
        let fill = !fill_none && parts.iter().any(|(c, _)| *c);
        // 颜色比例尺的 unknown（G2 `scale.color.unknown`）：没有匹配值的要素。
        let unknown = matches!(el.color_value, Value::Null)
            || matches!(el.color_value, Value::Num(n) if n.is_nan());
        let has_color_channel = ctx.opts.at("encode.color").str().is_some();
        let base = if unknown && has_color_channel {
            ctx.opts
                .at("scale.color.unknown")
                .str()
                .and_then(Rgb::parse)
                .unwrap_or(ctx.fill)
        } else {
            ctx.fill
        };
        let paint = |canvas: &mut crate::canvas::Canvas, color: Rgb, opacity: f64| {
            canvas.set_paint(Paint::opaque(color, ctx.priority, el.id).with_opacity(opacity))
        };
        if fill {
            paint(ctx.canvas, base, el.opacity);
            ctx.canvas.set_fill(true);
            fill_nonzero(ctx.canvas, parts.iter().filter(|(c, _)| *c).map(|(_, p)| p));
        }
        let stroke_opacity = style.get("strokeOpacity").num();
        let line = if fill {
            parse("stroke").filter(|s| *s != base && style.get("lineWidth").num() != Some(0.0))
        } else {
            Some(base)
        };
        if let Some(color) = line {
            // 描边透明度：显式 strokeOpacity，否则无填充时沿用图元透明度。
            let opacity = stroke_opacity.unwrap_or(if fill { 1.0 } else { el.opacity });
            paint(ctx.canvas, color, opacity);
            for (closed, pts) in &parts {
                if pts.len() == 1 {
                    ctx.canvas.polyline(pts);
                    continue;
                }
                ctx.canvas.polyline(pts);
                if *closed && pts.len() > 2 {
                    let (a, b) = (pts[pts.len() - 1], pts[0]);
                    ctx.canvas.line(a.0, a.1, b.0, b.1);
                }
            }
        }
    }
}

/// 多环非零环绕填充（格坐标），按像素中心判定。
fn fill_nonzero<'a>(
    canvas: &mut crate::canvas::Canvas,
    rings: impl Iterator<Item = &'a Vec<(f64, f64)>>,
) {
    let mut edges: Vec<(f64, f64, f64, f64)> = Vec::new();
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for ring in rings {
        let n = ring.len();
        if n < 2 {
            continue;
        }
        for i in 0..n {
            let a = canvas.to_pixel(ring[i].0, ring[i].1);
            let b = canvas.to_pixel(ring[(i + 1) % n].0, ring[(i + 1) % n].1);
            if a.1 == b.1 {
                continue;
            }
            min_y = min_y.min(a.1.min(b.1));
            max_y = max_y.max(a.1.max(b.1));
            edges.push((a.0, a.1, b.0, b.1));
        }
    }
    if edges.is_empty() {
        return;
    }
    let (w, h) = canvas.pixel_size();
    let y0 = min_y.floor().max(0.0) as i64;
    let y1 = (max_y.ceil() as i64).min(i64::from(h));
    let mut xs: Vec<(f64, i32)> = Vec::new();
    for y in y0..y1 {
        let cy = y as f64 + 0.5;
        xs.clear();
        for &(ax, ay, bx, by) in &edges {
            if (ay <= cy && by > cy) || (by <= cy && ay > cy) {
                let x = ax + (cy - ay) / (by - ay) * (bx - ax);
                xs.push((x, if by > ay { 1 } else { -1 }));
            }
        }
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut winding, mut left) = (0, 0.0);
        for &(x, d) in &xs {
            let before = winding;
            winding += d;
            if before == 0 && winding != 0 {
                left = x;
            } else if before != 0 && winding == 0 {
                let start = (left - 0.5).ceil().max(0.0) as i64;
                let end = ((x - 0.5).floor() as i64).min(i64::from(w) - 1);
                for px in start..=end {
                    canvas.plot(px, y);
                }
            }
        }
    }
}

/// 包装器：把 x*/y* 通道的经纬度投影成归一化坐标后交给原 mark 计算几何。
pub struct GeoWrap {
    /// 被包装的 mark。
    pub inner: Arc<dyn Mark>,
}

impl Mark for GeoWrap {
    fn props(&self) -> MarkProps {
        self.inner.props()
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let geo = ctx.state.opts.get("__geo");
        let mut projection = Projection::from_opt(geo.get("coordinate"));
        projection.set_scale(150.0);
        projection.set_translate(0.0, 0.0);
        let bounds: Vec<f64> = geo
            .get("bounds")
            .arr()
            .iter()
            .filter_map(Opt::num)
            .collect();
        let fit = Fit::new(&bounds, ctx.coord);
        let mut values: HashMap<Arc<str>, Vec<f64>> = ctx.values.clone();
        for (name, xs) in ctx.values {
            let Some(suffix) = name.strip_prefix('x') else {
                continue;
            };
            if !suffix.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let ys = ctx
                .values
                .get(format!("y{suffix}").as_str())
                .or_else(|| ctx.values.get("y"));
            let Some(ys) = ys else { continue };
            let mut us = vec![f64::NAN; xs.len()];
            let mut vs = vec![f64::NAN; ys.len()];
            for &r in &ctx.state.index {
                let r = r as usize;
                let (Some(&lon), Some(&lat)) = (xs.get(r), ys.get(r)) else {
                    continue;
                };
                if lon.is_nan() || lat.is_nan() {
                    continue;
                }
                if let Some(p) = projection.project(lon, lat) {
                    let (u, v) = fit.norm(p[0], p[1]);
                    us[r] = u;
                    vs[r] = v;
                }
            }
            values.insert(name.clone(), us);
            values.insert(Arc::from(format!("y{suffix}")), vs);
        }
        let inner_ctx = GeomCtx {
            state: ctx.state,
            values: &values,
            scales: ctx.scales,
            coord: ctx.coord,
            kind: ctx.kind,
            pixel: ctx.pixel,
            pixel_ratio: ctx.pixel_ratio,
        };
        self.inner.geometry(&inner_ctx, out);
    }

    fn resolution(&self, kind: CoordKind, shape: &str) -> Resolution {
        self.inner.resolution(kind, shape)
    }

    fn resolution_with(&self, kind: CoordKind, shape: &str, opts: &Opt) -> Resolution {
        self.inner.resolution_with(kind, shape, opts)
    }

    fn draw(&self, element: &Element, ctx: &mut DrawCtx<'_>) {
        // 地图上的小点（G2 半径 ≤ 1.5px，如机场分布）画成一个子像素，整格字形会盖住底图。
        if matches!(self.inner.props().default_shape, "point" | "hollow")
            && element.size <= 1.5
            && element.norm.len() == 1
        {
            let (x, y) = ctx.coord.map(element.norm[0]);
            ctx.paint(element);
            let (px, py) = ctx.canvas.to_pixel(x, y);
            ctx.canvas.plot(px.floor() as i64, py.floor() as i64);
            return;
        }
        self.inner.draw(element, ctx);
    }
}
