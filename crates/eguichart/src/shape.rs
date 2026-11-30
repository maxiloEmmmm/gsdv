//! 图元画法（G2 `src/shape/*` 的 egui 版）：每种 mark × shape 一个画法，输出到批量画布。
//!
//! 移植自 AntV G2 v5（MIT）。

use crate::canvas::{Cap, Gradient, LineStyle};
use crate::fill::{GpuFill, PaintGeom, PaintPart};
use crate::path::{self, Curve};
use crate::plan::ViewPlan;
use crate::scene::{Effect, Marker, MarkerShape, Sector, Shadow, Sink};
use crate::style::{ElemStyle, Paint};
use egui::{Color32, Pos2, Rect, Vec2, pos2, vec2};
use std::f32::consts::PI;
use termchart::color::Rgb;
use termchart::model::Element;
use termchart::opts::Opt;

fn px(p: (f64, f64)) -> Pos2 {
    pos2(p.0 as f32, p.1 as f32)
}

fn finite(p: Pos2) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

/// 用颜料填充多边形。
pub fn fill_paint(canvas: &mut dyn Sink<'_>, pts: &[Pos2], paint: &Paint) {
    match paint {
        Paint::Solid(c) => canvas.fill(pts, *c),
        Paint::Gradient(g) => canvas.fill_gradient(pts, g),
    }
}

/// 用元素的填充颜料填充多边形：只有 GPU 能画的颜料（图案等，`st.fill_gpu`）交给 [`Sink::painted`]
/// （GPU 路径逐像素着色；CPU 路径画实色代表色），其余同 [`fill_paint`]（渐变在 GPU 编译时逐像素画）。
fn fill_styled(canvas: &mut dyn Sink<'_>, pts: &[Pos2], paint: &Paint, st: &ElemStyle) {
    if let (Paint::Solid(c), Some(fx)) = (paint, &st.fill_gpu)
        && pts.len() >= 3
    {
        let c = *c;
        let part = PaintPart {
            geom: PaintGeom::Polygon {
                pts: pts.to_vec(),
                color: c,
            },
            fill: Some(fx.clone()),
            bbox: Rect::from_points(pts),
        };
        if canvas.painted(&[part], &mut |s| s.fill(pts, c)) {
            return;
        }
    }
    fill_paint(canvas, pts, paint);
}

/// 元素描边的 GPU 颜料（渐变或只有 GPU 能画的颜料）。
fn stroke_fill(st: &ElemStyle) -> Option<std::sync::Arc<GpuFill>> {
    GpuFill::of(st.stroke.as_ref(), st.stroke_gpu.as_ref())
}

/// 描边折线：描边是渐变 / 图案时交给 [`Sink::painted`]（GPU 逐像素着色；CPU 路径按代表色画，与之前相同）。
fn stroke_styled(
    canvas: &mut dyn Sink<'_>,
    pts: &[Pos2],
    closed: bool,
    ls: &LineStyle,
    st: &ElemStyle,
) {
    if let Some(fx) = stroke_fill(st)
        && pts.len() >= 2
    {
        let part = PaintPart {
            geom: PaintGeom::Stroke {
                pts: pts.to_vec(),
                closed,
                style: ls.clone(),
            },
            fill: Some(fx),
            bbox: Rect::from_points(pts),
        };
        if canvas.painted(&[part], &mut |s| s.stroke(pts, closed, ls)) {
            return;
        }
    }
    canvas.stroke(pts, closed, ls);
}

fn line_style(st: &ElemStyle) -> Option<LineStyle> {
    let stroke = st.stroke.as_ref()?;
    if st.line_width <= 0.0 {
        return None;
    }
    Some(LineStyle {
        width: st.line_width,
        color: stroke.color(),
        dash: st.dash.clone(),
        cap: st.cap,
    })
}

/// 画一个图元。`fade` 是状态样式（inactive 等）的整体不透明度。
pub fn paint(
    el: &Element,
    st: &ElemStyle,
    kind: &str,
    opts: &Opt,
    view: &ViewPlan,
    canvas: &mut dyn Sink<'_>,
    neighbors: (Option<&Element>, Option<&Element>),
) {
    let grouped = effect_of(st).is_some_and(|fx| canvas.begin_effect(&fx));
    paint_element(el, st, kind, opts, view, canvas, neighbors);
    if grouped {
        canvas.end_effect();
    }
    if kind == "gauge" && opts.get("_part").str() == Some("indicator") {
        paint_gauge_text(opts, view, canvas);
    }
}

/// G 阴影样式：`{prefix}shadowColor` / `shadowBlur` / `shadowOffsetX` / `shadowOffsetY`（前缀非空时首字母大写，
/// 如 `contentShadowBlur`）。与 G 的 canvas 渲染器一样，只有颜色可见且 `shadowBlur > 0` 时才有阴影。
/// `fill_only` 由调用方定（默认 `true`）。
pub fn shadow_of(o: &Opt, prefix: &str) -> Option<Shadow> {
    // 没有前缀时用字面量键（逐图元调用，不分配）。
    let key = |k: &'static str| -> std::borrow::Cow<'static, str> {
        if prefix.is_empty() {
            match k {
                "Blur" => "shadowBlur".into(),
                "Color" => "shadowColor".into(),
                "OffsetX" => "shadowOffsetX".into(),
                _ => "shadowOffsetY".into(),
            }
        } else {
            format!("{prefix}Shadow{k}").into()
        }
    };
    let blur = o.get(&key("Blur")).num().unwrap_or(0.0) as f32;
    if !(blur > 0.0 && blur.is_finite()) {
        return None;
    }
    let color = match o.get(&key("Color")) {
        Opt::Str(s) => match crate::style::parse_paint(s, 1.0)? {
            Paint::Solid(c) => c,
            Paint::Gradient(_) => return None,
        },
        _ => return None,
    };
    if color.a() == 0 {
        return None;
    }
    let off = |k: &'static str| {
        let v = o.get(&key(k)).num().unwrap_or(0.0) as f32;
        if v.is_finite() { v } else { 0.0 }
    };
    Some(Shadow {
        color,
        blur,
        offset: vec2(off("OffsetX"), off("OffsetY")),
        fill_only: true,
    })
}

/// 图元样式的效果（[`Sink::begin_effect`]）：G 的阴影，以及填充与描边都可见、`opacity` < 1 时的透明组
/// （只有一种颜料时整体乘与逐颜料乘相同，不成组）。没有效果时 `None`（不记录任何东西）。
pub fn effect_of(st: &ElemStyle) -> Option<Effect> {
    let visible = |p: &Option<Paint>| p.as_ref().is_some_and(|p| p.color().a() > 0);
    let shadow = shadow_of(&st.opts, "").map(|s| Shadow {
        fill_only: visible(&st.fill),
        ..s
    });
    let opacity = st.opts.get("opacity").num().unwrap_or(1.0) as f32;
    let group = opacity > 0.0
        && opacity < 1.0
        && visible(&st.fill)
        && visible(&st.stroke)
        && st.line_width > 0.0;
    (shadow.is_some() || group).then_some(Effect {
        shadow,
        opacity: if group { opacity } else { 1.0 },
    })
}

/// 仪表盘中心文字（G2 gauge 的 text mark：绘图区 (50%, 60%)，20px、粗 800、#888，`text*` 样式覆盖）。
fn paint_gauge_text(opts: &Opt, view: &ViewPlan, canvas: &mut dyn Sink<'_>) {
    let text = opts.get("_text").str().unwrap_or("");
    if text.is_empty() {
        return;
    }
    let ts = opts.get("_textStyle");
    let plot = view.plot;
    let x = length(ts.get("x"), plot.width()).unwrap_or(plot.width() * 0.5);
    let size = ts.get("fontSize").num().unwrap_or(20.0) as f32;
    let y = length(ts.get("y"), plot.height()).unwrap_or_else(|| {
        let pin = gauge_pin_bottom(opts, view).map(|b| b - plot.min.y);
        let middle = matches!(ts.get("textBaseline"), Opt::Null)
            || ts.get("textBaseline").str() == Some("middle");
        // 多行文字（G2 示例 `得分：…\n占比：…`）按整块居中：用半个块高避开轴心（行距约 1.2 倍字号）。
        let lines = text.lines().count().max(1) as f32;
        let half = size / 2.0 + (lines - 1.0) * size * 1.2 / 2.0;
        gauge_text_y(plot.height(), if middle { pin } else { None }, half)
    });
    let color = ts
        .get("fill")
        .str()
        .and_then(|c| crate::style::parse_paint(c, 1.0))
        .map_or(Color32::from_gray(0x88), |p| p.color())
        .gamma_multiply(
            (ts.get("fillOpacity").num().unwrap_or(1.0) * ts.get("opacity").num().unwrap_or(1.0))
                as f32,
        );
    let weight = ts.get("fontWeight");
    let bold = weight.num().is_none_or(|w| w >= 600.0)
        && !matches!(
            weight.str(),
            Some("normal" | "lighter" | "100" | "200" | "300" | "400")
        );
    let ax = match ts.get("textAlign").str() {
        Some("left" | "start") => 0.0,
        Some("right" | "end") => 1.0,
        _ => 0.5,
    };
    let ay = match ts.get("textBaseline").str() {
        Some("top" | "hanging") => 0.0,
        Some("bottom" | "alphabetic") => 1.0,
        _ => 0.5,
    };
    // 文字阴影（G2 gauge `textShadow*`；GPU 后端画，CPU 路径忽略）。
    let shadow = shadow_of(ts, "").or_else(|| shadow_of(opts.get("style"), "text"));
    let grouped = shadow.is_some_and(|s| {
        canvas.begin_effect(&Effect {
            shadow: Some(s),
            opacity: 1.0,
        })
    });
    canvas.text(
        text,
        plot.min + vec2(x, y),
        size,
        color,
        vec2(ax, ay),
        0.0,
        bold,
    );
    if grouped {
        canvas.end_effect();
    }
}

