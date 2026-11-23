//! 水波图（G2 liquid）的像素画法：移植 G2 `shape/liquid/{liquid,wave,shapes}.ts`（MIT）。
//!
//! termchart 把 liquid 展开成 `fill`（水波）与 `outline`（外框 + 百分比文字）两部分；这里按 G2：
//! 背景（有 `background*` 样式时）、裁到 `半径 + border / 2` 形状里的 `wave.count` 层水波（不透明度
//! 0.2 → 0.9）、`border + 2 * distance` 宽的背景色间隔圈、`border` 宽的外框、中心文字（20px 粗体 #888）。

use crate::canvas::LineStyle;
use crate::path::parse_svg;
use crate::plan::ViewPlan;
use crate::scene::Sink;
use crate::theme::{num, sub};
use egui::{Color32, Pos2, pos2, vec2};
use std::f64::consts::PI;
use termchart::color::Rgb;
use termchart::model::Element;
use termchart::opts::Opt;

/// G2 `LiquidShapesPath`。
fn builtin(name: &str, x: f64, y: f64, r: f64) -> String {
    match name {
        "rect" => {
            let w = r * 0.618;
            format!(
                "M {} {} L {} {} L {} {} L {} {} Z",
                x - w,
                y - r,
                x + w,
                y - r,
                x + w,
                y + r,
                x - w,
                y + r
            )
        }
        "diamond" => format!(
            "M {x} {} L {} {y} L {x} {} L {} {y} Z",
            y - r,
            x + r,
            y + r,
            x - r
        ),
        "triangle" => format!(
            "M {x} {} L {} {} L {} {} Z",
            y - r,
            x + r,
            y + r,
            x - r,
            y + r
        ),
        "pin" => {
            let w = r * 4.0 / 3.0;
            let h = w.max(r * 2.0);
            let rr = w / 2.0;
            let cy = rr + y - h / 2.0;
            let theta = (rr / ((h - rr) * 0.85)).asin();
            let (dy, dx) = (theta.sin() * rr, theta.cos() * rr);
            let (x0, y0) = (x - dx, cy + dy);
            let (cpx, cpy) = (x, cy + rr / theta.sin());
            format!(
                "M {x0} {y0} A {rr} {rr} 0 1 1 {} {y0} Q {cpx} {cpy} {x} {} Q {cpx} {cpy} {x0} {y0} Z",
                x0 + dx * 2.0,
                y + h / 2.0
            )
        }
        _ => format!(
            "M {x} {} a {r} {r} 0 1 0 0 {} a {r} {r} 0 1 0 0 {} Z",
            y - r,
            r * 2.0,
            -r * 2.0
        ),
    }
}

/// 形状轮廓（第一个闭合环）：内置名字、注册的闭包（`shape(x, y, r)`，画布 px）或 spec 里的图形树
/// （单位半径，原点在中心）。
fn outline(shape: &Opt, x: f64, y: f64, r: f64) -> Vec<Pos2> {
    let args = termchart::shape::ShapeArgs {
        part: "liquid",
        x,
        y,
        center: (x, y),
        radius: r,
        cell_px: (1.0, 1.0),
        ..Default::default()
    };
    let d = match termchart::shape::resolve(shape, "", &args) {
        Some((tree, true)) => termchart::shape::path_d(&tree)
            .or_else(|| termchart::shape::path_d(tree.get("style").get("d"))),
        Some((tree, false)) => {
            let unit = termchart::shape::outline(&tree);
            return unit
                .iter()
                .map(|&(u, v)| pos2((x + u * r) as f32, (y + v * r) as f32))
                .collect();
        }
        None => None,
    };
    let d = d.unwrap_or_else(|| builtin(shape.str().unwrap_or("circle"), x, y, r));
    parse_svg(&d)
        .into_iter()
        .map(|(p, _)| p)
        .find(|p| p.len() >= 3)
        .unwrap_or_default()
}

/// G2 `getWaterWavePositions`。
fn wave_positions(x: f64, stage: usize, len: f64, amp: f64) -> [(f64, f64); 3] {
    let q = 0.5 * len / PI / 2.0;
    match stage {
        0 => [
            (x + q, amp / 2.0),
            (x + 0.5 * len / PI, amp),
            (x + len / 4.0, amp),
        ],
        1 => [
            (x + q * (PI - 2.0), amp),
            (x + q * (PI - 1.0), amp / 2.0),
            (x + len / 4.0, 0.0),
        ],
        2 => [
            (x + q, -amp / 2.0),
            (x + 0.5 * len / PI, -amp),
            (x + len / 4.0, -amp),
        ],
        _ => [
            (x + q * (PI - 2.0), -amp),
            (x + q * (PI - 1.0), -amp / 2.0),
            (x + len / 4.0, 0.0),
        ],
    }
}

