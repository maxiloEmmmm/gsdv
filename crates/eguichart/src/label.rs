//! 数据标签（G2 `shape/label/position/*` 与 `label-transform/*` 的像素版）。
//!
//! 移植自 AntV G2 v5（MIT）。

use crate::canvas::LineStyle;
use crate::plan::Label;
use crate::scene::Sink;
use crate::text::Measure;
use crate::theme::{self, num};
use egui::{Color32, Pos2, Rect, pos2, vec2};
use std::f64::consts::PI;
use termchart::color::Rgb;
use termchart::coord::{CoordKind, Coordinate};
use termchart::data::Row;
use termchart::expr::{Expr, RowScope};
use termchart::layout as tl;
use termchart::model::{Element, MarkPrep, ViewPrep};
use termchart::opts::Opt;
use termchart::scale::{Scale, parse_formatter};

const BLACK: Rgb = Rgb(0x1D, 0x21, 0x29);

/// 标签选项里不属于样式的键。
const NON_STYLE: [&str; 8] = [
    "_pixel",
    "text",
    "position",
    "formatter",
    "transform",
    "selector",
    "style",
    "render",
];

fn row_expr(o: &Opt) -> Option<Expr> {
    match o {
        Opt::Obj(_) => o.get("expr").str().and_then(|s| Expr::parse(s).ok()),
        Opt::Str(s) if s.contains("d.") => Expr::parse(s).ok(),
        _ => None,
    }
}

fn align_of(s: Option<&str>) -> Option<f32> {
    Some(match s? {
        "start" | "left" => 0.0,
        "center" | "middle" => 0.5,
        "end" | "right" => 1.0,
        _ => return None,
    })
}

fn baseline_of(s: Option<&str>) -> Option<f32> {
    Some(match s? {
        "top" | "hanging" => 0.0,
        "middle" => 0.5,
        "bottom" | "alphabetic" | "ideographic" => 1.0,
        _ => return None,
    })
}