/// 默认轴心（圆 + 描边）的下沿（画布 px）；自定义或关掉轴心时为 `None`。
fn gauge_pin_bottom(opts: &Opt, view: &ViewPlan) -> Option<f32> {
    let style = opts.get("style");
    if !matches!(style.get("pinShape"), Opt::Null) {
        return None;
    }
    let r = style.get("pinR").num().unwrap_or(10.0) as f32;
    let width = style
        .get("pinLineWidth")
        .num()
        .or_else(|| style.get("lineWidth").num())
        .unwrap_or(4.0) as f32;
    let ((_, cy), _) = view.coord.center();
    Some(cy as f32 + r + width / 2.0)
}

/// 仪表盘数值文字中心的 y（相对绘图区顶）。G2 放在绘图区 60% 高处：按默认 640×480 设计，
/// 文字离圆心约 45px；图矮时 60% 只比圆心低十来 px，文字压在轴心上。这时把文字推到轴心
/// 下沿之下（`pin_bottom` 同样相对绘图区顶），够高的图保持 G2 的位置。
fn gauge_text_y(plot_height: f32, pin_bottom: Option<f32>, half_height: f32) -> f32 {
    const GAP: f32 = 2.0;
    let g2 = plot_height * 0.6;
    pin_bottom.map_or(g2, |b| g2.max(b + GAP + half_height))
}

fn paint_element(
    el: &Element,
    st: &ElemStyle,
    kind: &str,
    opts: &Opt,
    view: &ViewPlan,
    canvas: &mut dyn Sink<'_>,
    neighbors: (Option<&Element>, Option<&Element>),
) {
    if crate::gtree::paint_custom(el, st, kind, opts, view, canvas) {
        return;
    }
    paint_plain(el, st, kind, opts, view, canvas, neighbors);
}

/// [`paint`] 去掉自定义形状（`gtree::paint_custom`）这一步：列式 mark 每个视觉类先用 [`has_custom`]
/// 判断一次，逐项直接走这里（结果相同，省掉逐项的形状查找）。
pub(crate) fn paint_plain(
    el: &Element,
    st: &ElemStyle,
    kind: &str,
    opts: &Opt,
    view: &ViewPlan,
    canvas: &mut dyn Sink<'_>,
    neighbors: (Option<&Element>, Option<&Element>),
) {
    let shape: &str = &el.shape;
    if matches!(shape, "funnel" | "pyramid") && el.points.len() >= 4 {
        return paint_funnel(el, st, view, canvas, neighbors);
    }
    match kind {
        "interval" | "rect" | "range" | "rangeX" | "rangeY" | "cell" | "heatmapCell" => {
            paint_rect_like(el, st, kind, view, canvas)
        }
        "line" | "trail" => paint_line(el, st, opts, view, canvas),
        "area" => paint_area(el, st, opts, view, canvas),
        "point" | "beeswarm" => paint_point(el, st, view, canvas),
        "heatmap" => {
            if let Some(f) = crate::field::heatmap_field(el, opts, view.plot) {
                canvas.field(std::sync::Arc::new(f));
            }
        }
        "text" => paint_text(el, st, view, canvas),
        "lineX" | "lineY" => {
            if let Some(ls) = line_style(st).or_else(|| {
                st.stroke.as_ref().map(|s| LineStyle {
                    width: 1.0,
                    color: s.color(),
                    dash: st.dash.clone(),
                    cap: Cap::Butt,
                })
            }) {
                let pts: Vec<Pos2> = if view.kind.polar {
                    let mut v = Vec::new();
                    view.coord.map_segment(el.norm[0], el.norm[1], &mut v);
                    v.into_iter().map(px).collect()
                } else {
                    el.points.iter().map(|&p| px(p)).collect()
                };
                canvas.stroke(&pts, false, &ls);
            }
        }
        "link" | "connector" => paint_link(el, st, shape, view, canvas),
        "packCircle" => paint_pack_circle(el, st, canvas),
        "vector" => paint_vector(el, st, view, canvas),
        "box" | "boxplot" => paint_box(el, st, view, canvas),
        "image" => paint_image(el, opts, view, canvas),
        "liquid" => crate::liquid::paint(el, opts, view, canvas),
        "polygon" | "density" | "geoPath" | "geoView" | "path" | "shape" | "gauge"
        | "wordCloud" | "treemap" | "partition" | "pack" | "sankey" | "chord" => {
            paint_generic(el, st, kind, view, canvas)
        }
        _ => paint_generic(el, st, kind, view, canvas),
    }
}

/// 长度：数字是 px，`"50%"` 按 `full` 的比例。
fn length(v: &Opt, full: f32) -> Option<f32> {
    match v {
        Opt::Str(t) => t
            .trim()
            .strip_suffix('%')
            .and_then(|p| p.trim().parse::<f32>().ok())
            .map(|p| p / 100.0 * full),
        _ => v.num().map(|n| n as f32),
    }
}

/// G2 image：中心在位置点，宽高取 `style.width / height`（px 或绘图区百分比），缺省为 `size`（32）。
/// 图片还没有时（宿主未提供 / 解码中）画浅色占位框。
fn paint_image(el: &Element, opts: &Opt, view: &ViewPlan, canvas: &mut dyn Sink<'_>) {
    let Some(&p) = el.points.first() else { return };
    let c = px(p);
    if !finite(c) {
        return;
    }
    let style = opts.get("style");
    let has_size = !opts.at("encode.size").is_null()
        || !style.get("size").is_null()
        || !style.get("r").is_null();
    let size = if has_size { el.size as f32 } else { 32.0 };
    let plot = view.plot;
    let w = length(style.get("width"), plot.width()).unwrap_or(size);
    let h = length(style.get("height"), plot.height()).unwrap_or(size);
    let src = el
        .text
        .clone()
        .or_else(|| style.get("src").str().map(str::to_string))
        .unwrap_or_default();
    let r = Rect::from_center_size(c, vec2(w, h));
    let opacity = (el.opacity * style.get("opacity").num().unwrap_or(1.0)) as f32;
    let quad = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    if !canvas.image(&src, quad, opacity) {
        let ls = LineStyle::solid(1.0, Color32::from_gray(200).gamma_multiply(opacity));
        canvas.stroke(&quad, true, &ls);
    }
}

fn paint_generic(
    el: &Element,
    st: &ElemStyle,
    kind: &str,
    view: &ViewPlan,
    canvas: &mut dyn Sink<'_>,
) {
    if let Some(t) = &el.text {
        let _ = t;
        return paint_text(el, st, view, canvas);
    }
    // G2 ribbon（桑基图的带子、和弦图穿过圆心的弦带）：四个角点 + 曲线边。
    if &*el.shape == "ribbon" && el.norm.len() == 4 {
        let pts: Vec<Pos2> =
            termchart::mark::ribbon_polygon(&el.norm, &view.coord, view.kind.polar)
                .into_iter()
                .map(px)
                .filter(|p| finite(*p))
                .collect();
        if let Some(f) = &st.fill {
            fill_styled(canvas, &pts, f, st);
        }
        if let Some(ls) = line_style(st) {
            stroke_styled(canvas, &pts, true, &ls, st);
        }
        return;
    }
    match el.norm.len() {
        0 => {}
        1 => paint_point(el, st, view, canvas),
        2 => paint_link(el, st, "link", view, canvas),
        _ if el.norm.iter().any(|p| p.0.is_nan()) => paint_subpaths(el, st, view, canvas),
        _ => {
            let pts: Vec<Pos2> = if view.kind.polar {
                view.coord
                    .map_polygon(&el.norm)
                    .into_iter()
                    .map(px)
                    .collect()
            } else {
                el.points.iter().map(|&p| px(p)).collect()
            };
            let pts: Vec<Pos2> = pts.into_iter().filter(|p| finite(*p)).collect();
            if let Some(f) = &st.fill {
                fill_styled(canvas, &pts, f, st);
            }
            if let Some(ls) = line_style(st) {
                stroke_styled(canvas, &pts, true, &ls, st);
            }
            let _ = kind;
        }
    }
}

/// 多段路径（geoPath 的 MultiPolygon / MultiLineString）：`norm` 里 `(NaN, 闭合?)` 分段。
/// 闭合段按奇偶规则一起填充（洞、飞地），每段单独描边，开放段不填充。
fn paint_subpaths(el: &Element, st: &ElemStyle, view: &ViewPlan, canvas: &mut dyn Sink<'_>) {
    let mut parts: Vec<(bool, Vec<Pos2>)> = Vec::new();
    for (i, &n) in el.norm.iter().enumerate() {
        if n.0.is_nan() {
            parts.push((n.1 != 0.0, Vec::new()));
            continue;
        }
        let p = if view.kind.polar {
            px(view.coord.map(n))
        } else {
            match el.points.get(i) {
                Some(&p) => px(p),
                None => continue,
            }
        };
        if !finite(p) {
            continue;
        }
        match parts.last_mut() {
            Some(last) => last.1.push(p),
            None => parts.push((false, vec![p])),
        }
    }
    if let Some(f) = &st.fill {
        let rings: Vec<Vec<Pos2>> = parts
            .iter()
            .filter(|(closed, pts)| *closed && pts.len() >= 3)
            .map(|(_, pts)| pts.clone())
            .collect();
        match f {
            Paint::Solid(c) => {
                let c = *c;
                let painted = st.fill_gpu.as_ref().is_some_and(|fx| {
                    let mut bbox = Rect::NOTHING;
                    for r in &rings {
                        for p in r {
                            bbox.extend_with(*p);
                        }
                    }
                    let part = PaintPart {
                        geom: PaintGeom::Rings {
                            rings: rings.clone(),
                            color: c,
                        },
                        fill: Some(fx.clone()),
                        bbox,
                    };
                    canvas.painted(&[part], &mut |s| s.fill_rings(&rings, c))
                });
                if !painted {
                    canvas.fill_rings(&rings, c);
                }
            }
            Paint::Gradient(_) => {
                for r in &rings {
                    fill_paint(canvas, r, f);
                }
            }
        }
    }
    if let Some(ls) = line_style(st) {
        for (closed, pts) in &parts {
            if pts.len() >= 2 {
                canvas.stroke(pts, *closed, &ls);
            }
        }
    }
}