/// G2 `getWaterWavePath`（相位 0）：水面曲线下方的区域。
fn wave_path(radius: f64, level: f64, len: f64, amp: f64, cx: f64, cy: f64) -> String {
    let curves = ((2.0 * radius / len) * 4.0).ceil() as usize * 4;
    let left = cx - radius - radius * 2.0;
    let mut d = format!("M {left} {level}");
    let mut right = 0.0;
    for c in 0..curves {
        let p = wave_positions(c as f64 * len / 4.0, c % 4, len, amp);
        d.push_str(&format!(
            " C {} {} {} {} {} {}",
            p[0].0 + left,
            -p[0].1 + level,
            p[1].0 + left,
            -p[1].1 + level,
            p[2].0 + left,
            -p[2].1 + level
        ));
        right = p[2].0;
    }
    d.push_str(&format!(
        " L {} {} L {left} {} Z",
        right + left,
        cy + radius,
        cy + radius
    ));
    d
}

struct Node {
    p: Pos2,
    /// 交点编号（两条链表里同一个交点编号相同）。
    inter: Option<usize>,
    entry: bool,
}

/// 两个简单多边形的交（Greiner–Hormann）。凹多边形、多块结果都正确；退化（顶点恰好落在另一条边上）
/// 按浮点精度几乎不会出现。
fn intersect(a: &[Pos2], b: &[Pos2]) -> Vec<Vec<Pos2>> {
    if a.len() < 3 || b.len() < 3 {
        return Vec::new();
    }
    // 每条边上的交点：（边序号，参数，点，交点编号）。
    let mut on_a: Vec<Vec<(f32, usize)>> = vec![Vec::new(); a.len()];
    let mut on_b: Vec<Vec<(f32, usize)>> = vec![Vec::new(); b.len()];
    let mut points: Vec<Pos2> = Vec::new();
    for i in 0..a.len() {
        let (p0, p1) = (a[i], a[(i + 1) % a.len()]);
        let (lo, hi) = (p0.x.min(p1.x), p0.x.max(p1.x));
        for j in 0..b.len() {
            let (q0, q1) = (b[j], b[(j + 1) % b.len()]);
            if q0.x.max(q1.x) < lo || q0.x.min(q1.x) > hi {
                continue;
            }
            let r = p1 - p0;
            let s = q1 - q0;
            let den = r.x * s.y - r.y * s.x;
            if den.abs() < 1e-9 {
                continue;
            }
            let d = q0 - p0;
            let t = (d.x * s.y - d.y * s.x) / den;
            let u = (d.x * r.y - d.y * r.x) / den;
            if t > 0.0 && t < 1.0 && u > 0.0 && u < 1.0 {
                let id = points.len();
                points.push(p0 + r * t);
                on_a[i].push((t, id));
                on_b[j].push((u, id));
            }
        }
    }
    if points.is_empty() {
        return if inside(b, a[0]) {
            vec![a.to_vec()]
        } else if inside(a, b[0]) {
            vec![b.to_vec()]
        } else {
            Vec::new()
        };
    }
    let build = |poly: &[Pos2], on: &mut [Vec<(f32, usize)>], other: &[Pos2]| -> Vec<Node> {
        let mut out = Vec::new();
        for (i, &p) in poly.iter().enumerate() {
            out.push(Node {
                p,
                inter: None,
                entry: false,
            });
            on[i].sort_by(|x, y| x.0.total_cmp(&y.0));
            for &(_, id) in &on[i] {
                out.push(Node {
                    p: points[id],
                    inter: Some(id),
                    entry: false,
                });
            }
        }
        let mut inside_now = inside(other, poly[0]);
        for n in &mut out {
            if n.inter.is_some() {
                n.entry = !inside_now;
                inside_now = !inside_now;
            }
        }
        out
    };
    let lists = [build(a, &mut on_a, b), build(b, &mut on_b, a)];
    // 交点编号 → 两条链表里的位置。
    let mut pos = vec![[0usize; 2]; points.len()];
    for (l, list) in lists.iter().enumerate() {
        for (k, n) in list.iter().enumerate() {
            if let Some(id) = n.inter {
                pos[id][l] = k;
            }
        }
    }
    let mut visited = vec![false; points.len()];
    let mut out = Vec::new();
    for start in 0..points.len() {
        if visited[start] {
            continue;
        }
        let mut poly = Vec::new();
        let (mut l, mut id) = (0usize, start);
        let mut guard = 0usize;
        loop {
            visited[id] = true;
            let list = &lists[l];
            let len = list.len();
            let mut k = pos[id][l];
            let forward = list[k].entry;
            poly.push(list[k].p);
            loop {
                k = if forward {
                    (k + 1) % len
                } else {
                    (k + len - 1) % len
                };
                poly.push(list[k].p);
                guard += 1;
                if list[k].inter.is_some() || guard > 100_000 {
                    break;
                }
            }
            id = list[k].inter.unwrap_or(start);
            l = 1 - l;
            if visited[id] || guard > 100_000 {
                break;
            }
        }
        if poly.len() >= 3 {
            out.push(poly);
        }
    }
    out
}

/// 点是否在多边形内（奇偶规则）。
fn inside(poly: &[Pos2], p: Pos2) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            c = !c;
        }
    }
    c
}