/// 计算一个 mark 的数据标签。
#[allow(clippy::too_many_arguments)]
pub fn place(
    view: &ViewPrep,
    mk: &MarkPrep,
    scales: &[Scale],
    coord: &Coordinate,
    kind: CoordKind,
    elements: &[Element],
    theme: &Opt,
    m: &Measure<'_>,
    out: &mut Vec<Label>,
) {
    let _ = (view, scales);
    let st = &mk.state;
    for spec in st.opts.get("labels").arr() {
        if spec.is_false() {
            continue;
        }
        let position_expr = row_expr(spec.get("position"));
        let default_position = if kind.polar && !kind.radial {
            "inside"
        } else if kind.transposed {
            "right"
        } else {
            "top"
        };
        let static_position = spec
            .get("position")
            .str()
            .filter(|_| position_expr.is_none())
            .unwrap_or(default_position)
            .to_string();
        let formatter = parse_formatter(spec.get("formatter"));
        let selector = spec.get("selector").str();
        // 用户样式：标签选项顶层的样式键 + style。
        // `_pixel`：termchart 复合 mark 给像素后端的 G2 默认（终端忽略），其余键覆盖它。
        let mut user = match spec.get("_pixel") {
            Opt::Null => Opt::obj(),
            p => p.clone(),
        };
        if let Some(o) = spec.as_obj() {
            for (k, v) in o.iter() {
                if !NON_STYLE.contains(&k) {
                    user.obj_mut().set(k, v.clone());
                }
            }
        }
        user.merge(spec.get("style"));
        let mut cache = crate::style::ExprCache::default();
        let first_label = out.len();
        for el in elements {
            let series = el.series.len() > 1 && &*mk.kind != "polygon";
            let targets: Vec<(u32, Vec<Pos2>)> = if series {
                let n = el.series.len().min(el.points.len());
                let pick: Vec<usize> = match selector {
                    Some("first") => vec![0],
                    Some("last") => vec![n.saturating_sub(1)],
                    None if static_position == "area" => vec![0],
                    None => (0..n).collect(),
                    Some(_) => vec![n.saturating_sub(1)],
                };
                pick.into_iter()
                    .filter(|&k| k < n)
                    .map(|k| {
                        let p = el.points[k];
                        (el.series[k], vec![pos2(p.0 as f32, p.1 as f32)])
                    })
                    .collect()
            } else {
                vec![(
                    el.index,
                    el.points
                        .iter()
                        .map(|p| pos2(p.0 as f32, p.1 as f32))
                        .collect(),
                )]
            };
            for (row_index, pts) in targets {
                if pts.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) || pts.is_empty() {
                    continue;
                }
                let Some(text) = tl::label_text(spec, st, formatter.as_ref(), row_index) else {
                    continue;
                };
                let row = Row {
                    table: &st.data,
                    index: row_index as usize,
                };
                let position = position_expr.as_ref().map_or_else(
                    || static_position.clone(),
                    |e| e.eval(&RowScope { row, value: None }).to_string(),
                );
                let base = if position == "inside" && (kind.polar || !series) && &*mk.kind != "text"
                {
                    theme.get("innerLabel")
                } else {
                    theme.get("label")
                };
                // 求值后的样式（每行）。
                let mut style = base.clone();
                if let Some(o) = user.as_obj() {
                    for (k, v) in o.iter() {
                        let val = crate::style::eval(v, row, &mut cache);
                        if !val.is_null() {
                            style.obj_mut().set(k, val);
                        }
                    }
                }
                let size = num(&style, "fontSize", 12.0) as f32;
                let text = wrap_label(text, &style, size, m);
                let (w, h) = m.size(&text, size, false);
                let dx = num(&style, "dx", 0.0) as f32;
                let dy = num(&style, "dy", 0.0) as f32;
                let mut connector = Vec::new();
                let (mut at, mut align, mut baseline, mut rotate) =
                    (pts[0], 0.0f32, 0.5f32, 0.0f32);
                if pts.len() == 1 {
                    // 单点（系列图元的每个点、点图元）：G2 inferIdentityStyle。
                    if &*mk.kind == "point" && !series {
                        // 点图元：按点的包围盒（半径）定位。
                        let r = el.size as f32;
                        let b = Rect::from_center_size(at, vec2(r * 2.0, r * 2.0));
                        (at, align, baseline) = non_circular(&position, b);
                    }
                } else if kind.polar && !kind.radial {
                    let (p, a, b, rot, conn) = circular(&position, el, coord, &style);
                    (at, align, baseline, rotate) = (p, a, b, rot);
                    connector = conn;
                } else {
                    // connector：G2 的标签按画出来的括号线的包围盒定位（默认 top = 括号顶边、
                    // 两端中间），不是两个数据点的包围盒——否则标签落在两柱之间的半空。
                    let bracket = (&*mk.kind == "connector" && pts.len() >= 2).then(|| {
                        let style = mk.state.opts.get("style");
                        let defaults = theme.get("connector").get("connector");
                        crate::shape::connector_points(
                            pts[0],
                            pts[pts.len() - 1],
                            &|k| style.get(k).num().or_else(|| defaults.get(k).num()),
                            kind.transposed,
                        )
                    });
                    let b = Rect::from_points(bracket.as_deref().unwrap_or(&pts));
                    if position == "area" && el.norm.len() >= 4 {
                        let n = pts.len() / 2;
                        // 面积标签：最厚处的中点。
                        let (mut best, mut thick) = (0usize, -1.0f32);
                        for i in 0..n.min(pts.len() - n) {
                            let t = (pts[n + i].y - pts[i].y).abs();
                            if t > thick {
                                thick = t;
                                best = i;
                            }
                        }
                        at = pts[best].lerp(pts[n + best], 0.5);
                        align = 0.5;
                        baseline = 0.5;
                    } else {
                        (at, align, baseline) = non_circular(&position, b);
                    }
                }
                if let Some(a) = align_of(style.get("textAlign").str()) {
                    align = a;
                }
                if let Some(b) = baseline_of(style.get("textBaseline").str()) {
                    baseline = b;
                }
                if let Some(r) = style.get("rotate").num() {
                    rotate = (r as f32).to_radians();
                }
                let anchor_point = at;
                at += vec2(dx, dy);
                // 用户的 `transform: 'translate(…) rotate(…)'`。
                if let Some(t) = style.get("transform").str() {
                    let (tx, ty, rot) = parse_transform(t);
                    at += vec2(tx, ty);
                    if let Some(r) = rot {
                        rotate = r.to_radians();
                    }
                }
                if style.get("connector").bool() == Some(true)
                    && connector.is_empty()
                    && (dx != 0.0 || dy != 0.0)
                {
                    connector = vec![at, anchor_point];
                }
                let color = theme::style_color(&style, "fill", &["fillOpacity", "opacity"], BLACK)
                    .unwrap_or(Color32::TRANSPARENT);
                let bbox = Rect::from_min_size(at - vec2(align * w, baseline * h), vec2(w, h));
                let background = (style.get("background").bool() == Some(true)).then(|| {
                    theme::style_color(
                        &style,
                        "backgroundFill",
                        &["backgroundFillOpacity", "backgroundOpacity"],
                        Rgb(0x41, 0x61, 0x80),
                    )
                    .unwrap_or(Color32::TRANSPARENT)
                });
                out.push(Label {
                    element: el.id,
                    text,
                    pos: at,
                    align,
                    baseline,
                    rotate,
                    style,
                    color,
                    size,
                    bbox,
                    show: true,
                    connector,
                    background,
                });
            }
        }
        if static_position == "spider" && kind.polar {
            spider(&mut out[first_label..], coord);
        }
    }
}

