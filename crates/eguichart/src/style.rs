//! 图元样式：按 G2 shape 的合成顺序求值（`getDefaultsStyle` → 颜色通道 → 透明度通道 → 用户 style），
//! 布局时每个图元算一次，绘制时只读。
//!
//! 移植自 AntV G2 v5（MIT）`runtime/plot.ts`、`shape/*`。

use crate::canvas::{Cap, Gradient, lerp_color, unmultiplied_stops};
use crate::theme;
use egui::{Color32, pos2};
use termchart::color::Rgb;
use termchart::data::{Row, Table, Value};
use termchart::expr::{Expr, RowScope};
use termchart::model::{Element, MarkPrep};
use termchart::opts::Opt;

/// 颜料。
#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    /// 纯色。
    Solid(Color32),
    /// 渐变。
    Gradient(Gradient),
}

impl Paint {
    /// 代表色（渐变取中间色）。
    pub fn color(&self) -> Color32 {
        match self {
            Paint::Solid(c) => *c,
            Paint::Gradient(Gradient::Linear(_, s) | Gradient::Radial(_, _, s)) => {
                Gradient::at(s, 0.5)
            }
        }
    }

    /// 乘透明度。
    pub fn alpha(&self, a: f32) -> Paint {
        match self {
            Paint::Solid(c) => Paint::Solid(c.gamma_multiply(a)),
            Paint::Gradient(Gradient::Linear(d, s)) => Paint::Gradient(Gradient::Linear(
                *d,
                s.iter().map(|(t, c)| (*t, c.gamma_multiply(a))).collect(),
            )),
            Paint::Gradient(Gradient::Radial(p, r, s)) => Paint::Gradient(Gradient::Radial(
                *p,
                *r,
                s.iter().map(|(t, c)| (*t, c.gamma_multiply(a))).collect(),
            )),
        }
    }
}

/// 一个图元的最终样式。
#[derive(Debug, Clone)]
pub struct ElemStyle {
    /// 填充。
    pub fill: Option<Paint>,
    /// 描边。
    pub stroke: Option<Paint>,
    /// 描边宽度。
    pub line_width: f32,
    /// 虚线。
    pub dash: Vec<f32>,
    /// 线端。
    pub cap: Cap,
    /// 圆角（左上、右上、右下、左下；转置时已旋转）。
    pub radius: [f32; 4],
    /// 内缩（左、上、右、下）。
    pub inset: [f32; 4],
    /// 求值后的用户样式（文字、标记等其余键）。
    pub opts: Opt,
    /// 只有 GPU 路径能画的填充颜料（图案、conic / CSS 径向渐变等，[`crate::fill::gpu_only`]）；
    /// 这时 `fill` 是 CPU 路径画的代表色。
    pub fill_gpu: Option<std::sync::Arc<crate::fill::GpuFill>>,
    /// 只有 GPU 路径能画的描边颜料（同上）。
    pub stroke_gpu: Option<std::sync::Arc<crate::fill::GpuFill>>,
}

impl Default for ElemStyle {
    fn default() -> Self {
        ElemStyle {
            fill: None,
            stroke: None,
            line_width: 0.0,
            dash: Vec::new(),
            cap: Cap::Butt,
            radius: [0.0; 4],
            inset: [0.0; 4],
            opts: Opt::obj(),
            fill_gpu: None,
            stroke_gpu: None,
        }
    }
}