/// 矩形类：直角坐标画（圆角）矩形，极坐标画扇形 / 扇环。
fn paint_rect_like(
    el: &Element,
    st: &ElemStyle,
    kind: &str,
    view: &ViewPlan,
    canvas: &mut dyn Sink<'_>,
) {
    if el.norm.len() < 4 {
        return paint_generic(el, st, kind, view, canvas);
    }
    let hollow = &*el.shape == "hollow";
    if view.kind.polar {
        let pts: Vec<Pos2> = view
            .coord
            .map_polygon(&el.norm)
            .into_iter()
            .map(px)
            .filter(|p| finite(*p))
            .collect();
        let ls = line_style(st);
        // GPU 后端：实色填充 + 实线描边的扇形用扇形 SDF 画（CPU 路径不认领，照旧画多边形）。
        let fill = if hollow { None } else { st.fill.as_ref() };
        let ((cx, cy), _) = view.coord.center();
        let center = pos2(cx as f32, cy as f32);
        // 渐变 / 图案（填充或描边）：GPU 用扇形 SDF 逐像素着色，CPU 照旧画多边形（渐变按网格顶点色、图案按代表色）。
        let fill_fx = fill.and_then(|f| GpuFill::of(Some(f), st.fill_gpu.as_ref()));
        let stroke_fx = ls.as_ref().and_then(|_| stroke_fill(st));
        if (fill_fx.is_some() || stroke_fx.is_some())
            && let Some((r0, r1, a0, a1)) = sector_of(&pts, center)
        {
            let bbox = Rect::from_points(&pts);
            let outline = ls
                .as_ref()
                .filter(|l| stroke_fx.is_some() || !l.dash.is_empty());
            let sector = Sector {
                center,
                r0,
                r1,
                a0,
                a1,
                corner: st
                    .radius
                    .iter()
                    .copied()
                    .fold(f32::INFINITY, f32::min)
                    .max(0.0),
                fill: fill.map(Paint::color),
                stroke: ls
                    .as_ref()
                    .filter(|_| outline.is_none())
                    .map(|l| (l.width, l.color)),
            };
            let mut parts = vec![PaintPart {
                geom: PaintGeom::Sector(sector),
                fill: fill_fx,
                bbox,
            }];
            if let Some(l) = outline {
                parts.push(PaintPart {
                    geom: PaintGeom::Stroke {
                        pts: pts.clone(),
                        closed: true,
                        style: l.clone(),
                    },
                    fill: stroke_fx,
                    bbox,
                });
            }
            let mut cpu = |s: &mut dyn Sink<'_>| {
                if let Some(f) = fill {
                    fill_paint(s, &pts, f);
                }
                if let Some(ls) = &ls {
                    s.stroke(&pts, true, ls);
                }
            };
            if !canvas.painted(&parts, &mut cpu) {
                cpu(canvas);
            }
            return;
        }
        if !matches!(fill, Some(Paint::Gradient(_)))
            && ls.as_ref().is_none_or(|l| l.dash.is_empty())
            && let Some((r0, r1, a0, a1)) = sector_of(&pts, center)
        {
            let sector = Sector {
                center,
                r0,
                r1,
                a0,
                a1,
                corner: st
                    .radius
                    .iter()
                    .copied()
                    .fold(f32::INFINITY, f32::min)
                    .max(0.0),
                fill: fill.map(Paint::color),
                stroke: ls.as_ref().map(|l| (l.width, l.color)),
            };
            if canvas.sector(&sector, &pts, ls.as_ref()) {
                return;
            }
        }
        if let Some(f) = fill {
            fill_styled(canvas, &pts, f, st);
        }
        if let Some(ls) = ls {
            stroke_styled(canvas, &pts, true, &ls, st);
        }
        return;
    }
    if &*el.shape == "funnel" || &*el.shape == "pyramid" {
        return paint_generic(el, st, kind, view, canvas);
    }
    let pts: Vec<Pos2> = el.points.iter().map(|&p| px(p)).collect();
    if pts.iter().any(|p| !finite(*p)) {
        return;
    }
    let mut r = Rect::from_points(&pts);
    // inset（G2 `insetLeft` …）。
    let [il, it, ir, ib] = st.inset;
    r = Rect::from_min_max(r.min + vec2(il, it), r.max - vec2(ir, ib));
    // minWidth / maxWidth / minHeight（沿带方向）。
    let o = &st.opts;
    let transposed = view.kind.transposed;
    if kind == "interval" {
        let (min_w, max_w, min_h) = (
            o.get("minWidth").num().map(|v| v as f32),
            o.get("maxWidth").num().map(|v| v as f32),
            o.get("minHeight").num().map(|v| v as f32),
        );
        if !transposed {
            let w = r.width();
            let nw = w
                .max(min_w.unwrap_or(f32::MIN))
                .min(max_w.unwrap_or(f32::MAX));
            if nw != w {
                let c = r.center().x;
                r = Rect::from_min_max(pos2(c - nw / 2.0, r.min.y), pos2(c + nw / 2.0, r.max.y));
            }
            if let Some(mh) = min_h
                && r.height() < mh
            {
                r.min.y = r.max.y - mh;
            }
        } else {
            let h = r.height();
            let nh = h
                .max(min_w.unwrap_or(f32::MIN))
                .min(max_w.unwrap_or(f32::MAX));
            if nh != h {
                let c = r.center().y;
                r = Rect::from_min_max(pos2(r.min.x, c - nh / 2.0), pos2(r.max.x, c + nh / 2.0));
            }
            if let Some(mh) = min_h
                && r.width() < mh
            {
                r.max.x = r.min.x + mh;
            }
        }
    }
    if (r.width() <= 0.0 || r.height() <= 0.0) && r.width() <= 0.0 && r.height() <= 0.0 {
        return;
    }
    // 圆角：G2 的顶边是值那一端（转置时顺时针转 90°）。值为负（柱子朝下）时上下互换。
    let mut radius = st.radius;
    if transposed {
        radius = [radius[3], radius[0], radius[1], radius[2]];
    }
    let fill = if hollow { None } else { st.fill.as_ref() };
    let stroke = line_style(st).map(|l| (l.width, l.color));
    // 渐变 / 图案（填充或描边）：GPU 用圆角矩形 SDF 逐像素着色（描边是渐变时另加一条闭合折线），
    // CPU 照旧（渐变按网格顶点色画多边形、图案画代表色）。
    if let Some(f) = fill {
        let fill_fx = GpuFill::of(Some(f), st.fill_gpu.as_ref());
        let stroke_fx = line_style(st).and_then(|_| stroke_fill(st));
        if fill_fx.is_some() || stroke_fx.is_some() {
            let outline = line_style(st).filter(|_| {
                stroke_fx.is_some() || !st.dash.is_empty() || matches!(f, Paint::Gradient(_))
            });
            let mut parts = vec![PaintPart {
                geom: PaintGeom::Rect {
                    rect: r,
                    radius,
                    fill: f.color(),
                    stroke: stroke.filter(|_| outline.is_none()),
                },
                fill: fill_fx,
                bbox: r,
            }];
            if let Some(ls) = outline {
                let pts = if matches!(f, Paint::Solid(_)) && radius == [0.0; 4] {
                    rect_pts(r)
                } else {
                    rounded_rect_pts(r, radius)
                };
                parts.push(PaintPart {
                    geom: PaintGeom::Stroke {
                        pts,
                        closed: true,
                        style: ls,
                    },
                    fill: stroke_fx,
                    bbox: r,
                });
            }
            let mut cpu =
                |s: &mut dyn Sink<'_>| paint_rect_cpu(s, r, radius, fill, stroke, st, hollow);
            if !canvas.painted(&parts, &mut cpu) {
                cpu(canvas);
            }
            return;
        }
    }
    paint_rect_cpu(canvas, r, radius, fill, stroke, st, hollow);
}

/// 直角坐标矩形的 CPU 画法（[`paint_rect_like`]；GPU 着色时也是 [`Sink::painted`] 的 CPU 图元）。
fn paint_rect_cpu(
    canvas: &mut dyn Sink<'_>,
    r: Rect,
    radius: [f32; 4],
    fill: Option<&Paint>,
    stroke: Option<(f32, Color32)>,
    st: &ElemStyle,
    hollow: bool,
) {
    match fill {
        Some(Paint::Solid(c)) => {
            if st.dash.is_empty() {
                canvas.rect(r, radius, Some(*c), stroke);
            } else {
                canvas.rect(r, radius, Some(*c), None);
                if let Some(ls) = line_style(st) {
                    canvas.stroke(&rect_pts(r), true, &ls);
                }
            }
        }
        Some(Paint::Gradient(g)) => {
            canvas.fill_gradient(&rounded_rect_pts(r, radius), g);
            if let Some(ls) = line_style(st) {
                canvas.stroke(&rounded_rect_pts(r, radius), true, &ls);
            }
        }
        None => {
            if let Some(ls) = line_style(st).or_else(|| {
                hollow.then(|| LineStyle {
                    width: 2.0,
                    color: st.stroke.as_ref().map_or(Color32::GRAY, Paint::color),
                    dash: st.dash.clone(),
                    cap: Cap::Butt,
                })
            }) {
                let inset = ls.width / 2.0;
                let rr = r.shrink(inset.min(r.width() / 2.0).min(r.height() / 2.0));
                canvas.stroke(&rounded_rect_pts(rr, radius), true, &ls);
            }
        }
    }
}

