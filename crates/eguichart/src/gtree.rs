//! G 图形树（[`termchart::shape`]：spec 里的 `{type, style, children}`，或注册闭包返回的同样结构）的
//! 像素画法：`g` / `group`、`rect`、`circle`、`ellipse`、`line`、`polyline`、`polygon`、`path`、`text`。
//! 语义与 termchart 的 `shape::Painter` 一致（分组 `x / y` 平移、`transform` 绕 `transformOrigin`、
//! 只给路径时用默认颜色填充、只有线宽时用默认颜色描边），但按真实像素、alpha、渐变绘制。

use crate::canvas::LineStyle;
use crate::path::parse_svg;
use crate::scene::Sink;
use crate::shape::fill_paint;
use crate::style::{Paint, parse_paint};
use egui::{Color32, Pos2, pos2, vec2};
use termchart::opts::Opt;
use termchart::shape::{Affine, parse_transform, path_d};

/// 画一棵树：`m` 把树的 px 坐标变换到画布 px，`color` 是默认颜色（图元 / 组件颜色）。
pub fn paint_tree(canvas: &mut dyn Sink<'_>, tree: &Opt, m: Affine, color: Color32) {
    // 闭包直接返回路径（SVG 字符串或 G 的命令数组）：按默认颜色填充。
    let is_commands = tree
        .arr()
        .first()
        .is_some_and(|c| c.arr().first().and_then(Opt::str).is_some());
    if tree.str().is_some() || is_commands {
        let node = Opt::obj()
            .with("type", "path")
            .with("style", Opt::obj().with("d", tree.clone()));
        node_paint(canvas, &node, m, color, 1.0);
        return;
    }
    match tree {
        Opt::Arr(items) => {
            for item in items {
                paint_tree(canvas, item, m, color);
            }
        }
        Opt::Obj(_) => node_paint(canvas, tree, m, color, 1.0),
        _ => {}
    }
}

fn paint_of(style: &Opt, key: &str, alpha: f32) -> Option<Paint> {
    match style.get(key) {
        Opt::Str(s) => parse_paint(s, alpha),
        _ => None,
    }
}

fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<(f64, f64)> {
    (0..64)
        .map(|i| {
            let t = f64::from(i) / 64.0 * std::f64::consts::TAU;
            (cx + rx * t.cos(), cy + ry * t.sin())
        })
        .collect()
}

