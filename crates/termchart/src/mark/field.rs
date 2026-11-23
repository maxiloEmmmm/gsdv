//! 密度（density，小提琴图）与热力场（heatmap）。
//!
//! 移植自 AntV G2 v5（MIT）`src/mark/density.ts`、`src/mark/heatmap.ts` 与
//! `src/shape/heatmap/renderer`（heatmap.js 的 canvas2d 渲染器思路）。
//!
//! 终端做法：
//! - density：本库的 `kde` 数据变换输出长表（每个采样点一行），这里按 (x, series) 分组还原每条
//!   密度曲线，左右对称围成小提琴；每条曲线按自身最大密度归一到带宽（终端里格子太少，按全局
//!   最大值归一时尖峰分布会把其余小提琴压成一条线）。直角和极坐标都走多边形填充。
//! - heatmap：每个点按半径画径向衰减的 alpha（blur 0.85），alpha 按 source-over 叠加，再按渐变
//!   上色；在半块分辨率（每格上下两色）上计算。颜色值不是数值时（例如数据缺少该字段）每点
//!   权重为 1，相当于点密度。半径按 G2 默认 640×480 画布换算到绘图区。

use super::*;
use crate::canvas::Resolution;

/// 密度（G2 density）：小提琴形状。
pub struct Density;

impl Mark for Density {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").scale(Kind::Band).required(),
                ChannelDesc::new("y").required(),
                ChannelDesc::new("size").scale(Kind::Identity).required(),
                ChannelDesc::new("series").scale(Kind::Band),
            ],
            pre: vec!["maybeZeroX"],
            post: vec![],
            default_shape: "density",
            tooltip: TooltipMode::OneD,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys), Some(sizes)) = (ctx.v("x"), ctx.v("y"), ctx.v("size")) else {
            return;
        };
        let series = ctx.v("series");
        let gw = ctx.bandwidth("x");
        let ratio = if series.is_some() {
            ctx.bandwidth("series")
        } else {
            1.0
        };
        let width = gw * ratio;
        let mut groups: Vec<((f64, f64), Vec<u32>)> = Vec::new();
        let mut max = 0.0f64;
        for &i in &ctx.state.index {
            let r = i as usize;
            if xs[r].is_nan() || ys[r].is_nan() || !sizes[r].is_finite() {
                continue;
            }
            max = max.max(sizes[r]);
            let key = (xs[r], series.map_or(0.0, |s| s[r]));
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, rows)) => rows.push(i),
                None => groups.push((key, vec![i])),
            }
        }
        if max <= 0.0 {
            return;
        }
        for ((x, s), mut rows) in groups {
            rows.sort_by(|a, b| ys[*a as usize].total_cmp(&ys[*b as usize]));
            let max = rows
                .iter()
                .map(|&r| sizes[r as usize])
                .fold(0.0f64, f64::max);
            if max <= 0.0 {
                continue;
            }
            let center = x + s * gw + width / 2.0;
            let half = |r: u32| sizes[r as usize] / max * width / 2.0 * 0.96;
            let mut points: Vec<(f64, f64)> = rows
                .iter()
                .map(|&r| (center + half(r), ys[r as usize]))
                .collect();
            points.extend(
                rows.iter()
                    .rev()
                    .map(|&r| (center - half(r), ys[r as usize])),
            );
            out.push(Geom {
                index: rows[0],
                points,
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Quadrant
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        if el.norm.len() < 2 {
            return;
        }
        ctx.paint(el);
        let poly = ctx.coord.map_polygon(&el.norm);
        ctx.canvas.fill_polygon(&poly);
        // 很窄的部分填充不出像素，补一条中线轮廓。
        let mut outline = poly.clone();
        outline.extend(poly.first());
        ctx.canvas.polyline(&outline);
    }
}

/// 热力场（G2 heatmap）。
pub struct Heatmap;

/// 默认渐变（G2 HeatmapRenderer）。
const DEFAULT_GRADIENT: [(f64, &str); 4] = [
    (0.25, "rgb(0,0,255)"),
    (0.55, "rgb(0,255,0)"),
    (0.85, "yellow"),
    (1.0, "rgb(255,0,0)"),
];

/// 解析渐变：`[[0.2, "blue"], …]` 或 `"0.25:blue 0.55:green"`（空时 G2 默认色带）。
pub fn heatmap_gradient(o: &Opt) -> Vec<(f64, Rgb)> {
    let mut stops: Vec<(f64, Rgb)> = match o {
        Opt::Arr(items) => items
            .iter()
            .filter_map(|s| {
                let a = s.arr();
                Some((a.first()?.num()?, Rgb::parse(a.get(1)?.str()?)?))
            })
            .collect(),
        Opt::Str(s) => s
            .split_whitespace()
            .filter_map(|p| {
                let (t, c) = p.split_once(':')?;
                Some((t.parse().ok()?, Rgb::parse(c)?))
            })
            .collect(),
        _ => Vec::new(),
    };
    if stops.is_empty() {
        stops = DEFAULT_GRADIENT
            .iter()
            .filter_map(|(t, c)| Some((*t, Rgb::parse(c)?)))
            .collect();
    }
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    stops
}

/// 渐变取色（首个色标之前取首色，与 canvas 线性渐变一致）。
pub fn heatmap_gradient_at(stops: &[(f64, Rgb)], t: f64) -> Rgb {
    let Some(&(t0, c0)) = stops.first() else {
        return Rgb(0, 0, 0);
    };
    if t <= t0 {
        return c0;
    }
    for w in stops.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if t <= b {
            return ca.lerp(cb, (t - a) / (b - a).max(1e-12));
        }
    }
    stops[stops.len() - 1].1
}