/// 极坐标 interval 的多边形是不是一个扇形 / 扇环：返回（内半径、外半径、起始角、终止角）。
/// 半径取到圆心距离的最小 / 最大值，角度沿多边形展开取范围；面积与扇形公式相差超过 1% 时不是
/// （鱼眼、螺旋等非标准极坐标），返回 `None`，照旧画多边形。
pub fn sector_of(pts: &[Pos2], c: Pos2) -> Option<(f32, f32, f32, f32)> {
    if pts.len() < 3 {
        return None;
    }
    let (mut r0, mut r1) = (f32::INFINITY, 0.0f32);
    for p in pts {
        let r = (*p - c).length();
        r0 = r0.min(r);
        r1 = r1.max(r);
    }
    if !(r1 > 0.5 && r1.is_finite()) || r1 - r0 < 1e-3 {
        return None;
    }
    let eps = r1 * 1e-3 + 1e-3;
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    let mut prev: Option<f32> = None;
    for p in pts {
        let d = *p - c;
        if d.length() < eps {
            continue;
        }
        let mut a = d.y.atan2(d.x);
        if let Some(q) = prev {
            while a - q > PI {
                a -= 2.0 * PI;
            }
            while a - q < -PI {
                a += 2.0 * PI;
            }
        }
        prev = Some(a);
        lo = lo.min(a);
        hi = hi.max(a);
    }
    let span = hi - lo;
    if span.is_nan() || span <= 1e-4 {
        return None;
    }
    let mut area = 0.0f64;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        area += f64::from(a.x - c.x) * f64::from(b.y - c.y)
            - f64::from(b.x - c.x) * f64::from(a.y - c.y);
    }
    let area = (area / 2.0).abs();
    let span = if span > 2.0 * PI - 1e-3 {
        2.0 * PI
    } else {
        span
    };
    let expect =
        0.5 * f64::from(span) * (f64::from(r1) * f64::from(r1) - f64::from(r0) * f64::from(r0));
    if (area - expect).abs() > expect * 0.01 + 0.5 {
        return None;
    }
    Some((r0, r1, lo, lo + span))
}

fn rect_pts(r: Rect) -> Vec<Pos2> {
    vec![
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
}

/// 圆角矩形的轮廓点（左上、右上、右下、左下）。
pub fn rounded_rect_pts(r: Rect, radius: [f32; 4]) -> Vec<Pos2> {
    let max = r.width().min(r.height()) / 2.0;
    let rad: Vec<f32> = radius.iter().map(|v| v.clamp(0.0, max)).collect();
    if rad.iter().all(|v| *v <= 0.0) {
        return rect_pts(r);
    }
    let mut out = Vec::new();
    let corner = |out: &mut Vec<Pos2>, c: Pos2, rr: f32, a0: f32| {
        if rr <= 0.0 {
            out.push(pos2(c.x, c.y));
        } else {
            path::arc(out, c, rr, a0, a0 + PI / 2.0);
        }
    };
    corner(
        &mut out,
        pos2(r.min.x + rad[0], r.min.y + rad[0]),
        rad[0],
        PI,
    );
    corner(
        &mut out,
        pos2(r.max.x - rad[1], r.min.y + rad[1]),
        rad[1],
        -PI / 2.0,
    );
    corner(
        &mut out,
        pos2(r.max.x - rad[2], r.max.y - rad[2]),
        rad[2],
        0.0,
    );
    corner(
        &mut out,
        pos2(r.min.x + rad[3], r.max.y - rad[3]),
        rad[3],
        PI / 2.0,
    );
    out
}

/// 折线的曲线类型（G2：smooth 在极坐标用闭合 Catmull-Rom，转置用 monotoneY）。
fn curve_of(shape: &str, view: &ViewPlan) -> Curve {
    match shape {
        "smooth" => {
            if view.kind.polar {
                Curve::CatmullRomClosed
            } else if view.kind.transposed {
                Curve::MonotoneY
            } else {
                Curve::MonotoneX
            }
        }
        "hv" => Curve::Step(1.0),
        "vh" => Curve::Step(0.0),
        "hvh" => Curve::Step(0.5),
        _ => Curve::Linear,
    }
}

/// 把一个系列按缺失值切成连续段（`connect` 时跨过缺失值）。
fn segments(points: &[Pos2]) -> Vec<Vec<Pos2>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for &p in points {
        if finite(p) {
            cur.push(p);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn mapped_series(el: &Element, view: &ViewPlan, close: bool) -> Vec<Pos2> {
    if view.kind.polar {
        // 先映射点，再直线连接（与 G2 radial 曲线一致）；闭合时补首点。
        let mut v: Vec<Pos2> = el.norm.iter().map(|&p| px(view.coord.map(p))).collect();
        if close && v.len() > 2 && finite(v[0]) {
            v.push(v[0]);
        }
        v
    } else {
        el.points.iter().map(|&p| px(p)).collect()
    }
}

fn paint_line(
    el: &Element,
    st: &ElemStyle,
    opts: &Opt,
    view: &ViewPlan,
    canvas: &mut dyn Sink<'_>,
) {
    let shape: &str = &el.shape;
    let close = view.kind.polar
        && !view.kind.helix
        && opts.get("closed").bool() != Some(false)
        && view.coord.full_turn();
    let curve = curve_of(shape, view);
    let pts = mapped_series(el, view, close && curve != Curve::CatmullRomClosed);
    let Some(mut ls) = line_style(st) else { return };
    if shape == "trail" && !el.point_sizes.is_empty() {
        return paint_trail(el, &pts, st, canvas);
    }
    let connect = st.opts.get("connect").bool() == Some(true);
    let segs = if connect {
        vec![
            pts.iter()
                .copied()
                .filter(|p| finite(*p))
                .collect::<Vec<_>>(),
        ]
    } else {
        segments(&pts)
    };
    // 缺失值连接线（connectStroke / connectLineDash）。
    if !connect && st.opts.get("connect").bool() == Some(true) {
        let _ = 0;
    }
    let gradient = !el.point_colors.is_empty();
    for seg in segs {
        let line = if curve == Curve::CatmullRomClosed {
            if close {
                path::curve(&seg, curve)
            } else {
                path::curve(&seg, Curve::MonotoneX)
            }
        } else {
            path::curve(&seg, curve)
        };
        if gradient {
            // 线的渐变：按点颜色逐段着色（G2 `style.gradient`）。
            let n = el.point_colors.len().max(2);
            let total = line.len().max(2);
            for (i, w) in line.windows(2).enumerate() {
                let t = i as f32 / (total - 1) as f32;
                let k = ((t * (n - 1) as f32).round() as usize).min(n - 1);
                ls.color = crate::theme::rgba(
                    el.point_colors[k],
                    f64::from(
                        st.stroke
                            .as_ref()
                            .map_or(1.0, |s| f32::from(s.color().a()) / 255.0),
                    ),
                );
                canvas.stroke(w, false, &ls);
            }
        } else if let Some(Paint::Gradient(g)) = &st.stroke {
            let bbox = Rect::from_points(&line);
            // GPU：整条线逐像素查渐变（连接处是斜接）；CPU：每段按中点取色（与之前相同）。
            let part = PaintPart {
                geom: PaintGeom::Stroke {
                    pts: line.clone(),
                    closed: false,
                    style: ls.clone(),
                },
                fill: Some(GpuFill::gradient(g)),
                bbox,
            };
            let mut seg_style = ls.clone();
            let mut cpu = |s: &mut dyn Sink<'_>| {
                for w in line.windows(2) {
                    seg_style.color = g.color(bbox, w[0].lerp(w[1], 0.5));
                    s.stroke(w, false, &seg_style);
                }
            };
            if !canvas.painted(&[part], &mut cpu) {
                cpu(canvas);
            }
        } else {
            stroke_styled(canvas, &line, false, &ls, st);
        }
    }
}

/// trail：线宽随点变化（沿法线偏移的填充多边形）。
fn paint_trail(el: &Element, pts: &[Pos2], st: &ElemStyle, canvas: &mut dyn Sink<'_>) {
    let n = pts.len().min(el.point_sizes.len());
    if n < 2 {
        return;
    }
    let color = st
        .fill
        .as_ref()
        .or(st.stroke.as_ref())
        .map_or(Color32::GRAY, Paint::color);
    let half: Vec<f32> = el.point_sizes[..n]
        .iter()
        .map(|s| *s as f32 / 2.0)
        .collect();
    let mut cpu = |s: &mut dyn Sink<'_>| {
        if !s.trail(&pts[..n], &half, color) {
            draw_trail(s, &pts[..n], &half, color);
        }
    };
    // 渐变 / 图案（与颜色取同一个颜料：先填充后描边）：GPU 整条 trail 逐像素着色；CPU 路径照旧画代表色
    // （梯形 + 圆分块填充没有简单的渐变网格，CPU 输出逐字节不变）。
    let fx = match &st.fill {
        Some(f) => GpuFill::of(Some(f), st.fill_gpu.as_ref()),
        None => stroke_fill(st),
    };
    if let Some(fx) = fx {
        // 参照包围盒取整条 trail 的外轮廓（各点按半宽外扩），与 G 按图形包围盒算渐变一致。
        let bbox = pts[..n]
            .iter()
            .zip(&half)
            .filter(|(p, _)| finite(**p))
            .fold(Rect::NOTHING, |r, (p, w)| {
                r.union(Rect::from_center_size(*p, vec2(2.0 * w, 2.0 * w)))
            });
        let part = PaintPart {
            geom: PaintGeom::Trail {
                pts: pts[..n].to_vec(),
                half_widths: half.clone(),
                color,
            },
            fill: Some(fx),
            bbox,
        };
        if canvas.painted(&[part], &mut cpu) {
            return;
        }
    }
    cpu(canvas);
}

/// trail 的 CPU 画法（[`Prim::Trail`](crate::scene::Prim::Trail) 重放时也用它）：每段一个梯形（两端按各自半宽
/// 沿法线展开），段终点一个圆，第一段另加起点的圆。非有限的端点跳过这一段。
pub fn draw_trail(canvas: &mut dyn Sink<'_>, pts: &[Pos2], half_widths: &[f32], color: Color32) {
    let n = pts.len().min(half_widths.len());
    for i in 0..n.saturating_sub(1) {
        let (a, b) = (pts[i], pts[i + 1]);
        if !finite(a) || !finite(b) {
            continue;
        }
        let d = (b - a).normalized();
        let nrm = vec2(-d.y, d.x);
        let (wa, wb) = (half_widths[i], half_widths[i + 1]);
        canvas.fill(
            &[a + nrm * wa, b + nrm * wb, b - nrm * wb, a - nrm * wa],
            color,
        );
        // G2 trail 每段两端都是圆头。
        if i == 0 {
            canvas.circle(a, wa, Some(color), None);
        }
        canvas.circle(b, wb, Some(color), None);
    }
}

fn paint_area(
    el: &Element,
    st: &ElemStyle,
    opts: &Opt,
    view: &ViewPlan,
    canvas: &mut dyn Sink<'_>,
) {
    let n = el.norm.len() / 2;
    if n < 1 {
        return;
    }
    let shape: &str = &el.shape;
    let curve = curve_of(shape, view);
    let close = view.kind.polar && view.coord.full_turn();
    let map = |p: (f64, f64)| px(view.coord.map(p));
    let top: Vec<Pos2> = el.norm[..n].iter().map(|&p| map(p)).collect();
    let bottom: Vec<Pos2> = el.norm[n..].iter().map(|&p| map(p)).collect();
    // 按缺失值切段，每段单独成一块。
    let mut start = 0;
    while start < n {
        while start < n && !(finite(top[start]) && finite(bottom[start])) {
            start += 1;
        }
        let mut end = start;
        while end < n && finite(top[end]) && finite(bottom[end]) {
            end += 1;
        }
        if end > start {
            let mut t: Vec<Pos2> = top[start..end].to_vec();
            let mut b: Vec<Pos2> = bottom[start..end].to_vec();
            if close && start == 0 && end == n && n > 2 {
                t.push(t[0]);
                b.push(b[0]);
            }
            let c = if curve == Curve::CatmullRomClosed {
                Curve::Linear
            } else {
                curve
            };
            let tc = path::curve(&t, c);
            let mut bc = path::curve(&b, c);
            let grad = (el.point_colors.len() == n)
                .then(|| area_gradient(&top[start..end], &el.point_colors[start..end]))
                .flatten();
            if let (Some(grad), Some(f)) = (&grad, &st.fill)
                && tc.len() == bc.len()
            {
                // G2 `style.gradient`：沿 x 的线性渐变，每个数据点一个色标。按相邻点切成四边形，
                // 顶点颜色线性插值（整块三角化会跨过很远的点）。
                let alpha = f64::from(f.color().a()) / 255.0;
                let col = |p: Pos2| crate::theme::rgba(grad.at(p), alpha);
                for i in 0..tc.len() - 1 {
                    canvas.fill_with(&[tc[i], tc[i + 1], bc[i + 1], bc[i]], &col);
                }
                if let Some(ls) = line_style(st) {
                    canvas.stroke(&tc, false, &ls);
                }
                continue_after(&mut start, end);
                continue;
            }
            bc.reverse();
            let mut poly = tc.clone();
            poly.extend(bc);
            if let Some(f) = &st.fill {
                fill_styled(canvas, &poly, f, st);
            }
            if let Some(ls) = line_style(st) {
                stroke_styled(canvas, &tc, false, &ls, st);
            }
        }
        start = end.max(start + 1);
    }
    let _ = opts;
}

fn continue_after(start: &mut usize, end: usize) {
    *start = end.max(*start + 1);
}

/// 面积的 x 向渐变：数据点在首尾连线上的投影位置作色标。
struct AreaGradient {
    origin: Pos2,
    dir: Vec2,
    stops: Vec<(f32, Rgb)>,
}

impl AreaGradient {
    fn at(&self, p: Pos2) -> Rgb {
        let t = (p - self.origin).dot(self.dir);
        let i = self.stops.partition_point(|s| s.0 < t);
        if i == 0 {
            return self.stops[0].1;
        }
        if i == self.stops.len() {
            return self.stops[i - 1].1;
        }
        let ((t0, a), (t1, b)) = (self.stops[i - 1], self.stops[i]);
        let k = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
        let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * k).round() as u8;
        Rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
    }
}