fn node_paint(
    canvas: &mut dyn Sink<'_>,
    node: &Opt,
    outer: Affine,
    color: Color32,
    inherited: f64,
) {
    let style = node.get("style");
    let kind = node.get("type").str().unwrap_or("g");
    let num = |k: &str| style.get(k).num().unwrap_or(0.0);
    let anchor = match kind {
        "circle" | "ellipse" => (num("cx"), num("cy")),
        "rect" | "image" => (
            num("x") + num("width") / 2.0,
            num("y") + num("height") / 2.0,
        ),
        _ => (num("x"), num("y")),
    };
    let group = matches!(kind, "g" | "group");
    let mut m = outer;
    if group {
        m = m.then(&Affine::translate(num("x"), num("y")));
    }
    if let Some(t) = style.get("transform").str() {
        m = m.then(&parse_transform(t, if group { (0.0, 0.0) } else { anchor }));
    }
    let opacity = inherited * style.get("opacity").num().unwrap_or(1.0);
    let fill_alpha = (opacity * style.get("fillOpacity").num().unwrap_or(1.0)) as f32;
    let stroke_alpha = (opacity * style.get("strokeOpacity").num().unwrap_or(1.0)) as f32;
    let line_width = style.get("lineWidth").num();
    let stroke = paint_of(style, "stroke", stroke_alpha);
    let has_stroke_key = !matches!(style.get("stroke"), Opt::Null);
    let fill = paint_of(style, "fill", fill_alpha).or_else(|| {
        (!has_stroke_key && line_width.is_none() && style.get("fill").is_null())
            .then(|| Paint::Solid(color.gamma_multiply(fill_alpha)))
    });
    let stroke = stroke.or_else(|| {
        (fill.is_none() && line_width.is_some_and(|w| w > 0.0))
            .then(|| Paint::Solid(color.gamma_multiply(stroke_alpha)))
    });
    let mut closed: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut open: Vec<Vec<(f64, f64)>> = Vec::new();
    match kind {
        "rect" => {
            let (x, y, w, h) = (num("x"), num("y"), num("width"), num("height"));
            closed.push(vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)]);
        }
        "circle" => closed.push(ellipse(num("cx"), num("cy"), num("r"), num("r"))),
        "ellipse" => closed.push(ellipse(num("cx"), num("cy"), num("rx"), num("ry"))),
        "line" => open.push(vec![(num("x1"), num("y1")), (num("x2"), num("y2"))]),
        "polyline" | "polygon" => {
            let pts: Vec<(f64, f64)> = style
                .get("points")
                .arr()
                .iter()
                .filter_map(|p| Some((p.arr().first()?.num()?, p.arr().get(1)?.num()?)))
                .collect();
            if kind == "polygon" {
                closed.push(pts);
            } else {
                open.push(pts);
            }
        }
        "path" => {
            let d = path_d(style.get("d")).or_else(|| path_d(style.get("path")));
            for (pts, is_closed) in d.map(|d| parse_svg(&d)).unwrap_or_default() {
                let pts: Vec<(f64, f64)> = pts
                    .iter()
                    .map(|p| (f64::from(p.x), f64::from(p.y)))
                    .collect();
                if is_closed || fill.is_some() {
                    closed.push(pts);
                } else {
                    open.push(pts);
                }
            }
        }
        "text" => paint_text(canvas, style, m, color, opacity),
        "image" => {
            // G Image：`src`（或旧名 `img`）画进 (x, y, width, height)，缺宽高时用图片固有尺寸。
            let src = style
                .get("src")
                .str()
                .or_else(|| style.get("img").str())
                .unwrap_or("");
            let natural = canvas.image_size(src).unwrap_or([0, 0]);
            let w = style.get("width").num().unwrap_or(natural[0] as f64);
            let h = style.get("height").num().unwrap_or(natural[1] as f64);
            let (x, y) = (num("x"), num("y"));
            let quad = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|p| {
                let (px, py) = m.apply(p);
                pos2(px as f32, py as f32)
            });
            canvas.image(src, quad, opacity as f32);
        }
        _ => {}
    }
    let to_px = |pts: &Vec<(f64, f64)>| -> Vec<Pos2> {
        pts.iter()
            .map(|&p| {
                let (x, y) = m.apply(p);
                pos2(x as f32, y as f32)
            })
            .collect()
    };
    let scale = m.scale_factor() as f32;
    for ring in &closed {
        let pts = to_px(ring);
        if let Some(f) = &fill {
            fill_paint(canvas, &pts, f);
        }
        if let Some(s) = &stroke {
            stroke_paint(canvas, &pts, true, s, style, line_width, scale);
        }
    }
    for line in &open {
        let pts = to_px(line);
        let s = stroke
            .clone()
            .unwrap_or_else(|| Paint::Solid(color.gamma_multiply(stroke_alpha)));
        stroke_paint(canvas, &pts, false, &s, style, line_width, scale);
    }
    for child in node.get("children").arr() {
        node_paint(canvas, child, m, color, opacity);
    }
}

fn stroke_paint(
    canvas: &mut dyn Sink<'_>,
    pts: &[Pos2],
    closed: bool,
    paint: &Paint,
    style: &Opt,
    width: Option<f64>,
    scale: f32,
) {
    let width = width.unwrap_or(1.0) as f32 * scale;
    if width <= 0.0 {
        return;
    }
    let mut ls = LineStyle::solid(width, paint.color());
    ls.dash = style
        .get("lineDash")
        .arr()
        .iter()
        .filter_map(|d| d.num().map(|d| d as f32 * scale))
        .collect();
    canvas.stroke(pts, closed, &ls);
}