/// G `wordWrap`：按 `wordWrapWidth` 折行，最多 `maxLines` 行；放不下的行按 `textOverflow`
/// 截断（`clip` 直接截掉，`ellipsis` 以 `…` 结尾）。
fn wrap_label(text: String, style: &Opt, size: f32, m: &Measure<'_>) -> String {
    let Some(max_w) = style
        .get("wordWrapWidth")
        .num()
        .filter(|w| *w > 0.0 && style.get("wordWrap").bool() == Some(true))
    else {
        return text;
    };
    let max_w = max_w as f32;
    let max_lines = style
        .get("maxLines")
        .num()
        .map_or(usize::MAX, |n| n.max(1.0) as usize);
    let ellipsis = matches!(style.get("textOverflow").str(), Some("ellipsis"));
    let mut lines = m.wrap(&text, size, max_w);
    let truncated = lines.len() > max_lines;
    lines.truncate(max_lines);
    let last = lines.len().saturating_sub(1);
    for (i, line) in lines.iter_mut().enumerate() {
        let overflow = m.width(line, size, false) > max_w + 1e-3;
        if ellipsis && (overflow || (truncated && i == last)) {
            let marked = if overflow {
                line.clone()
            } else {
                format!("{line}…")
            };
            *line = m.ellipsis(&marked, size, max_w);
        } else if overflow {
            let chars: Vec<char> = line.chars().collect();
            let mut n = chars.len();
            while n > 0 && m.width(&chars[..n].iter().collect::<String>(), size, false) > max_w {
                n -= 1;
            }
            *line = chars[..n].iter().collect();
        }
    }
    lines.join("\n")
}

/// G2 spider：标签按左右两列对齐在圆外（半径 + connectorLength + connectorLength2 + distance），
/// 每列 hideAndDodgeY（放不下时从上面开始隐藏，其余按行避让），引线从扇形外端折到文字。
fn spider(labels: &mut [Label], coord: &Coordinate) {
    let ((cx, cy), r) = coord.center();
    let (cx, cy) = (cx as f32, cy as f32);
    let height = coord.height as f32;
    let top = coord.y as f32;
    for right in [false, true] {
        let mut col: Vec<usize> = (0..labels.len())
            .filter(|&i| (labels[i].pos.x >= cx) == right && labels[i].connector.len() >= 2)
            .collect();
        if col.is_empty() {
            continue;
        }
        let st = &labels[col[0]].style;
        let len1 = st.get("connectorLength").num().unwrap_or(12.0) as f32;
        let len2 = st.get("connectorLength2").num().unwrap_or(8.0) as f32;
        let dist = st.get("connectorDistance").num().unwrap_or(4.0) as f32;
        let sign = if right { 1.0 } else { -1.0 };
        let x = cx + (r as f32 + len1 + len2 + dist) * sign;
        col.sort_by(|&a, &b| labels[a].pos.y.total_cmp(&labels[b].pos.y));
        let lh = col
            .iter()
            .map(|&i| labels[i].bbox.height())
            .fold(14.0f32, f32::max);
        let max = (height / lh).ceil() as usize;
        if col.len() > max {
            for &i in &col[..col.len() - max] {
                labels[i].show = false;
            }
            col.drain(..col.len() - max);
        }
        // dodgeY：合并重叠的盒子，盒子限制在 [top, top + height]。
        let mut boxes: Vec<(f32, f32, Vec<usize>)> = col
            .iter()
            .map(|&i| {
                let y = labels[i].pos.y - lh / 2.0;
                (y, y + lh, vec![i])
            })
            .collect();
        let mut overlap = true;
        while overlap {
            overlap = false;
            let mut i = boxes.len();
            while i > 1 {
                i -= 1;
                if boxes[i - 1].1 > boxes[i].0 {
                    overlap = true;
                    let b = boxes.remove(i);
                    let pre = &mut boxes[i - 1];
                    pre.2.extend(b.2);
                    pre.1 += b.1 - b.0;
                    let h = pre.1 - pre.0;
                    pre.1 = pre.1.min(top + height).max(top + h);
                    pre.0 = pre.1 - h;
                }
            }
        }
        for (y0, _, members) in boxes {
            for (k, i) in members.into_iter().enumerate() {
                let y = y0 + lh * k as f32 + lh / 2.0;
                let l = &mut labels[i];
                let d = egui::vec2(x - l.pos.x, y - l.pos.y);
                l.pos += d;
                l.bbox = l.bbox.translate(d);
                let p0 = l.connector[0];
                let p1 = l.connector[1];
                l.connector = vec![p0, p1, pos2(x - dist * sign, y)];
            }
        }
    }
    let _ = cy;
}