fn area_gradient(top: &[Pos2], colors: &[Rgb]) -> Option<AreaGradient> {
    let (first, last) = (*top.first()?, *top.last()?);
    let d = last - first;
    let len2 = d.length_sq();
    if top.len() < 2 || len2 < 1e-6 || !finite(first) || !finite(last) {
        return None;
    }
    let dir = d / len2;
    let mut stops: Vec<(f32, Rgb)> = top
        .iter()
        .zip(colors)
        .filter(|(p, _)| finite(**p))
        .map(|(&p, &c)| ((p - first).dot(dir), c))
        .collect();
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    Some(AreaGradient {
        origin: first,
        dir,
        stops,
    })
}

/// G2 点符号（`utils/marker.ts`）。`r` 是半径；`lw` 是描边类符号的线宽。
pub fn symbol(canvas: &mut dyn Sink<'_>, name: &str, c: Pos2, r: f32, color: Color32, lw: f32) {
    // 填充类符号不描边（描边会让符号变大）；线类、hollow 只描边。
    let stroked = name.starts_with("hollow")
        || matches!(
            name,
            "line"
                | "cross"
                | "tick"
                | "plus"
                | "hyphen"
                | "dot"
                | "dash"
                | "smooth"
                | "hv"
                | "vh"
                | "hvh"
                | "vhv"
        );
    if stroked {
        symbol_styled(canvas, name, c, r, None, Some((lw, color)));
    } else {
        symbol_styled(canvas, name, c, r, Some(color), None);
    }
}

/// 符号：填充色与描边分开（hollow 只描边，线类只描边）。
pub fn symbol_styled(
    canvas: &mut dyn Sink<'_>,
    name: &str,
    c: Pos2,
    r: f32,
    fill: Option<Color32>,
    stroke: Option<(f32, Color32)>,
) {
    let (x, y) = (c.x, c.y);
    let hollow = name.starts_with("hollow");
    let base = name.trim_start_matches("hollow");
    let base = if base.is_empty() { "point" } else { base };
    let stroke_color = stroke.map(|s| s.1).or(fill).unwrap_or(Color32::GRAY);
    let width = stroke.map_or(1.0, |s| s.0).max(0.0);
    let line_shape = match base {
        "line" => Some(MarkerShape::Line),
        "cross" => Some(MarkerShape::Cross),
        "tick" => Some(MarkerShape::Tick),
        "plus" => Some(MarkerShape::Plus),
        "hyphen" | "dot" | "dash" => Some(MarkerShape::Hyphen),
        _ => None,
    };
    if let Some(shape) = line_shape {
        let marker = Marker {
            shape,
            center: c,
            radius: r,
            fill: None,
            stroke: Some((width.max(1.0), stroke_color)),
            paint: 0,
        };
        draw_marker(canvas, &marker);
        return;
    }
    match base {
        "smooth" => {
            let mut pts = Vec::new();
            path::arc(&mut pts, pos2(x - r / 2.0, y), r / 2.0, PI, 2.0 * PI);
            path::arc(&mut pts, pos2(x + r / 2.0, y), r / 2.0, PI, 0.0);
            canvas.stroke(&pts, false, &LineStyle::solid(width.max(1.0), stroke_color));
            return;
        }
        "hv" | "vh" | "hvh" | "vhv" => {
            let pts = match base {
                "hv" => vec![
                    pos2(x - r - 1.0, y - 2.5),
                    pos2(x, y - 2.5),
                    pos2(x, y + 2.5),
                    pos2(x + r + 1.0, y + 2.5),
                ],
                "vh" => vec![
                    pos2(x - r - 1.0, y + 2.5),
                    pos2(x, y + 2.5),
                    pos2(x, y - 2.5),
                    pos2(x + r + 1.0, y - 2.5),
                ],
                "hvh" => vec![
                    pos2(x - (r + 1.0), y + 2.5),
                    pos2(x - r / 2.0, y + 2.5),
                    pos2(x - r / 2.0, y - 2.5),
                    pos2(x + r / 2.0, y - 2.5),
                    pos2(x + r / 2.0, y + 2.5),
                    pos2(x + r + 1.0, y + 2.5),
                ],
                _ => vec![
                    pos2(x - 5.0, y + 2.5),
                    pos2(x - 5.0, y),
                    pos2(x, y),
                    pos2(x, y - 3.0),
                    pos2(x, y + 3.0),
                    pos2(x + 6.5, y + 3.0),
                ],
            };
            canvas.stroke(&pts, false, &LineStyle::solid(width.max(1.0), stroke_color));
            return;
        }
        _ => {}
    }
    let shape = match base.to_ascii_lowercase().as_str() {
        "square" | "rect" => MarkerShape::Square,
        "diamond" => MarkerShape::Diamond,
        "triangle" => MarkerShape::Triangle,
        "triangledown" => MarkerShape::TriangleDown,
        "hexagon" => MarkerShape::Hexagon,
        "bowtie" => MarkerShape::Bowtie,
        _ => MarkerShape::Circle,
    };
    // hollow 只描边（至少 1px）；实心的描边宽度为 0 时不描。
    let (fill, stroke) = if hollow {
        (None, Some((width.max(1.0), stroke_color)))
    } else {
        (fill, stroke.filter(|s| s.0 > 0.0))
    };
    let marker = Marker {
        shape,
        center: c,
        radius: r,
        fill,
        stroke,
        paint: 0,
    };
    draw_marker(canvas, &marker);
}