/// 解析颜料：颜色、`rgba()`、G2 渐变 `l(90) 0:#fff 1:#1890ff`、`r(0.5,0.5,1) …`、CSS `linear-gradient(…)`。
pub fn parse_paint(text: &str, alpha: f32) -> Option<Paint> {
    let t = text.trim();
    if t.is_empty() || matches!(t, "none" | "transparent") {
        return None;
    }
    if let Some(c) = Rgb::parse(t) {
        let a = Rgb::parse_alpha(t).unwrap_or(1.0) as f32 * alpha;
        return Some(Paint::Solid(theme::rgba(c, f64::from(a))));
    }
    let stops_of = |body: &str| -> Vec<(f32, Color32)> {
        let mut raw = Vec::new();
        for tok in body.split_whitespace() {
            if let Some((t, c)) = tok.split_once(':')
                && let (Ok(t), Some(rgb)) = (t.parse::<f32>(), Rgb::parse(c))
            {
                let a = Rgb::parse_alpha(c).unwrap_or(1.0) as f32 * alpha;
                raw.push((t, [rgb.0, rgb.1, rgb.2], f64::from(a)));
            }
        }
        unmultiplied_stops(&raw)
    };
    if let Some(rest) = t.strip_prefix("l(")
        && let Some((angle, body)) = rest.split_once(')')
    {
        let deg: f32 = angle.trim().parse().unwrap_or(0.0);
        let stops = stops_of(body);
        return (!stops.is_empty()).then_some(Paint::Gradient(Gradient::Linear(deg, stops)));
    }
    if let Some(rest) = t.strip_prefix("r(")
        && let Some((args, body)) = rest.split_once(')')
    {
        let v: Vec<f32> = args
            .split(',')
            .filter_map(|s| s.trim().parse().ok())
            .collect();
        let (x, y, r) = match v.as_slice() {
            [x, y, r, ..] => (*x, *y, *r),
            _ => (0.5, 0.5, 0.5),
        };
        let stops = stops_of(body);
        return (!stops.is_empty()).then_some(Paint::Gradient(Gradient::Radial(
            pos2(x, y),
            r.max(0.01),
            stops,
        )));
    }
    if let Some(body) = t
        .strip_prefix("linear-gradient(")
        .and_then(|b| b.strip_suffix(')'))
    {
        // CSS：可选的 `to right` / `90deg`，色标 `#fff 0%`。
        let parts = split_top(body);
        let mut deg = 90.0f32;
        let mut stops = Vec::new();
        let n = parts.len();
        for (i, p) in parts.iter().enumerate() {
            let p = p.trim();
            if i == 0 && (p.ends_with("deg") || p.starts_with("to ")) {
                deg = match p {
                    "to right" => 0.0,
                    "to left" => 180.0,
                    "to bottom" => 90.0,
                    "to top" => -90.0,
                    _ => p.trim_end_matches("deg").trim().parse().unwrap_or(90.0),
                };
                continue;
            }
            let (c, pos) = match p.rsplit_once(' ') {
                Some((c, pct)) if pct.ends_with('%') => (
                    c,
                    pct.trim_end_matches('%')
                        .parse::<f32>()
                        .ok()
                        .map(|v| v / 100.0),
                ),
                _ => (p, None),
            };
            if let Some(rgb) = Rgb::parse(c) {
                let a = Rgb::parse_alpha(c).unwrap_or(1.0) as f32 * alpha;
                let t = pos.unwrap_or(i as f32 / (n.max(2) - 1) as f32);
                stops.push((t, [rgb.0, rgb.1, rgb.2], f64::from(a)));
            }
        }
        // @antv/g 的约定：角度就是屏幕方向角（0 向右、90 向下，起点色 → 终点色），与 CSS 不同。
        return (!stops.is_empty()).then_some(Paint::Gradient(Gradient::Linear(
            deg,
            unmultiplied_stops(&stops),
        )));
    }
    None
}