/// G2 inferNonCircularStyle：按包围盒的边 / 角 / 中心定位。
fn non_circular(position: &str, b: Rect) -> (Pos2, f32, f32) {
    let (x0, y0, w, h) = (b.min.x, b.min.y, b.width(), b.height());
    match position {
        "left" => (pos2(x0, y0 + h / 2.0), 0.0, 0.5),
        "right" => (pos2(x0 + w, y0 + h / 2.0), 1.0, 0.5),
        "top" => (pos2(x0 + w / 2.0, y0), 0.5, 0.0),
        "bottom" => (pos2(x0 + w / 2.0, y0 + h), 0.5, 1.0),
        "top-left" => (pos2(x0, y0), 0.0, 0.0),
        "top-right" => (pos2(x0 + w, y0), 1.0, 0.0),
        "bottom-left" => (pos2(x0, y0 + h), 0.0, 1.0),
        "bottom-right" => (pos2(x0 + w, y0 + h), 1.0, 1.0),
        _ => (pos2(x0 + w / 2.0, y0 + h / 2.0), 0.5, 0.5),
    }
}

/// 扇形的弧参数：（起止角（G2 角度：0 向上、顺时针），内外半径（px））。
fn arc_of(el: &Element, coord: &Coordinate) -> Option<(f64, f64, f64, f64, (f64, f64))> {
    if el.norm.len() < 4 {
        return None;
    }
    let ((cx, cy), _) = coord.center();
    let pts: Vec<(f64, f64)> = el.norm.iter().map(|&p| coord.map(p)).collect();
    let ang = |p: (f64, f64)| {
        // G2 getArcObject：atan2 后转成从 12 点钟方向顺时针。
        let a = (p.1 - cy).atan2(p.0 - cx) + PI / 2.0;
        if a < 0.0 { a + 2.0 * PI } else { a }
    };
    let rad = |p: (f64, f64)| ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt();
    // 四个角：0、1 外侧（值端），2、3 内侧。
    let mut a0 = ang(pts[0]);
    let mut a1 = ang(pts[1]);
    // 跨 0 点时展开。
    if (a1 - a0).abs() > PI && pts.len() >= 4 {
        if a1 < a0 {
            a1 += 2.0 * PI;
        } else {
            a0 += 2.0 * PI;
        }
    }
    let rs: Vec<f64> = pts.iter().map(|&p| rad(p)).collect();
    let outer = rs.iter().copied().fold(0.0, f64::max);
    let inner = rs.iter().copied().fold(f64::INFINITY, f64::min);
    Some((a0.min(a1), a0.max(a1), inner, outer, (cx, cy)))
}

fn point_of_arc(c: (f64, f64), angle: f64, r: f64) -> Pos2 {
    pos2(
        (c.0 + angle.sin() * r) as f32,
        (c.1 - angle.cos() * r) as f32,
    )
}