/// 画一个点标记：`sink` 能直接记录（[`Sink::marker`]）就交给它，否则按多边形 / 圆 / 线段画（CPU 路径）。
pub fn draw_marker(canvas: &mut dyn Sink<'_>, m: &Marker) {
    if canvas.marker(m) {
        return;
    }
    let (c, r) = (m.center, m.radius);
    let (x, y) = (c.x, c.y);
    if m.shape.is_line() {
        let ls: Vec<[Pos2; 2]> = match m.shape {
            MarkerShape::Line => vec![[pos2(x, y + r), pos2(x, y - r)]],
            MarkerShape::Cross => vec![
                [pos2(x - r, y - r), pos2(x + r, y + r)],
                [pos2(x + r, y - r), pos2(x - r, y + r)],
            ],
            MarkerShape::Tick => vec![
                [pos2(x - r / 2.0, y - r), pos2(x + r / 2.0, y - r)],
                [pos2(x, y - r), pos2(x, y + r)],
                [pos2(x - r / 2.0, y + r), pos2(x + r / 2.0, y + r)],
            ],
            MarkerShape::Plus => vec![
                [pos2(x - r, y), pos2(x + r, y)],
                [pos2(x, y - r), pos2(x, y + r)],
            ],
            _ => vec![[pos2(x - r, y), pos2(x + r, y)]],
        };
        let (w, color) = m.stroke.unwrap_or((1.0, Color32::GRAY));
        let style = LineStyle::solid(w, color);
        for l in ls {
            canvas.line(l[0], l[1], &style);
        }
        return;
    }
    match marker_polygon(m.shape, c, r) {
        Some(pts) => {
            if let Some(f) = m.fill {
                canvas.fill(&pts, f);
            }
            if let Some((w, col)) = m.stroke {
                canvas.stroke(&pts, true, &LineStyle::solid(w, col));
            }
        }
        None => canvas.circle(c, r, m.fill, m.stroke),
    }
}

/// 多边形标记的顶点（圆、线类为 `None`）。GPU 的 SDF（`gpu/points.wgsl`）用同样的顶点。
pub fn marker_polygon(shape: MarkerShape, c: Pos2, r: f32) -> Option<Vec<Pos2>> {
    let (x, y) = (c.x, c.y);
    Some(match shape {
        MarkerShape::Square => vec![
            pos2(x - r, y - r),
            pos2(x + r, y - r),
            pos2(x + r, y + r),
            pos2(x - r, y + r),
        ],
        MarkerShape::Diamond => {
            let hr = r * 0.618;
            vec![
                pos2(x - hr, y),
                pos2(x, y - r),
                pos2(x + hr, y),
                pos2(x, y + r),
            ]
        }
        MarkerShape::Triangle => {
            let d = r * (PI / 3.0).sin();
            vec![pos2(x - r, y + d), pos2(x, y - d), pos2(x + r, y + d)]
        }
        MarkerShape::TriangleDown => {
            let d = r * (PI / 3.0).sin();
            vec![pos2(x - r, y - d), pos2(x + r, y - d), pos2(x, y + d)]
        }
        MarkerShape::Hexagon => {
            let dx = r / 2.0 * 3f32.sqrt();
            vec![
                pos2(x, y - r),
                pos2(x + dx, y - r / 2.0),
                pos2(x + dx, y + r / 2.0),
                pos2(x, y + r),
                pos2(x - dx, y + r / 2.0),
                pos2(x - dx, y - r / 2.0),
            ]
        }
        MarkerShape::Bowtie => {
            let d = r - 1.5;
            vec![
                pos2(x - r, y - d),
                pos2(x + r, y + d),
                pos2(x + r, y - d),
                pos2(x - r, y + d),
            ]
        }
        _ => return None,
    })
}

/// pack 的圆：几何是圆的左、右、上、下四个点（termchart `packCircle`）。
fn paint_pack_circle(el: &Element, st: &ElemStyle, canvas: &mut dyn Sink<'_>) {
    let [l, r, t, b] = match el.points.as_slice() {
        [l, r, t, b, ..] => [*l, *r, *t, *b].map(px),
        _ => return,
    };
    let c = pos2((l.x + r.x) / 2.0, (t.y + b.y) / 2.0);
    let radius = (r.x - l.x) / 2.0;
    if !finite(c) || !radius.is_finite() {
        return;
    }
    let fill = st.fill.as_ref().map(Paint::color);
    let stroke = st
        .stroke
        .as_ref()
        .filter(|_| st.line_width > 0.0)
        .map(|s| (st.line_width, s.color()));
    canvas.circle(c, radius, fill, stroke);
}

/// 图元会不会被自定义形状（`gtree::paint_custom`）接管，或者要看相邻图元（funnel / pyramid）：
/// 这样的视觉类不走列式快路径。
pub(crate) fn has_custom(el: &Element, kind: &str) -> bool {
    matches!(kind, "gauge" | "shape")
        || el.shape.is_empty()
        || matches!(&*el.shape, "funnel" | "pyramid")
        || termchart::shape::lookup(&format!("{kind}.{}", el.shape)).is_some()
}

fn paint_point(el: &Element, st: &ElemStyle, view: &ViewPlan, canvas: &mut dyn Sink<'_>) {
    let Some(&p) = el.points.first() else { return };
    let c = if view.kind.polar {
        px(view.coord.map(el.norm[0]))
    } else {
        px(p)
    };
    if !finite(c) {
        return;
    }
    // G2：`r = size 通道 || style.r || 主题 r`——build_elements 已按这个顺序算进 el.size。
    let r = (el.size as f32).max(0.0);
    let shape: &str = &el.shape;
    let shape = match shape {
        "point" | "circle" => "point",
        "hollow" | "hollowCircle" => "hollowPoint",
        s => s,
    };
    // 渐变 / 图案填充的点：GPU 按标记轮廓逐像素着色（`Sink::painted`），CPU 路径照旧画代表色。
    if let Some(gf) = GpuFill::of(st.fill.as_ref(), st.fill_gpu.as_ref())
        && r > 0.0
        && let Some(parts) = painted_point(shape, c, r, st, gf)
        && canvas.painted(&parts, &mut |s| point_symbol(s, shape, c, r, st))
    {
        return;
    }
    point_symbol(canvas, shape, c, r, st);
}

/// 渐变 / 图案填充的点的着色几何（填充轮廓 + 实色描边）；不填充的形状（线类、hollow）为 `None`。
fn painted_point(
    shape: &str,
    c: Pos2,
    r: f32,
    st: &ElemStyle,
    fill: std::sync::Arc<GpuFill>,
) -> Option<Vec<PaintPart>> {
    let line_like = matches!(
        shape,
        "plus"
            | "cross"
            | "line"
            | "tick"
            | "hyphen"
            | "dot"
            | "dash"
            | "smooth"
            | "hv"
            | "vh"
            | "hvh"
            | "vhv"
    );
    let explicit_fill = st.opts.get("fill").str().is_some();
    if line_like || (shape.starts_with("hollow") && !explicit_fill) {
        return None;
    }
    let base = shape.strip_prefix("hollow").unwrap_or(shape);
    let ms = match base.to_ascii_lowercase().as_str() {
        "square" | "rect" => MarkerShape::Square,
        "diamond" => MarkerShape::Diamond,
        "triangle" => MarkerShape::Triangle,
        "triangledown" => MarkerShape::TriangleDown,
        "hexagon" => MarkerShape::Hexagon,
        "bowtie" => MarkerShape::Bowtie,
        _ => MarkerShape::Circle,
    };
    let pts = marker_polygon(ms, c, r).unwrap_or_else(|| {
        (0..48)
            .map(|i| c + Vec2::angled(i as f32 / 48.0 * std::f32::consts::TAU) * r)
            .collect()
    });
    let bbox = Rect::from_center_size(c, Vec2::splat(2.0 * r));
    let rep = st.fill.as_ref().map_or(Color32::GRAY, Paint::color);
    let mut parts = vec![PaintPart {
        geom: PaintGeom::Polygon {
            pts: pts.clone(),
            color: rep,
        },
        fill: Some(fill),
        bbox,
    }];
    if let Some(s) = st.stroke.as_ref().filter(|_| st.line_width > 0.0) {
        parts.push(PaintPart {
            geom: PaintGeom::Stroke {
                pts,
                closed: true,
                style: LineStyle::solid(st.line_width, s.color()),
            },
            fill: None,
            bbox,
        });
    }
    Some(parts)
}

/// 点的符号（实色；渐变取代表色）。
fn point_symbol(canvas: &mut dyn Sink<'_>, shape: &str, c: Pos2, r: f32, st: &ElemStyle) {
    let fill = st.fill.as_ref().map(Paint::color);
    let stroke = st.stroke.as_ref().map(|s| (st.line_width, s.color()));
    let line_like = matches!(
        shape,
        "plus" | "cross" | "line" | "tick" | "hyphen" | "dot" | "dash"
    );
    // G2 的 hollow 形状只是默认不填充：样式里显式的 fill 照样填，显式 lineWidth: 0 不描边。
    let explicit_fill = !line_like && st.opts.get("fill").str().is_some() && fill.is_some();
    if explicit_fill {
        let stroke = (st.line_width > 0.0)
            .then(|| st.stroke.as_ref().map(|s| (st.line_width, s.color())))
            .flatten();
        let solid = shape.strip_prefix("hollow").map_or("point", |s| {
            if s.is_empty() || s == "Circle" || s == "Point" {
                "point"
            } else {
                s
            }
        });
        let solid = match solid {
            "Square" => "square",
            "Diamond" => "diamond",
            "Triangle" => "triangle",
            "TriangleDown" => "triangleDown",
            "Hexagon" => "hexagon",
            "Bowtie" => "bowtie",
            s => s,
        };
        symbol_styled(canvas, solid, c, r, fill, stroke);
    } else if line_like || shape.starts_with("hollow") {
        let w = if st.line_width > 0.0 {
            st.line_width
        } else {
            1.0
        };
        let col = st
            .stroke
            .as_ref()
            .or(st.fill.as_ref())
            .map_or(Color32::GRAY, Paint::color);
        symbol_styled(canvas, shape, c, r, None, Some((w, col)));
    } else {
        symbol_styled(canvas, shape, c, r, fill, stroke);
    }
}