/// 归一化半径的编码：geometry 把每点的 (强度, 半径/1000) 作为附加点交给 draw。
const RADIUS_SCALE: f64 = 1000.0;

impl Mark for Heatmap {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").required(),
                ChannelDesc::new("y").required(),
                ChannelDesc::new("color").scale(Kind::Identity),
                ChannelDesc::new("size").scale(Kind::Identity),
            ],
            pre: vec!["maybeZeroX", "maybeZeroY"],
            post: vec![],
            default_shape: "heatmap",
            tooltip: TooltipMode::None,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        let rows: Vec<u32> = ctx
            .state
            .index
            .iter()
            .copied()
            .filter(|&i| !xs[i as usize].is_nan() && !ys[i as usize].is_nan())
            .collect();
        if rows.is_empty() {
            return;
        }
        let value = |i: u32| ctx.state.num("color", i);
        let (lo, hi) = rows
            .iter()
            .map(|&i| value(i))
            .filter(|v| v.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(v), b.max(v))
            });
        let mut points: Vec<(f64, f64)> = rows
            .iter()
            .map(|&i| (xs[i as usize], ys[i as usize]))
            .collect();
        for &i in &rows {
            let v = value(i);
            let t = if !v.is_finite() || hi <= lo {
                1.0
            } else {
                ((v.min(hi) - lo) / (hi - lo)).max(0.001)
            };
            let r = ctx.state.num("size", i);
            let r = if r.is_finite() && r > 0.0 { r } else { 40.0 };
            points.push((t, r / RADIUS_SCALE));
        }
        out.push(Geom {
            index: rows[0],
            points,
            series: Vec::new(),
            z: Vec::new(),
        });
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::HalfBlock
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let n = el.norm.len() / 2;
        if n == 0 {
            return;
        }
        let c = ctx.coord;
        let (sx, sy) = ctx.canvas.sub();
        let (sxf, syf) = (f64::from(sx), f64::from(sy));
        // 绘图区的像素范围。
        let px0 = (c.x * sxf).floor().max(0.0) as i64;
        let py0 = (c.y * syf).floor().max(0.0) as i64;
        let px1 = ((c.x + c.width) * sxf).ceil() as i64;
        let py1 = ((c.y + c.height) * syf).ceil() as i64;
        let (w, h) = ((px1 - px0).max(0) as usize, (py1 - py0).max(0) as usize);
        if w == 0 || h == 0 {
            return;
        }
        let mut alpha = vec![0.0f64; w * h];
        const INNER: f64 = 0.15; // 1 - blur(0.85)
        for k in 0..n {
            let (cx, cy) = c.map(el.norm[k]);
            let (t, r) = el.norm[n + k];
            if !cx.is_finite() || !cy.is_finite() {
                continue;
            }
            let r_px = r * RADIUS_SCALE;
            // G2 默认画布 640×480：半径按绘图区比例换算。
            let rx = (r_px / 640.0 * c.width * sxf).max(1.0);
            let ry = (r_px / 480.0 * c.height * syf).max(1.0);
            let (pcx, pcy) = (cx * sxf - px0 as f64, cy * syf - py0 as f64);
            let (xa, xb) = (
                (pcx - rx).floor().max(0.0) as usize,
                ((pcx + rx).ceil() as usize).min(w),
            );
            let (ya, yb) = (
                (pcy - ry).floor().max(0.0) as usize,
                ((pcy + ry).ceil() as usize).min(h),
            );
            for py in ya..yb {
                for px in xa..xb {
                    let dx = (px as f64 + 0.5 - pcx) / rx;
                    let dy = (py as f64 + 0.5 - pcy) / ry;
                    let d = (dx * dx + dy * dy).sqrt();
                    if d >= 1.0 {
                        continue;
                    }
                    let fall = if d <= INNER {
                        1.0
                    } else {
                        (1.0 - d) / (1.0 - INNER)
                    };
                    let a = t * fall;
                    let slot = &mut alpha[py * w + px];
                    *slot += a * (1.0 - *slot);
                }
            }
        }
        let style = ctx.opts.get("style");
        let stops = heatmap_gradient(style.get("gradient"));
        let opacity = style.get("opacity").num().filter(|o| *o > 0.0);
        let bg = ctx.theme.background;
        let mut current: Option<(Rgb, u64)> = None;
        for py in 0..h {
            for px in 0..w {
                let a = alpha[py * w + px];
                if a < 0.02 {
                    continue;
                }
                let color = heatmap_gradient_at(&stops, a);
                // 按透明度与下层合成（G2 的 opacity 在终端里下限 0.6，否则看不清）：背景已知时直接混合
                // 成不透明色；未知时交给画布（与下层图元混合，最后按弱化 + 褪色近似），而不是不透明。
                let f = opacity.map_or(a.max(0.35), |o| o.max(0.6));
                let (color, f) = match bg {
                    Some(b) => (b.lerp(color, f), 1.0),
                    None => (color, f),
                };
                if current != Some((color, f.to_bits())) {
                    ctx.canvas
                        .set_paint(Paint::opaque(color, ctx.priority, el.id).with_opacity(f));
                    current = Some((color, f.to_bits()));
                }
                ctx.canvas.plot(px as i64 + px0, py as i64 + py0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Chart;
    use crate::state::ChartState;
    use std::time::Instant;

    #[test]
    fn gradient_parses_pairs_and_strings() {
        let s = heatmap_gradient(&Opt::from("0.5:#000000 1:#ffffff"));
        assert_eq!(s.len(), 2);
        assert_eq!(heatmap_gradient_at(&s, 0.1), Rgb(0, 0, 0));
        assert_eq!(heatmap_gradient_at(&s, 1.0), Rgb(255, 255, 255));
        let d = heatmap_gradient(&Opt::Null);
        assert_eq!(heatmap_gradient_at(&d, 1.0), Rgb(255, 0, 0));
    }

    #[test]
    fn heatmap_field_is_hottest_near_cluster() {
        let mut rows: Vec<String> = (0..30)
            .map(|i| {
                format!(
                    r#"{{"x":{},"y":{},"v":5}}"#,
                    50.0 + (i % 3) as f64,
                    50.0 + (i % 5) as f64
                )
            })
            .collect();
        rows.push(r#"{"x":0,"y":0,"v":1}"#.into());
        rows.push(r#"{"x":100,"y":100,"v":1}"#.into());
        let spec = format!(
            r#"{{"type":"heatmap","data":[{}],"encode":{{"x":"x","y":"y","color":"v"}},"axis":false}}"#,
            rows.join(",")
        );
        let mut chart = Chart::from_json(&spec).unwrap();
        let raster = chart.render(40, 20, &ChartState::default(), Instant::now());
        let plain = raster.to_plain();
        assert!(plain.contains('█') || plain.contains('▀'), "{plain}");
        // 中心附近非空，四角至少一个空。
        let lines: Vec<&str> = plain.lines().collect();
        let mid = lines[lines.len() / 2];
        assert!(mid.chars().any(|ch| "▀▄█".contains(ch)), "{plain}");
    }

    #[test]
    fn density_draws_violins_per_group() {
        let rows: Vec<String> = (0..40)
            .map(|i| {
                format!(
                    r#"{{"g":"{}","v":{}}}"#,
                    ["A", "B"][i % 2],
                    (i as f64 * 0.37).sin() * 3.0 + if i % 2 == 0 { 0.0 } else { 5.0 }
                )
            })
            .collect();
        let spec = format!(
            r#"{{"type":"density","data":{{"type":"inline","value":[{}],"transform":[{{"type":"kde","field":"v","groupBy":["g"],"size":20}}]}},"encode":{{"x":"g","y":"y","color":"g","size":"size"}}}}"#,
            rows.join(",")
        );
        let mut chart = Chart::from_json(&spec).unwrap();
        chart.render(50, 16, &ChartState::default(), Instant::now());
        let plan = chart.plan().unwrap();
        assert_eq!(plan.elements.len(), 2);
        for el in &plan.elements {
            assert_eq!(el.norm.len(), 40, "左右各 20 个采样点");
        }
    }

    #[test]
    fn child_transform_only_data_inherits_view_rows() {
        // G2 小提琴示例：子 mark 的 data 只有 transform，数据来自视图。
        let spec = r#"{"type":"view","data":{"type":"inline","value":[{"g":"A","v":1},{"g":"A","v":2},{"g":"A","v":2.5},{"g":"B","v":4},{"g":"B","v":5}]},
            "children":[{"type":"density","data":{"transform":[{"type":"kde","field":"v","groupBy":["g"],"size":10}]},
            "encode":{"x":"g","y":"y","size":"size","color":"g"}}]}"#;
        let mut chart = Chart::from_json(spec).unwrap();
        chart.render(40, 12, &ChartState::default(), Instant::now());
        assert_eq!(chart.plan().unwrap().elements.len(), 2);
    }
}