/// 极坐标的标签位置（inside / outside / spider / surround）。
fn circular(
    position: &str,
    el: &Element,
    coord: &Coordinate,
    style: &Opt,
) -> (Pos2, f32, f32, f32, Vec<Pos2>) {
    let Some((a0, a1, r0, r1, c)) = arc_of(el, coord) else {
        let p = el.points[0];
        return (pos2(p.0 as f32, p.1 as f32), 0.5, 0.5, 0.0, Vec::new());
    };
    let angle = (a0 + a1) / 2.0;
    let auto_rotate = style.get("autoRotate").bool() == Some(true);
    let rotate = if auto_rotate {
        let append = if style.get("rotateToAlignArc").bool() == Some(true) {
            0.0
        } else if angle.sin() < 0.0 {
            90.0
        } else {
            -90.0
        };
        ((angle / PI * 180.0 + append) as f32).to_radians()
    } else {
        0.0
    };
    match position {
        "outside" | "spider" | "surround" => {
            let offset = num(style, "offset", 12.0);
            let connector = style.get("connector").bool() != Some(false);
            let len1 = style.get("connectorLength").num().unwrap_or(offset);
            let len2 = style.get("connectorLength2").num().unwrap_or(0.0);
            let dist = style.get("connectorDistance").num().unwrap_or(0.0);
            let sign = if angle.sin() > 0.0 { 1.0 } else { -1.0 };
            let p0 = point_of_arc(c, angle, r1);
            let rr = r1 + if connector { len1 } else { offset };
            let p1 = point_of_arc(c, angle, rr);
            let p2 = pos2(
                p1.x + (sign * if connector { len2 } else { 0.0 }) as f32,
                p1.y,
            );
            let x = p2.x + if connector { (dist * sign) as f32 } else { 0.0 };
            let align = if sign > 0.0 { 0.0 } else { 1.0 };
            let conn = if connector {
                vec![p0, p1, p2]
            } else {
                Vec::new()
            };
            (pos2(x, p2.y), align, 0.5, rotate, conn)
        }
        _ => {
            let ratio = style.get("radius").num().unwrap_or(0.5);
            let offset = style.get("offset").num().unwrap_or(0.0);
            let r = r0 + (r1 - r0) * ratio + offset;
            (point_of_arc(c, angle, r), 0.5, 0.5, rotate, Vec::new())
        }
    }
}

fn parse_transform(t: &str) -> (f32, f32, Option<f32>) {
    let (mut tx, mut ty, mut rot) = (0.0, 0.0, None);
    let mut rest = t;
    while let Some(i) = rest.find('(') {
        let name = rest[..i].trim();
        let Some(j) = rest[i..].find(')') else { break };
        let args: Vec<f32> = rest[i + 1..i + j]
            .split([',', ' '])
            .filter_map(|s| {
                s.trim()
                    .trim_end_matches("px")
                    .trim_end_matches("deg")
                    .parse()
                    .ok()
            })
            .collect();
        match name {
            "translate" => {
                tx += args.first().copied().unwrap_or(0.0);
                ty += args.get(1).copied().unwrap_or(0.0);
            }
            "translateX" => tx += args.first().copied().unwrap_or(0.0),
            "translateY" => ty += args.first().copied().unwrap_or(0.0),
            "rotate" => rot = args.first().copied(),
            _ => {}
        }
        rest = &rest[i + j + 1..];
    }
    (tx, ty, rot)
}