fn paint_text(el: &Element, st: &ElemStyle, view: &ViewPlan, canvas: &mut dyn Sink<'_>) {
    let (Some(text), Some(&n)) = (el.text.as_deref(), el.norm.first()) else {
        return;
    };
    let o = &st.opts;
    let mut at = px(view.coord.map(n));
    if !finite(at) {
        return;
    }
    at += vec2(
        o.get("dx").num().unwrap_or(0.0) as f32,
        o.get("dy").num().unwrap_or(0.0) as f32,
    );
    let size = o.get("fontSize").num().unwrap_or(12.0) as f32;
    let color = st
        .fill
        .as_ref()
        .map_or(Color32::from_rgb(0x1D, 0x21, 0x29), Paint::color);
    let ax = match o.get("textAlign").str() {
        Some("center" | "middle") => 0.5,
        Some("right" | "end") => 1.0,
        Some("left" | "start") => 0.0,
        _ => 0.0,
    };
    let ay = match o.get("textBaseline").str() {
        Some("top" | "hanging") => 0.0,
        Some("bottom" | "alphabetic" | "ideographic") => 1.0,
        _ => 0.5,
    };
    let rotate = o
        .get("rotate")
        .num()
        .or_else(|| o.get("transform").str().and_then(parse_rotate_deg))
        .map_or(0.0, |d| (d as f32).to_radians());
    let bold = matches!(
        o.get("fontWeight").str(),
        Some("bold" | "bolder" | "600" | "700" | "800" | "900")
    ) || o.get("fontWeight").num().is_some_and(|w| w >= 600.0);
    let text = if let Some(w) = o
        .get("wordWrapWidth")
        .num()
        .filter(|_| o.get("wordWrap").bool() == Some(true))
    {
        let m = crate::text::Measure {
            fonts: canvas.fonts(),
            metrics: canvas.metrics(),
        };
        m.wrap(text, size, w as f32).join("\n")
    } else {
        text.to_string()
    };
    // 背景框。
    if o.get("background").bool() == Some(true) {
        let m = crate::text::Measure {
            fonts: canvas.fonts(),
            metrics: canvas.metrics(),
        };
        let (w, mut h) = m.size(&text, size, bold);
        if let Some(lh) = o.get("lineHeight").num().filter(|v| *v > 0.0) {
            h += text.matches('\n').count() as f32 * (lh as f32 - size * 1.2);
        }
        let pad = o.get("backgroundPadding").arr();
        let (py, pxx) = match pad {
            [a, b, ..] => (a.num().unwrap_or(2.0) as f32, b.num().unwrap_or(4.0) as f32),
            [a] => (a.num().unwrap_or(2.0) as f32, a.num().unwrap_or(2.0) as f32),
            _ => (2.0, 4.0),
        };
        let r = Rect::from_min_size(at - vec2(ax * w, ay * h), vec2(w, h)).expand2(vec2(pxx, py));
        let bg = o
            .get("backgroundFill")
            .str()
            .and_then(|s| {
                crate::style::parse_paint(
                    s,
                    o.get("backgroundFillOpacity").num().unwrap_or(1.0) as f32,
                )
            })
            .map_or(Color32::TRANSPARENT, |p| p.color());
        let radius = o.get("backgroundRadius").num().unwrap_or(0.0) as f32;
        canvas.rect(r, [radius; 4], Some(bg), None);
    }
    canvas.with_line_height(o.get("lineHeight").num(), |canvas| {
        // 描边（文字外轮廓，G2 `stroke` + `lineWidth`）。
        if let (Some(Paint::Solid(sc)), lw) = (&st.stroke, st.line_width)
            && lw > 0.0
            && o.get("stroke").str().is_some()
        {
            for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                canvas.text(
                    &text,
                    at + vec2(dx, dy) * (lw / 2.0).min(2.0),
                    size,
                    *sc,
                    vec2(ax, ay),
                    rotate,
                    bold,
                );
            }
        }
        // 渐变 / 只有 GPU 能画的颜料（conic 等）：GPU 按字形覆盖率逐像素着色（§2.24），CPU 路径画代表色。
        let paint = GpuFill::of(st.fill.as_ref(), st.fill_gpu.as_ref());
        match paint {
            Some(fill) => {
                let bbox = text_bbox(canvas, &text, at, size, vec2(ax, ay), rotate, bold);
                let part = PaintPart {
                    geom: PaintGeom::Text { color },
                    fill: Some(fill),
                    bbox,
                };
                let mut cpu = |c: &mut dyn Sink<'_>| {
                    c.text(&text, at, size, color, vec2(ax, ay), rotate, bold);
                };
                if !canvas.painted(std::slice::from_ref(&part), &mut cpu) {
                    cpu(canvas);
                }
            }
            None => {
                canvas.text(&text, at, size, color, vec2(ax, ay), rotate, bold);
            }
        }
    });
}

/// 文字的参照包围盒（颜料坐标相对它；G 按文字的包围盒算渐变）：按 egui 实测宽度与 G2 行高量出文字框，
/// 按锚点放好，旋转时取旋转后四角的外接矩形。
/// 例：`"AB"`、12 px、锚点 (0.5, 0.5)、不旋转、在 (100, 50) → 以 (100, 50) 为中心、宽约 16、高约 14 的框。
fn text_bbox(
    canvas: &mut dyn Sink<'_>,
    text: &str,
    at: Pos2,
    size: f32,
    anchor: Vec2,
    rotate: f32,
    bold: bool,
) -> Rect {
    let m = crate::text::Measure {
        fonts: canvas.fonts(),
        metrics: canvas.metrics(),
    };
    let (w, h) = m.size(text, size, bold);
    let r = Rect::from_min_size(at - vec2(anchor.x * w, anchor.y * h), vec2(w, h));
    if rotate == 0.0 {
        return r;
    }
    let rot = egui::emath::Rot2::from_angle(rotate);
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    Rect::from_points(&corners.map(|p| at + rot * (p - at)))
}

fn parse_rotate_deg(s: &str) -> Option<f64> {
    let i = s.find("rotate(")?;
    let rest = &s[i + 7..];
    let end = rest.find(')')?;
    rest[..end].trim().trim_end_matches("deg").parse().ok()
}

/// G2 connector 的折线（`shape/connector/connector.ts` getPoints）：两端各按 offset 让开，
/// 从起点竖直走出 `connectLength1`，横过去，再竖直落到终点——像括号一样把两个柱子连起来；
/// 转置时横竖互换。没有这段时两点直连，成了一条斜线，看不出是在比较两个柱子。
/// 例：a = (10, 100)、b = (90, 150)、offsetY 16、connectLength1 12 →
/// [(10, 84), (10, 72), (90, 72), (90, 134)]。
fn connector_path(a: Pos2, b: Pos2, st: &ElemStyle, transposed: bool) -> Vec<Pos2> {
    connector_points(a, b, &|k| st.opts.get(k).num(), transposed)
}

/// [`connector_path`] 的折线，样式数值由 `num` 取（标签按同一条括号线定位，见
/// `label::place`）：`num("offsetY")` -> `Some(16.0)`，没写的键 `None`（按 0）。
/// 例：a = (10, 100)、b = (90, 150)、offsetY 16、connectLength1 12 →
/// [(10, 84), (10, 72), (90, 72), (90, 134)]。
pub(crate) fn connector_points(
    a: Pos2,
    b: Pos2,
    num: &dyn Fn(&str) -> Option<f64>,
    transposed: bool,
) -> Vec<Pos2> {
    let n = |k: &str, d: f32| num(k).map_or(d, |v| v as f32);
    let (ox, oy) = (n("offsetX", 0.0), n("offsetY", 0.0));
    let (sox, tox) = (n("sourceOffsetX", ox), n("targetOffsetX", ox));
    let (soy, toy) = (n("sourceOffsetY", oy), n("targetOffsetY", oy));
    let length1 = n("connectLength1", 0.0);
    if transposed {
        let (x0, x1) = (a.x + soy, b.x + toy);
        let x = x0 + length1;
        let (y0, y1) = (a.y + sox, b.y + tox);
        vec![pos2(x0, y0), pos2(x, y0), pos2(x, y1), pos2(x1, y1)]
    } else {
        let (y0, y1) = (a.y - soy, b.y - toy);
        let y = y0 - length1;
        let (x0, x1) = (a.x - sox, b.x - tox);
        vec![pos2(x0, y0), pos2(x0, y), pos2(x1, y), pos2(x1, y1)]
    }
}

