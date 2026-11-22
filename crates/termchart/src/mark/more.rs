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
            pre: vec!["maybeZeroX", "maybeZeroY"],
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

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        ctx.paint(el);
        if ctx.kind.polar {
            let poly = ctx.coord.map_polygon(&el.norm);
            ctx.canvas.fill_polygon(&poly);
            return;
        }
        let (a, b) = (ctx.coord.map(el.norm[0]), ctx.coord.map(el.norm[2]));
        ctx.canvas
            .fill_rect(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
    }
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
        if &*el.shape == "smooth" && path.len() >= 2 {
            path = super::relation::smooth_path(path[0], path[path.len() - 1]);
        }
        ctx.canvas.polyline(&path);
        if &*el.shape == "arrow" {
            arrow_head(
                el,
                ctx,
                path[path.len().saturating_sub(2)],
                path[path.len() - 1],
            );
        }
    }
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
            // 长度按 px 换算成归一化单位（以绘图区宽约 80 格、每格 8px 估算）。
            let len = size.map_or(6.0, |s| s[r]) / 640.0;
            let a = rot.map_or(0.0, |v| v[r]);
            out.push(Geom {
                index: i,
                points: vec![(x, y), (x + len * a.cos(), y - len * a.sin())],
                series: Vec::new(),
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
        } else {
            ctx.canvas.fill_polygon(&poly);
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
        let x_field = encode.get("x").str().map(str::to_string);
        let y_field = encode.get("y").str().unwrap_or("y").to_string();
        let color_field = encode.get("color").str().map(str::to_string);
        // 按 (x, color) 分组计算五数与离群点。
        let mut groups: Vec<((Value, Value), Vec<f64>)> = Vec::new();
        for r in 0..table.len() {
            // 没有 x 时所有值一组；类别名为空，坐标轴上不出现虚构的 "0"。
            let x = x_field
                .as_deref()
                .map_or(Value::Str("".into()), |f| table.get(r, f));
            let c = color_field
                .as_deref()
                .map_or(Value::Null, |f| table.get(r, f));
            let Some(y) = table.get(r, &y_field).as_f64() else {
                continue;
            };
            match groups.iter_mut().find(|(k, _)| k.0 == x && k.1 == c) {
                Some((_, v)) => v.push(y),
                None => groups.push(((x, c), vec![y])),
            }
        }
        let mut boxes: Vec<Vec<(String, Value)>> = Vec::new();
        let mut outliers: Vec<Vec<(String, Value)>> = Vec::new();
        for ((x, c), mut values) in groups {
            values.sort_by(f64::total_cmp);
            let q = |p: f64| {
                let h = (values.len() - 1) as f64 * p;
                let (lo, hi) = (h.floor() as usize, h.ceil() as usize);
                values[lo] + (values[hi] - values[lo]) * (h - lo as f64)
            };
            let (q1, q2, q3) = (q(0.25), q(0.5), q(0.75));
            let iqr = q3 - q1;
            let (lo, hi) = (q1 - 1.5 * iqr, q3 + 1.5 * iqr);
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
            boxes.push(row);
            for v in values.iter().filter(|v| **v < lo || **v > hi) {
                let mut row = vec![("x".to_string(), x.clone()), ("y".into(), Value::Num(*v))];
                if color_field.is_some() {
                    row.push(("color".into(), c.clone()));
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
        let mut box_mark = mark.clone();
        let o = box_mark.obj_mut();
        o.set("type", Opt::from("box"));
        o.set("data", Opt::Table(Arc::new(Table::from_rows(boxes))));
        o.set("encode", box_encode);
        o.set("axis", axis);
        let mut point_mark = opt! {"type" => "point", "encode" => point_encode, "tooltip" => false};
        point_mark
            .obj_mut()
            .set("data", Opt::Table(Arc::new(Table::from_rows(outliers))));
        point_mark
            .obj_mut()
            .set("style", opt! {"shape" => "hollow"});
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
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        if el.norm.len() < 14 {
            return;
        }
        ctx.paint(el);
        let m: Vec<(f64, f64)> = el.norm.iter().map(|&p| ctx.coord.map(p)).collect();
        // 箱体（填充）、中位线、上下须线与端线。
        ctx.canvas.fill_polygon(&[m[2], m[3], m[4], m[5]]);
        let line = |c: &mut Canvas, a: (f64, f64), b: (f64, f64)| c.line(a.0, a.1, b.0, b.1);
        line(ctx.canvas, m[0], m[1]);
        line(ctx.canvas, m[8], m[9]);
        line(ctx.canvas, m[10], m[11]);
        line(ctx.canvas, m[12], m[13]);
        let median_color = ctx.theme.background.unwrap_or(Rgb(255, 255, 255));
        ctx.canvas
            .set_paint(Paint::opaque(median_color, ctx.priority + 1, el.id));
        line(ctx.canvas, m[6], m[7]);
    }
}

/// 注册复合 mark 与别名。
pub fn register_composites(r: &mut Registry) {
    let _ = (r, Column::Num(Vec::new()));
}