/// 标签变换（G2 label-transform）：overlapHide、overlapDodgeY、contrastReverse、exceedAdjust、
/// overflowHide；默认 spider 标签按列避让。`area` 是视图区域，`main` 是去掉 margin 与 padding 的
/// G2 main 区域（exceedAdjust `bounds: 'main'`）。
/// 例：exceedAdjust `{bounds: 'main', offsetX: 25}`，标签左边越过 main 左边 → 右移到 main 左边 + 25。
pub fn transforms(
    view: &ViewPrep,
    labels: &mut [Label],
    elements: &[Element],
    area: Rect,
    main: Rect,
    polar: bool,
    m: &Measure<'_>,
) {
    let _ = m;
    let mut kinds: Vec<(String, &Opt)> = Vec::new();
    for mk in &view.marks {
        for spec in mk.state.opts.get("labels").arr() {
            for t in spec.get("transform").arr() {
                if let Some(k) = t.get("type").str() {
                    kinds.push((k.to_string(), t));
                }
            }
        }
    }
    for (k, t) in &kinds {
        match k.as_str() {
            "overlapHide" => {
                let mut kept: Vec<Rect> = Vec::new();
                for l in labels.iter_mut().filter(|l| l.show) {
                    if kept.iter().any(|r| r.intersects(l.bbox)) {
                        l.show = false;
                    } else {
                        kept.push(l.bbox);
                    }
                }
            }
            "overlapDodgeY" => {
                let mut order: Vec<usize> = (0..labels.len()).filter(|&i| labels[i].show).collect();
                order.sort_by(|&a, &b| labels[a].bbox.min.y.total_cmp(&labels[b].bbox.min.y));
                let mut placed: Vec<Rect> = Vec::new();
                for i in order {
                    let mut b = labels[i].bbox;
                    for _ in 0..50 {
                        if let Some(r) = placed.iter().find(|r| r.intersects(b)) {
                            let dy = r.max.y - b.min.y + 1.0;
                            b = b.translate(vec2(0.0, dy));
                        } else {
                            break;
                        }
                    }
                    let d = b.min - labels[i].bbox.min;
                    labels[i].bbox = b;
                    labels[i].pos += d;
                    placed.push(b);
                }
            }
            "contrastReverse" => {
                for l in labels.iter_mut() {
                    let Some(el) = elements.get(l.element as usize) else {
                        continue;
                    };
                    let bg = el.color;
                    let fg = Rgb(l.color.r(), l.color.g(), l.color.b());
                    if bg.contrast(fg) < 4.5 {
                        let white = Rgb(255, 255, 255);
                        let black = Rgb(0, 0, 0);
                        let pick = if bg.contrast(white) >= bg.contrast(black) {
                            white
                        } else {
                            black
                        };
                        l.color = theme::rgba(pick, f64::from(l.color.a()) / 255.0);
                    }
                }
            }
            "exceedAdjust" => {
                // G2 exceedAdjust：边界默认是整个视图，`bounds: 'main'` 是去掉 margin / padding 的区域；
                // offsetX / offsetY 从两侧向内收（不收的话贴边标签会压住坐标轴标签）。
                let bounds = if t.get("bounds").str() == Some("main") {
                    main
                } else {
                    area
                };
                let off = vec2(
                    t.get("offsetX").num().unwrap_or(0.0) as f32,
                    t.get("offsetY").num().unwrap_or(0.0) as f32,
                );
                let area = Rect::from_min_max(bounds.min + off, bounds.max - off);
                for l in labels.iter_mut() {
                    let mut d = vec2(0.0, 0.0);
                    if l.bbox.min.x < area.min.x {
                        d.x = area.min.x - l.bbox.min.x;
                    } else if l.bbox.max.x > area.max.x {
                        d.x = area.max.x - l.bbox.max.x;
                    }
                    if l.bbox.min.y < area.min.y {
                        d.y = area.min.y - l.bbox.min.y;
                    } else if l.bbox.max.y > area.max.y {
                        d.y = area.max.y - l.bbox.max.y;
                    }
                    l.bbox = l.bbox.translate(d);
                    l.pos += d;
                }
            }
            "overflowHide" => {
                for l in labels.iter_mut() {
                    let Some(el) = elements.get(l.element as usize) else {
                        continue;
                    };
                    let (x0, y0, x1, y1) = el.bbox;
                    let r =
                        Rect::from_min_max(pos2(x0 as f32, y0 as f32), pos2(x1 as f32, y1 as f32));
                    if !r.expand(0.5).contains_rect(l.bbox)
                        || (!polar && el.norm.len() == 4 && !clear_of_free_edges(l, r))
                    {
                        l.show = false;
                    }
                }
            }
            _ => {}
        }
    }
}

/// overflowHide 在直角坐标矩形图元里要求的留白（px）。
const OVERFLOW_PAD: f32 = 2.0;

/// 标签离矩形图元"没贴着"的边至少留 [`OVERFLOW_PAD`]：贴边定位（G2 `right` 等，`textAlign: end`）
/// 的那一侧本来就贴着，另一侧刚好塞满时，文字会顶到条的起点——也就是坐标轴——看起来像压在轴上
/// （"/api/pay -141"）。居中的标签两侧都要留白。
fn clear_of_free_edges(l: &Label, r: Rect) -> bool {
    let b = l.bbox;
    let free = |anchor: f32, lo: f32, hi: f32, min: f32, max: f32| {
        (anchor > 0.75 || hi - max >= OVERFLOW_PAD) && (anchor < 0.25 || min - lo >= OVERFLOW_PAD)
    };
    free(l.align, r.min.x, r.max.x, b.min.x, b.max.x)
        && free(l.baseline, r.min.y, r.max.y, b.min.y, b.max.y)
}