fn paint_link(
    el: &Element,
    st: &ElemStyle,
    shape: &str,
    view: &ViewPlan,
    canvas: &mut dyn Sink<'_>,
) {
    if el.norm.len() < 2 {
        return;
    }
    let ls = line_style(st).unwrap_or(LineStyle {
        width: 1.0,
        color: st
            .stroke
            .as_ref()
            .or(st.fill.as_ref())
            .map_or(Color32::GRAY, Paint::color),
        dash: st.dash.clone(),
        cap: Cap::Butt,
    });
    let a = px(view.coord.map(el.norm[0]));
    let b = px(view.coord.map(el.norm[el.norm.len() - 1]));
    if !finite(a) || !finite(b) {
        return;
    }
    let pts = match shape {
        "arc" => {
            // G2 link arc：以两点距离为半径的圆弧（向上弯）。
            let mut out = vec![a];
            let mid = a.lerp(b, 0.5);
            let d = (b - a).length();
            let nrm = vec2(-(b - a).y, (b - a).x).normalized();
            path::quad(&mut out, a, mid + nrm * d * 0.5, b);
            out
        }
        "smooth" => {
            let mut out = vec![a];
            let c1 = pos2((a.x + b.x) / 2.0, a.y);
            let c2 = pos2((a.x + b.x) / 2.0, b.y);
            path::bezier(&mut out, a, c1, c2, b);
            out
        }
        "vhv" => {
            // G2 getVHVPath：拐角在 `cornerRatio`（默认 1/3）处；转置时沿 x 拐（横向的树，
            // 竖线在父子之间而不是贴着父节点）。
            let ratio = st
                .opts
                .get("cornerRatio")
                .num()
                .map_or(1.0 / 3.0, |v| v as f32);
            if view.kind.transposed && !view.kind.polar {
                let mx = a.x + (b.x - a.x) * ratio;
                vec![a, pos2(mx, a.y), pos2(mx, b.y), b]
            } else {
                let my = a.y + (b.y - a.y) * ratio;
                vec![a, pos2(a.x, my), pos2(b.x, my), b]
            }
        }
        "connector" if !view.kind.polar => connector_path(a, b, st, view.kind.transposed),
        _ if view.kind.polar => {
            let mut v = Vec::new();
            view.coord
                .map_segment(el.norm[0], el.norm[el.norm.len() - 1], &mut v);
            v.into_iter().map(px).collect()
        }
        _ => el.norm.iter().map(|&p| px(view.coord.map(p))).collect(),
    };
    canvas.stroke(&pts, false, &ls);
    // 端点标记（connector 默认 endMarker）。
    if st.opts.get("endMarker").bool() == Some(true) || st.opts.get("endArrow").bool() == Some(true)
    {
        let n = pts.len();
        arrow_head(
            canvas,
            pts[n - 2],
            pts[n - 1],
            st.opts.get("endMarkerSize").num().unwrap_or(6.0) as f32,
            ls.color,
        );
    }
}

/// 箭头（实心三角）。
pub fn arrow_head(canvas: &mut dyn Sink<'_>, from: Pos2, to: Pos2, size: f32, color: Color32) {
    let d = (to - from).normalized();
    if !d.x.is_finite() {
        return;
    }
    let nrm = vec2(-d.y, d.x);
    let base = to - d * size;
    canvas.fill(
        &[to, base + nrm * size * 0.5, base - nrm * size * 0.5],
        color,
    );
}

fn paint_vector(el: &Element, st: &ElemStyle, view: &ViewPlan, canvas: &mut dyn Sink<'_>) {
    if el.points.len() < 2 {
        return;
    }
    let a = px(view.coord.map(el.norm[0]));
    let b = px(view.coord.map(el.norm[1]));
    let color = st
        .stroke
        .as_ref()
        .or(st.fill.as_ref())
        .map_or(Color32::GRAY, Paint::color);
    let w = if st.line_width > 0.0 {
        st.line_width
    } else {
        1.0
    };
    canvas.line(a, b, &LineStyle::solid(w, color));
    let len = (b - a).length();
    let arrow = st
        .opts
        .get("arrowSize")
        .num()
        .map_or(len * 0.4, |v| v as f32)
        .min(len);
    // G2 vector：两条短边组成的箭头。
    let d = (b - a).normalized();
    if d.x.is_finite() {
        let ang = PI / 6.0;
        let rot = |v: egui::Vec2, t: f32| {
            vec2(v.x * t.cos() - v.y * t.sin(), v.x * t.sin() + v.y * t.cos())
        };
        let back = -d * arrow;
        canvas.line(b, b + rot(back, ang), &LineStyle::solid(w, color));
        canvas.line(b, b + rot(back, -ang), &LineStyle::solid(w, color));
    }
}

fn paint_box(el: &Element, st: &ElemStyle, view: &ViewPlan, canvas: &mut dyn Sink<'_>) {
    if el.norm.len() < 14 {
        return paint_generic(el, st, "box", view, canvas);
    }
    let m: Vec<Pos2> = el.norm.iter().map(|&p| px(view.coord.map(p))).collect();
    let stroke = st
        .stroke
        .as_ref()
        .map_or(Color32::from_rgb(0x1D, 0x21, 0x29), Paint::color);
    let ls = LineStyle::solid(
        if st.line_width > 0.0 {
            st.line_width
        } else {
            1.0
        },
        stroke,
    );
    // 箱体（2,3,4,5 → q3 左右、q1 右左）。
    let body = [m[2], m[3], m[4], m[5]];
    if let Some(f) = &st.fill {
        fill_styled(canvas, &body, f, st);
    }
    canvas.stroke(&body, true, &ls);
    // 中位线、须线、端线。
    canvas.line(m[6], m[7], &ls);
    canvas.line(m[0], m[1], &ls);
    canvas.line(m[8], m[9], &ls);
    canvas.line(m[10], m[11], &ls);
    canvas.line(m[12], m[13], &ls);
}

/// G2 funnel / pyramid：每个梯形的下底取下一个图元的上底（reverse 时上底取上一个的下底）；
/// pyramid 的最后一个收成尖。
fn paint_funnel(
    el: &Element,
    st: &ElemStyle,
    view: &ViewPlan,
    canvas: &mut dyn Sink<'_>,
    (prev, next): (Option<&Element>, Option<&Element>),
) {
    let p: Vec<Pos2> = el.points.iter().map(|&q| px(q)).collect();
    let q = |e: Option<&Element>| -> Option<Vec<Pos2>> {
        e.filter(|e| e.points.len() >= 4)
            .map(|e| e.points.iter().map(|&q| px(q)).collect())
    };
    let (prev, next) = (q(prev), q(next));
    let pyramid = &*el.shape == "pyramid";
    let reverse = st.opts.get("reverse").bool() == Some(true);
    let tp = view.kind.transposed;
    let (mut p0, mut p1, mut p2, mut p3) = (p[0], p[1], p[2], p[3]);
    let get = |v: Pos2| if tp { v.x } else { v.y };
    let set = |v: &mut Pos2, val: f32| if tp { v.x = val } else { v.y = val };
    if reverse {
        let a = prev.as_ref().map_or(
            if pyramid {
                (get(p0) + get(p3)) / 2.0
            } else {
                get(p0)
            },
            |pp| get(pp[1]),
        );
        let b = prev.as_ref().map_or(
            if pyramid {
                (get(p0) + get(p3)) / 2.0
            } else {
                get(p3)
            },
            |pp| get(pp[2]),
        );
        set(&mut p0, a);
        set(&mut p3, b);
    } else {
        let a = next.as_ref().map_or(
            if pyramid {
                (get(p1) + get(p2)) / 2.0
            } else {
                get(p1)
            },
            |np| get(np[0]),
        );
        let b = next.as_ref().map_or(
            if pyramid {
                (get(p1) + get(p2)) / 2.0
            } else {
                get(p2)
            },
            |np| get(np[3]),
        );
        set(&mut p1, a);
        set(&mut p2, b);
    }
    let poly = [p0, p1, p2, p3];
    if let Some(f) = &st.fill {
        fill_styled(canvas, &poly, f, st);
    }
    if let Some(ls) = line_style(st) {
        stroke_styled(canvas, &poly, true, &ls, st);
    }
}

/// 线性渐变的便捷构造（两色）。
pub fn two_stop(deg: f32, a: Color32, b: Color32) -> Gradient {
    Gradient::Linear(deg, vec![(0.0, a), (1.0, b)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(c: Pos2, r0: f32, r1: f32, a0: f32, a1: f32) -> Vec<Pos2> {
        let n = 64;
        let mut pts: Vec<Pos2> = (0..=n)
            .map(|i| c + Vec2::angled(a0 + (a1 - a0) * i as f32 / n as f32) * r1)
            .collect();
        pts.extend(
            (0..=n)
                .rev()
                .map(|i| c + Vec2::angled(a0 + (a1 - a0) * i as f32 / n as f32) * r0),
        );
        pts
    }

    #[test]
    fn gauge_text_moves_below_the_pin_only_when_g2_position_overlaps_it() {
        // G2 默认 640×480：绘图区高 448、圆心 224，60% 处（268.8）离轴心很远，保持不动。
        assert_eq!(gauge_text_y(448.0, Some(224.0 + 12.0), 10.0), 448.0 * 0.6);
        // 矮仪表盘：高 100、圆心 50，60% 处（60）落在轴心（下沿 62）里，推到轴心下面。
        let y = gauge_text_y(100.0, Some(62.0), 10.0);
        assert!(y - 10.0 >= 62.0, "{y}");
        // 没有默认轴心（自定义 / 关掉）：用 G2 的 60%。
        assert_eq!(gauge_text_y(100.0, None, 10.0), 100.0 * 0.6);
        // 两行文字按整块避开：上一行也不压在轴心上。
        let y = gauge_text_y(290.0, Some(180.0), 10.0 + 12.0);
        assert!(y - 22.0 >= 180.0, "{y}");
    }

    #[test]
    fn sector_of_recovers_annular_sector_and_rejects_other_shapes() {
        let c = pos2(100.0, 80.0);
        let (r0, r1, a0, a1) = sector_of(&ring(c, 20.0, 50.0, -2.8, 2.9), c).expect("sector");
        assert!((r0 - 20.0).abs() < 1e-3 && (r1 - 50.0).abs() < 1e-3);
        assert!(
            (a0 + 2.8).abs() < 1e-3 && (a1 - 2.9).abs() < 1e-3,
            "{a0} {a1}"
        );
        // 跨过 ±π 的扇形（展开后连续）。
        let (_, _, a0, a1) = sector_of(&ring(c, 0.0, 30.0, 2.5, 4.0), c).expect("pie slice");
        assert!((a1 - a0 - 1.5).abs() < 1e-3);
        // 正方形：面积与扇形公式不符。
        let square = [
            pos2(90.0, 70.0),
            pos2(110.0, 70.0),
            pos2(110.0, 90.0),
            pos2(90.0, 90.0),
        ];
        assert!(sector_of(&square, c).is_none());
    }
}