fn split_top(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth) = (Vec::new(), String::new(), 0i32);
    for ch in s.chars() {
        match ch {
            '(' => {
                depth += 1;
                cur.push(ch);
            }
            ')' => {
                depth -= 1;
                cur.push(ch);
            }
            ',' if depth == 0 => out.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    out.push(cur);
    out
}

/// 求值一个样式值：常量原样返回；表达式字符串、`{expr}`、闭包按数据行求值。
pub fn eval(v: &Opt, row: Row<'_>, cache: &mut ExprCache) -> Opt {
    match v {
        Opt::Func(f) => value_opt(f(row, None)),
        Opt::Obj(_) => match v.expr_src() {
            Some(src) => match cache.get(src) {
                Some(e) => value_opt(e.eval(&RowScope { row, value: None })),
                None => Opt::Null,
            },
            None => v.clone(),
        },
        Opt::Str(s) if looks_like_expr(s) => match cache.get(s) {
            Some(e) => match e.eval(&RowScope { row, value: None }) {
                Value::Null => v.clone(),
                r => value_opt(r),
            },
            None => v.clone(),
        },
        other => other.clone(),
    }
}

fn looks_like_expr(s: &str) -> bool {
    s.contains("d.") || s.contains('?') || s.starts_with("d[") || s.contains("=>")
}

fn value_opt(v: Value) -> Opt {
    match v {
        Value::Null => Opt::Null,
        Value::Bool(b) => Opt::Bool(b),
        Value::Num(n) => Opt::Num(n),
        Value::Str(s) => Opt::Str(s),
        Value::Time(t) => Opt::Num(t as f64),
    }
}

/// 表达式解析缓存（同一份样式里的表达式只解析一次）。
#[derive(Default)]
pub struct ExprCache {
    map: std::collections::HashMap<String, Option<Expr>>,
}

impl ExprCache {
    fn get(&mut self, src: &str) -> Option<&Expr> {
        self.map
            .entry(src.to_string())
            .or_insert_with(|| Expr::parse(src).ok())
            .as_ref()
    }
}

/// G2 shape 的 colorAttribute：哪些 mark / 形状用颜色作填充、哪些作描边。
fn color_attribute(kind: &str, shape: &str) -> &'static str {
    match kind {
        // G2 的 path mark 默认 shape `path` 是填充的（colorAttribute fill），`hollow` 才描边。
        "path" if shape == "hollow" => "stroke",
        "path" => "fill",
        "line" | "lineX" | "lineY" | "link" | "connector" | "trail" => {
            if shape == "trail" {
                "fill"
            } else {
                "stroke"
            }
        }
        "vector" => "stroke",
        "point"
            if (shape.starts_with("hollow")
                || matches!(
                    shape,
                    "plus" | "cross" | "line" | "tick" | "hyphen" | "dot" | "dash"
                )) =>
        {
            "stroke"
        }
        "interval" | "rect" | "cell" | "polygon" | "geoPathMark" if shape == "hollow" => "stroke",
        _ => "fill",
    }
}

/// mark 在主题里的名字（composite 展开后的子 mark 沿用基本 mark）。
fn theme_mark(kind: &str) -> &str {
    match kind {
        "range" => "rect",
        "boxplot" => "box",
        "beeswarm" => "point",
        "density" | "heatmap" | "polygon" | "treemap" | "partition" => "polygon",
        k => k,
    }
}