fn paint_color(v: &Opt, fallback: Color32) -> Color32 {
    v.str()
        .and_then(|s| crate::style::parse_paint(s, 1.0))
        .map_or(fallback, |p| p.color())
}

/// 画 liquid 的一部分（`_part` = `fill` / `outline`）。
pub fn paint(el: &Element, opts: &Opt, view: &ViewPlan, canvas: &mut dyn Sink<'_>) {
    let style = opts.get("style");
    let plot = view.plot;
    let (cx, cy) = (f64::from(plot.center().x), f64::from(plot.center().y));
    let radius = f64::from(plot.width().min(plot.height())) / 2.0;
    let shape = style.get("shape");
    let outline_style = sub(style, "outline");
    let border = num(&outline_style, "border", 2.0);
    let distance = num(&outline_style, "distance", 0.0);
    let Rgb(r, g, b) = el.color;
    let color = paint_color(style.get("fill"), Color32::from_rgb(r, g, b));
    let fill_opacity = style
        .get("opacity")
        .num()
        .or_else(|| style.get("fillOpacity").num())
        .unwrap_or(0.95) as f32;
    let page = paint_color(view.theme.get("background"), Color32::WHITE);
    let path = outline(shape, cx, cy, radius);
    match opts.get("_part").str() {
        Some("fill") => {
            let background = sub(style, "background");
            if background
                .as_obj()
                .is_some_and(|o| o.iter().next().is_some())
            {
                let fill = paint_color(background.get("fill"), Color32::WHITE).gamma_multiply(num(
                    &background,
                    "fillOpacity",
                    1.0,
                )
                    as f32);
                canvas.fill(&path, fill);
            }
            let percent = opts.get("_percent").num().unwrap_or(0.0).max(0.0);
            if percent <= 0.0 {
                return;
            }
            let clip = outline(shape, cx, cy, radius + border / 2.0);
            let min_y = clip.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
            if !min_y.is_finite() {
                return;
            }
            let wave = sub(style, "wave");
            let len = num(&wave, "length", 192.0).max(1.0);
            let count = num(&wave, "count", 3.0).max(1.0) as usize;
            let diam = radius * 2.0;
            let level = f64::from(min_y) + diam * (1.0 - percent);
            let d = wave_path(diam, level, len, diam / 40.0, cx, cy);
            let Some((wave_poly, _)) = parse_svg(&d).into_iter().next() else {
                return;
            };
            let water = intersect(&clip, &wave_poly);
            // G2 的几层水波在静止帧（相位 0）完全重合：合成成一层（1 - Π(1 - aᵢ)）。
            let clear: f32 = (0..count)
                .map(|idx| {
                    let factor = if count <= 1 {
                        1.0
                    } else {
                        idx as f32 / (count - 1) as f32
                    };
                    1.0 - ((0.2 + 0.7 * factor) * fill_opacity).clamp(0.0, 1.0)
                })
                .product();
            let water_color = color.gamma_multiply(1.0 - clear);
            for poly in &water {
                canvas.fill(poly, water_color);
            }
        }
        _ => {
            let ring = LineStyle::solid((border + 2.0 * distance) as f32, page);
            canvas.stroke(&path, true, &ring);
            let stroke = paint_color(outline_style.get("stroke"), color).gamma_multiply(
                outline_style
                    .get("strokeOpacity")
                    .num()
                    .map_or(fill_opacity, |v| v as f32),
            );
            canvas.stroke(&path, true, &LineStyle::solid(border as f32, stroke));
            let text_style = opts.get("_textStyle");
            let text = text_style
                .get("text")
                .str()
                .or_else(|| opts.get("_text").str())
                .unwrap_or("");
            if text.is_empty() {
                return;
            }
            let fs = num(text_style, "fontSize", 20.0) as f32;
            let fill = paint_color(text_style.get("fill"), Color32::from_gray(0x88))
                .gamma_multiply(num(text_style, "fillOpacity", 1.0) as f32);
            let bold = text_style
                .get("fontWeight")
                .num()
                .is_none_or(|w| w >= 600.0)
                || text_style.get("fontWeight").str() == Some("bold");
            // 文字阴影（G2 liquid `contentShadow*`；GPU 后端画，CPU 路径忽略）。
            let shadow = crate::shape::shadow_of(text_style, "")
                .or_else(|| crate::shape::shadow_of(style, "content"));
            let grouped = shadow.is_some_and(|s| {
                canvas.begin_effect(&crate::scene::Effect {
                    shadow: Some(s),
                    opacity: 1.0,
                })
            });
            canvas.text(text, plot.center(), fs, fill, vec2(0.5, 0.5), 0.0, bold);
            if grouped {
                canvas.end_effect();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_liquid_shapes_stay_inside_their_radius() {
        for name in ["circle", "rect", "diamond", "triangle", "pin"] {
            let pts = outline(&Opt::from(name), 100.0, 100.0, 50.0);
            assert!(pts.len() >= 3, "{name}");
            for p in &pts {
                assert!(
                    (p.x - 100.0).abs() <= 50.5 && (p.y - 100.0).abs() <= 50.5,
                    "{name}: {p:?}"
                );
            }
        }
    }
}