fn paint_text(canvas: &mut dyn Sink<'_>, style: &Opt, m: Affine, color: Color32, opacity: f64) {
    let text = match style.get("text") {
        Opt::Str(s) => s.to_string(),
        Opt::Num(n) => n.to_string(),
        _ => return,
    };
    let alpha = (opacity * style.get("fillOpacity").num().unwrap_or(1.0)) as f32;
    let fill = paint_of(style, "fill", alpha).map_or(color.gamma_multiply(alpha), |p| p.color());
    let size = (style.get("fontSize").num().unwrap_or(12.0) * m.scale_factor()) as f32;
    let (x, y) = m.apply((
        style.get("x").num().unwrap_or(0.0),
        style.get("y").num().unwrap_or(0.0),
    ));
    let ax = match style.get("textAlign").str() {
        Some("center" | "middle") => 0.5,
        Some("end" | "right") => 1.0,
        _ => 0.0,
    };
    let ay = match style.get("textBaseline").str() {
        Some("middle") => 0.5,
        Some("top" | "hanging") => 0.0,
        _ => 1.0,
    };
    let bold = matches!(style.get("fontWeight"), Opt::Str(s) if &**s == "bold")
        || style.get("fontWeight").num().is_some_and(|w| w >= 600.0);
    let rotate = m.angle().to_radians() as f32;
    let lh = style.get("lineHeight").num().map(|v| v * m.scale_factor());
    canvas.with_line_height(lh, |canvas| {
        canvas.text(
            &text,
            pos2(x as f32, y as f32),
            size,
            fill,
            vec2(ax, ay),
            rotate,
            bold,
        );
    });
}

/// 自定义图形（`shape` mark 的 `style.render`，或注册成 `<mark>.<shape>` 的图元形状闭包）：画了返回真。
///
/// 坐标是画布 px：闭包返回的树原样使用；spec 里写的树相对挂载点（shape mark 的 `style.x / y`）。
pub fn paint_custom(
    el: &termchart::model::Element,
    st: &crate::style::ElemStyle,
    kind: &str,
    opts: &Opt,
    view: &crate::plan::ViewPlan,
    canvas: &mut dyn Sink<'_>,
) -> bool {
    use termchart::shape::{ShapeArgs, lookup, resolve};
    let color = st
        .fill
        .as_ref()
        .or(st.stroke.as_ref())
        .map_or_else(|| crate::theme::rgba(el.color, 1.0), Paint::color);
    let plot = view.plot;
    let mut args = ShapeArgs {
        part: "element",
        index: el.index as usize,
        color: el.color,
        center: (f64::from(plot.center().x), f64::from(plot.center().y)),
        bounds: (
            f64::from(plot.min.x),
            f64::from(plot.min.y),
            f64::from(plot.width()),
            f64::from(plot.height()),
        ),
        cell_px: (1.0, 1.0),
        style: opts.get("style").clone(),
        ..ShapeArgs::default()
    };
    if kind == "gauge" && opts.get("_part").str() == Some("indicator") {
        return paint_gauge_pointer(el, opts, view, canvas, args, color);
    }
    if kind == "shape" {
        let render = match st.opts.get("render") {
            Opt::Null => opts.at("style.render"),
            r => r,
        };
        let Some(&(x, y)) = el.points.first() else {
            return false;
        };
        args.part = "shape";
        (args.x, args.y) = (x, y);
        let Some((tree, from_fn)) = resolve(render, "", &args) else {
            return false;
        };
        let m = if from_fn {
            Affine::default()
        } else {
            Affine::translate(x, y)
        };
        paint_tree(canvas, &tree, m, color);
        return true;
    }
    if el.shape.is_empty() {
        return false;
    }
    let Some(f) = lookup(&format!("{kind}.{}", el.shape)) else {
        return false;
    };
    let (x0, y0, x1, y1) = el.bbox;
    args.points = el.points.clone();
    (args.x, args.y) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    args.bounds = (x0, y0, x1 - x0, y1 - y0);
    args.radius = (x1 - x0).abs().max((y1 - y0).abs()) / 2.0;
    paint_tree(canvas, &f(&args), Affine::default(), color);
    true
}