/// 画标签（多行标签按 `lineHeight` 排行）。
pub fn paint(l: &Label, canvas: &mut dyn Sink<'_>) {
    if !l.show {
        return;
    }
    canvas.with_line_height(l.style.get("lineHeight").num(), |canvas| {
        paint_label(l, canvas)
    });
}

fn paint_label(l: &Label, canvas: &mut dyn Sink<'_>) {
    if l.connector.len() >= 2 {
        let st = &l.style;
        let color = theme::style_color(st, "connectorStroke", &["connectorStrokeOpacity"], BLACK)
            .unwrap_or(Color32::GRAY);
        let w = num(st, "connectorLineWidth", 1.0) as f32;
        canvas.stroke(&l.connector, false, &LineStyle::solid(w, color));
    }
    if let Some(bg) = l.background {
        let pad = l.style.get("backgroundPadding").arr();
        let (py, px) = match pad {
            [a, b, ..] => (a.num().unwrap_or(2.0) as f32, b.num().unwrap_or(4.0) as f32),
            _ => (2.0, 4.0),
        };
        let r = num(&l.style, "backgroundRadius", 0.0) as f32;
        canvas.rect(l.bbox.expand2(vec2(px, py)), [r; 4], Some(bg), None);
    }
    // 文字阴影（G2 `labelShadow*`；GPU 后端画，CPU 路径忽略）。遮罩含描边的那一圈。
    let grouped = crate::shape::shadow_of(&l.style, "").is_some_and(|s| {
        canvas.begin_effect(&crate::scene::Effect {
            shadow: Some(s),
            opacity: 1.0,
        })
    });
    // 描边（overflowStroke 等）：文字外描一圈。
    if let Some(sc) = l.style.get("stroke").str().and_then(Rgb::parse) {
        let lw = num(&l.style, "lineWidth", 0.0) as f32;
        if lw > 0.0 {
            let c = theme::rgba(sc, num(&l.style, "strokeOpacity", 1.0));
            for (dx, dy) in [
                (-1.0, 0.0),
                (1.0, 0.0),
                (0.0, -1.0),
                (0.0, 1.0),
                (-0.7, -0.7),
                (0.7, 0.7),
                (-0.7, 0.7),
                (0.7, -0.7),
            ] {
                canvas.text(
                    &l.text,
                    l.pos + vec2(dx, dy) * (lw / 2.0).clamp(0.5, 3.0),
                    l.size,
                    c,
                    vec2(l.align, l.baseline),
                    l.rotate,
                    false,
                );
            }
        }
    }
    let bold = matches!(
        l.style.get("fontWeight").str(),
        Some("bold" | "bolder" | "600" | "700")
    );
    canvas.text(
        &l.text,
        l.pos,
        l.size,
        l.color,
        vec2(l.align, l.baseline),
        l.rotate,
        bold,
    );
    if grouped {
        canvas.end_effect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(bbox: Rect, align: f32, baseline: f32) -> Label {
        Label {
            element: 0,
            text: String::new(),
            pos: bbox.min,
            align,
            baseline,
            rotate: 0.0,
            style: Opt::obj(),
            color: Color32::WHITE,
            size: 12.0,
            bbox,
            show: true,
            connector: Vec::new(),
            background: None,
        }
    }

    #[test]
    fn overflow_hide_keeps_clear_of_the_bar_start_for_end_anchored_labels() {
        // 横向条（从轴 x=100 起）里贴右边的标签：刚好塞满时会顶到轴，要隐藏；留够空就显示。
        let bar = Rect::from_min_max(pos2(100.0, 0.0), pos2(120.0, 24.0));
        let tight = Rect::from_min_max(pos2(100.2, 5.0), pos2(120.0, 19.0));
        assert!(!clear_of_free_edges(&label(tight, 1.0, 0.5), bar));
        let roomy = Rect::from_min_max(pos2(104.0, 5.0), pos2(120.0, 19.0));
        assert!(clear_of_free_edges(&label(roomy, 1.0, 0.5), bar));
        // 居中的标签两侧都要留白；贴顶（baseline 0）的标签只看底边。
        let centered = Rect::from_min_max(pos2(101.0, 5.0), pos2(119.0, 19.0));
        assert!(!clear_of_free_edges(&label(centered, 0.5, 0.5), bar));
        let top = Rect::from_min_max(pos2(103.0, 0.0), pos2(117.0, 14.0));
        assert!(clear_of_free_edges(&label(top, 0.5, 0.0), bar));
    }
}