/// 计算一个 mark 全部图元的样式。
pub fn resolve(mk: &MarkPrep, kind: &str, elements: &[Element], theme: &Opt) -> Vec<ElemStyle> {
    let opts = &mk.state.opts;
    // termchart 复合 mark 给像素后端的 G2 默认样式（`_pixelStyle`，终端忽略），用户 `style` 覆盖它。
    let pixel_style;
    let user = match opts.get("_pixelStyle") {
        Opt::Null => opts.get("style"),
        p => {
            let mut merged = p.clone();
            merged.merge(opts.get("style"));
            pixel_style = merged;
            &pixel_style
        }
    };
    let data: &Table = &mk.state.data;
    let mut cache = ExprCache::default();
    let has_color_channel = mk
        .state
        .channel("color")
        .is_some_and(|c| !c.constant || c.visual)
        || mk.state.channel("color").is_some();
    let has_opacity_channel = mk.state.channel("opacity").is_some();
    let pack_default = kind == "packCircle" && opts.get("_g2DefaultColor").bool() == Some(true);
    let mtheme = theme.get(theme_mark(kind));
    let theme_color = theme
        .get("color")
        .str()
        .and_then(Rgb::parse)
        .unwrap_or(Rgb(0x17, 0x83, 0xFF));
    let transposed = opts.at("_transposed").bool() == Some(true);
    let _ = transposed;
    elements
        .iter()
        .map(|el| {
            let row = Row {
                table: data,
                index: el.index as usize,
            };
            // 用户样式：逐键求值。
            let mut st = Opt::obj();
            if let Some(o) = user.as_obj() {
                for (k, v) in o.iter() {
                    let val = eval(v, row, &mut cache);
                    if !val.is_null() {
                        st.obj_mut().set(k, val);
                    }
                }
            }
            let shape: &str = &el.shape;
            let defaults = match mtheme.get(shape) {
                Opt::Null => mtheme.get(default_shape(kind)),
                d => d,
            };
            let attr = color_attribute(kind, shape);
            let get = |k: &str| -> Option<&Opt> {
                let v = st.get(k);
                if !v.is_null() {
                    return Some(v);
                }
                let d = defaults.get(k);
                (!d.is_null()).then_some(d)
            };
            let numk = |k: &str| get(k).and_then(Opt::num);
            // 元素颜色：颜色通道 / 用户 fill / stroke 已由 build_elements 解析到 el.color；
            // 没有通道也没有用户颜色时用主题里该 shape 的颜色（lineX 的 colorStroke 等）。
            let user_color = !st.get("fill").is_null()
                || !st.get("stroke").is_null()
                || !st.get("color").is_null();
            // 颜色比例尺的 unknown（G2 `scale.color.unknown`）：没有匹配值的图元（地图里没数据的国家）。
            let unknown_color = has_color_channel
                && (matches!(el.color_value, Value::Null)
                    || matches!(el.color_value, Value::Num(n) if n.is_nan()));
            let base = if let Some(c) = unknown_color
                .then(|| opts.at("scale.color.unknown").str().and_then(Rgb::parse))
                .flatten()
            {
                c
            } else if has_color_channel || user_color {
                el.color
            } else {
                defaults
                    .get(attr)
                    .str()
                    .and_then(Rgb::parse)
                    .unwrap_or(el.color)
            };
            let _ = theme_color;
            let opacity = numk("opacity").unwrap_or(1.0) as f32;
            let channel_opacity = if has_opacity_channel {
                el.opacity as f32
            } else {
                1.0
            };
            let fill_opacity = numk("fillOpacity").unwrap_or(1.0) as f32 * opacity;
            let stroke_opacity = numk("strokeOpacity").unwrap_or(1.0) as f32 * opacity;
            let paint_of = |o: Option<&Opt>, alpha: f32| -> Option<Paint> {
                match o {
                    Some(Opt::Str(s)) => parse_paint(s, alpha),
                    _ => None,
                }
            };
            let solid = |c: Rgb, a: f32| Paint::Solid(theme::rgba(c, f64::from(a)));
            // 颜色属性先取元素颜色，再被用户的同名样式覆盖（G2：`.style(colorAttribute, color)` 后 `applyStyle(rest)`）。
            // 填充类的描边默认也取元素颜色（宽度为 0 时不画）。
            let (mut fill, mut stroke) = if attr == "fill" {
                (
                    Some(solid(base, fill_opacity * channel_opacity)),
                    Some(solid(base, stroke_opacity)),
                )
            } else {
                (None, Some(solid(base, stroke_opacity * channel_opacity)))
            };
            match st.get("fill") {
                Opt::Str(s) => {
                    fill = parse_paint(s, fill_opacity * channel_opacity).or_else(|| {
                        // 解析不了（图案、未知写法）：保留元素颜色。
                        (!matches!(&**s, "none" | "transparent" | ""))
                            .then(|| solid(base, fill_opacity * channel_opacity))
                    });
                }
                Opt::Bool(false) => fill = None,
                _ => {}
            }
            match (st.get("stroke"), defaults.get("stroke")) {
                (Opt::Str(s), _) => stroke = paint_of(Some(&Opt::Str(s.clone())), stroke_opacity),
                (Opt::Null, Opt::Str(s)) if attr == "fill" => {
                    stroke = parse_paint(s, stroke_opacity)
                }
                _ => {}
            }
            // 默认线宽：描边类 1；填充类有显式 stroke 时 1，否则 0（G2 interval / point）。
            let mut lw_default = if attr == "stroke" || !st.get("stroke").is_null() {
                1.0
            } else {
                0.0
            };
            // G2 pack 没有颜色编码时：叶子 #ddd 填充无描边，其余节点白底黑边。
            if pack_default {
                let leaf = data.get(el.index as usize, "height").as_f64() == Some(0.0);
                if st.get("fill").is_null() {
                    let c = if leaf {
                        Rgb(0xdd, 0xdd, 0xdd)
                    } else {
                        Rgb(0xff, 0xff, 0xff)
                    };
                    fill = Some(solid(c, fill_opacity));
                }
                if st.get("stroke").is_null() {
                    stroke = (!leaf).then(|| solid(Rgb(0, 0, 0), stroke_opacity));
                    lw_default = if leaf { 0.0 } else { 1.0 };
                }
            }
            // G2 density shape（`shape/density/density.ts`）：填充 fillOpacity 0.4、描边总是元素颜色。
            // 半透明加轮廓让相邻 / 重叠的小提琴分得清；用户写了 fillOpacity / stroke 时仍按用户的。
            if kind == "density" {
                if st.get("fill").is_null() && st.get("fillOpacity").is_null() {
                    fill = Some(solid(base, 0.4 * opacity * channel_opacity));
                }
                if st.get("stroke").is_null() {
                    stroke = Some(solid(base, stroke_opacity * channel_opacity));
                }
                lw_default = 1.0;
            }
            let line_width = numk("lineWidth").unwrap_or(lw_default) as f32;
            let dash: Vec<f32> = match get("lineDash") {
                Some(Opt::Arr(a)) => a.iter().filter_map(|v| v.num().map(|x| x as f32)).collect(),
                _ => Vec::new(),
            };
            let cap = match get("lineCap").and_then(Opt::str) {
                Some("round") => Cap::Round,
                Some("square") => Cap::Square,
                _ => Cap::Butt,
            };
            let r = numk("radius").unwrap_or(0.0) as f32;
            let radius = [
                numk("radiusTopLeft").map_or(r, |v| v as f32),
                numk("radiusTopRight").map_or(r, |v| v as f32),
                numk("radiusBottomRight").map_or(r, |v| v as f32),
                numk("radiusBottomLeft").map_or(r, |v| v as f32),
            ];
            let ins = numk("inset").unwrap_or(0.0) as f32;
            let inset = [
                numk("insetLeft").map_or(ins, |v| v as f32),
                numk("insetTop").map_or(ins, |v| v as f32),
                numk("insetRight").map_or(ins, |v| v as f32),
                numk("insetBottom").map_or(ins, |v| v as f32),
            ];
            // 其余键（文字等）：主题默认 ⊕ 用户。
            let mut all = defaults.clone();
            if all.as_obj().is_none() {
                all = Opt::obj();
            }
            all.merge(&st);
            let (fill_gpu, stroke_gpu) = crate::fill::gpu_only(
                el.texture.as_ref(),
                &st,
                attr == "stroke",
                fill_opacity * channel_opacity,
                stroke_opacity,
            );
            ElemStyle {
                fill_gpu: fill_gpu.filter(|_| matches!(fill, Some(Paint::Solid(_)))),
                stroke_gpu: stroke_gpu.filter(|_| matches!(stroke, Some(Paint::Solid(_)))),
                fill,
                stroke,
                line_width,
                dash,
                cap,
                radius,
                inset,
                opts: all,
            }
        })
        .collect()
}

fn default_shape(kind: &str) -> &'static str {
    match kind {
        "interval" | "rect" | "range" => "rect",
        "rangeX" | "rangeY" => "range",
        "line" | "lineX" | "lineY" => "line",
        "area" => "area",
        "point" | "beeswarm" => "point",
        "cell" => "cell",
        "link" => "link",
        "vector" => "vector",
        "box" | "boxplot" => "box",
        "connector" => "connector",
        "text" => "text",
        _ => "polygon",
    }
}

/// 状态样式（G2 `state`）：active / inactive / selected / unselected 的透明度与描边。
pub fn state_fade(c: Color32, factor: f32) -> Color32 {
    lerp_color(c, c.gamma_multiply(factor), 1.0)
}