/// 仪表盘自定义指针 / 轴心（`style.pointerShape` / `pinShape`）：spec 树的原点在圆心、x 轴沿指针方向；
/// 闭包拿到画布 px 的圆心、数值点与角度。没有自定义指针时返回假（走默认画法）。
fn paint_gauge_pointer(
    el: &termchart::model::Element,
    opts: &Opt,
    view: &crate::plan::ViewPlan,
    canvas: &mut dyn Sink<'_>,
    mut args: termchart::shape::ShapeArgs,
    color: Color32,
) -> bool {
    use termchart::shape::resolve;
    let style = opts.get("style");
    let Some(&p) = el.norm.first() else {
        return false;
    };
    let tip = view.coord.map(p);
    let ((cx, cy), r) = view.coord.center();
    let (dx, dy) = (tip.0 - cx, tip.1 - cy);
    if dx.hypot(dy) < 1e-9 {
        return false;
    }
    args.part = "pointer";
    args.angle = dy.atan2(dx);
    args.value = opts.get("_percent").num().unwrap_or(0.0);
    args.radius = r;
    args.center = (cx, cy);
    (args.x, args.y) = (cx, cy);
    args.points = vec![(cx, cy), tip];
    // G2 `isUnset`：null / false 不画；没给时用默认的线和圆。
    let unset = |v: &Opt| matches!(v, Opt::Bool(false));
    let line_width = style.get("lineWidth").num().unwrap_or(4.0) as f32;
    let pointer = style.get("pointerShape");
    if let Some((tree, from_fn)) = resolve(pointer, "", &args) {
        let local = Affine::translate(cx, cy).then(&Affine::rotate(args.angle.to_degrees()));
        paint_tree(
            canvas,
            &tree,
            if from_fn { Affine::default() } else { local },
            color,
        );
    } else if !unset(pointer) {
        // 默认指针：圆心到 0.75 半径处的线（G2 indicator 的 radial outerRadius 0.6、innerRadius 0.9，
        // 点在带宽中间），线宽 4、圆头。
        let len = 0.75 * r;
        let end = (cx + len * args.angle.cos(), cy + len * args.angle.sin());
        let stroke = style
            .get("pointerStroke")
            .str()
            .and_then(|c| parse_paint(c, 1.0))
            .map_or(color, |p| p.color());
        let width = style
            .get("pointerLineWidth")
            .num()
            .map_or(line_width, |w| w as f32);
        let cap = match style.get("pointerLineCap").str() {
            Some("butt") => crate::canvas::Cap::Butt,
            Some("square") => crate::canvas::Cap::Square,
            _ => crate::canvas::Cap::Round,
        };
        let ls = LineStyle {
            width,
            color: stroke,
            dash: Vec::new(),
            cap,
        };
        canvas.line(
            pos2(cx as f32, cy as f32),
            pos2(end.0 as f32, end.1 as f32),
            &ls,
        );
    }
    args.part = "pin";
    let pin = style.get("pinShape");
    if let Some((tree, from_fn)) = resolve(pin, "", &args) {
        let m = if from_fn {
            Affine::default()
        } else {
            Affine::translate(cx, cy)
        };
        paint_tree(canvas, &tree, m, color);
    } else if !unset(pin) {
        // 默认轴心：r 10、纸色填充（G2 `#fff`；深色主题用背景色，见 `theme::view_theme`）、
        // 指针颜色描边。
        let pr = style.get("pinR").num().unwrap_or(10.0) as f32;
        let fill = style
            .get("pinFill")
            .str()
            .or_else(|| view.theme.at("gauge.pinFill").str())
            .and_then(|c| parse_paint(c, 1.0))
            .map_or(Color32::WHITE, |p| p.color());
        let stroke = style
            .get("pinStroke")
            .str()
            .and_then(|c| parse_paint(c, 1.0))
            .map_or(color, |p| p.color());
        let width = style
            .get("pinLineWidth")
            .num()
            .map_or(line_width, |w| w as f32);
        canvas.circle(
            pos2(cx as f32, cy as f32),
            pr,
            Some(fill),
            Some((width, stroke)),
        );
    }
    true
}
