//! 仪表盘（gauge）与水波图（liquid）。
//!
//! 移植自 AntV G2 v5（MIT）`src/mark/gauge.ts`、`src/mark/liquid.ts`、`src/shape/liquid/*`。
//!
//! 终端做法：
//! - gauge 展开成三部分：stackY 的 interval（radial 坐标里的弧形轨道与数值弧，复用现有
//!   interval）、指针（子像素线段 + 圆心字形）、中心文字（支持 `textContent` 表达式与多行）。
//!   自定义的 `pointerShape` / `pinShape` 是 G 图形树（原点在圆心、x 轴沿指针方向，px）或注册的
//!   自定义图形（见 [`crate::shape`]）；无法执行的 JS 函数退回默认指针。
//! - liquid 展开成两部分：半块分辨率的水波填充（前后两层正弦波），盲文分辨率的外框 + 百分比文字。
//!   形状支持 circle / rect / pin / triangle / diamond（G2 的 SVG 路径原样解析），以及 G 图形树（单位半径）
//!   或注册的自定义图形（见 [`crate::shape`]）；无法执行的 JS 函数退回圆形。

use super::special::{inside, part, ratio, style_rgb, sub_object, unescape_unicode};
use super::svgpath;
use super::*;
use crate::canvas::Resolution;
use crate::data::Table;
use crate::expr::{Expr, Scope};
use crate::opt;
use crate::raster::attr;
use std::f64::consts::PI;

/// G2 `getGaugeData`。
#[derive(Debug, Clone, PartialEq)]
struct GaugeData {
    target: f64,
    total: f64,
    name: Value,
    thresholds: Vec<f64>,
}

/// 取出 inline 数据（`{type: 'inline', value}` / `{value}`）或表的第一行。
fn inline_value(data: &Opt) -> Opt {
    match data {
        Opt::Obj(_) if !data.get("value").is_null() => inline_value(data.get("value")),
        Opt::Arr(a) if a.len() == 1 => a[0].clone(),
        Opt::Table(t) if !t.is_empty() => {
            let mut o = Opt::obj();
            for (k, v) in t.row(0) {
                let opt = match v {
                    Value::Num(n) => Opt::Num(n),
                    Value::Str(s) => Opt::Str(s),
                    Value::Bool(b) => Opt::Bool(b),
                    _ => Opt::Null,
                };
                o.obj_mut().set(k, opt);
            }
            o
        }
        other => other.clone(),
    }
}

impl GaugeData {
    fn from(data: &Opt) -> GaugeData {
        let d = inline_value(data);
        if let Some(n) = d.num() {
            let p = n.clamp(0.0, 1.0);
            return GaugeData {
                target: p,
                total: 1.0,
                name: Value::from("score"),
                thresholds: Vec::new(),
            };
        }
        let percent = d.get("percent").num().filter(|p| *p != 0.0);
        let target = percent.or_else(|| d.get("target").num()).unwrap_or(0.0);
        let total = if percent.is_some() {
            1.0
        } else {
            d.get("total").num().unwrap_or(1.0)
        };
        GaugeData {
            target,
            total,
            name: d.get("name").to_value_or("score"),
            thresholds: d
                .get("thresholds")
                .arr()
                .iter()
                .filter_map(Opt::num)
                .collect(),
        }
    }
}

trait ValueOr {
    fn to_value_or(&self, default: &str) -> Value;
}

impl ValueOr for Opt {
    fn to_value_or(&self, default: &str) -> Value {
        match self.to_value() {
            Value::Null => Value::from(default),
            v => v,
        }
    }
}

struct TextScope {
    target: f64,
    total: f64,
}

impl Scope for TextScope {
    fn field(&self, name: &str) -> Value {
        self.var(name).unwrap_or(Value::Null)
    }

    fn var(&self, name: &str) -> Option<Value> {
        match name {
            "d" | "target" | "value" => Some(Value::Num(self.target)),
            // G2 调用 `textContent(target, total)`：转换工具把两个参数改名为 d、i。
            "total" | "i" => Some(Value::Num(self.total)),
            "percent" => Some(Value::Num(self.target / self.total.max(1e-12))),
            _ => None,
        }
    }
}

/// 中心文字：`textContent`（表达式，变量 d / target / total）或目标值本身。
fn gauge_text(text_style: &Opt, g: &GaugeData) -> String {
    let scope = TextScope {
        target: g.target,
        total: g.total,
    };
    let src = match text_style.get("content") {
        Opt::Obj(_) => text_style
            .get("content")
            .get("expr")
            .str()
            .map(unescape_unicode),
        Opt::Str(s) => return unescape_unicode(s),
        _ => None,
    };
    if let Some(e) = src.and_then(|s| Expr::parse(&s).ok()) {
        let v = e.eval(&scope);
        if !v.is_null() {
            return v.to_string();
        }
    }
    Value::Num(g.target).to_string()
}

/// 仪表盘（G2 gauge，复合 mark）。
pub struct Gauge;

impl Mark for Gauge {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![ChannelDesc::new("x"), ChannelDesc::new("y")],
            pre: vec![],
            post: vec![],
            default_shape: "gauge",
            tooltip: TooltipMode::None,
            label_position: "top",
        }
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        if part(mark).is_some() {
            return Vec::new();
        }
        let g = GaugeData::from(mark.get("data"));
        let style = mark.get("style");
        let arc_style = sub_object(style, "arc");
        let text_style = sub_object(style, "text");
        let mut indicator_style = sub_object(style, "pointer").with("_pointer", true);
        for (k, v) in sub_object(style, "pin")
            .as_obj()
            .into_iter()
            .flat_map(|o| o.iter())
        {
            indicator_style
                .obj_mut()
                .set(&format!("pin{}", capitalize(k)), v.clone());
        }
        if !style.get("pointerShape").is_null() {
            indicator_style
                .obj_mut()
                .set("pointerShape", style.get("pointerShape").clone());
        }
        if !style.get("pinShape").is_null() {
            indicator_style
                .obj_mut()
                .set("pinShape", style.get("pinShape").clone());
        }
        let mut scale = opt! {
            "y" => opt!{"domain" => vec![0.0, g.total]},
            "color" => opt!{"range" => vec!["#30BF78", "#D0D0D0"]},
        };
        scale.merge(mark.get("scale"));
        let mut coordinate = opt! {
            "type" => "radial",
            "innerRadius" => 0.9,
            "outerRadius" => 1.0,
            "startAngle" => -1.1 * PI,
            "endAngle" => 0.1 * PI,
        };
        for (from, to) in [
            ("innerRadius", "innerRadius"),
            ("outerRadius", "outerRadius"),
        ] {
            if let Some(v) = arc_style.get(from).num() {
                coordinate.obj_mut().set(to, Opt::Num(v));
            }
        }
        coordinate.merge(mark.get("coordinate"));
        let mut axis = opt! {"x" => false};
        if mark.get("axis").is_false() {
            axis = Opt::Bool(false);
        } else {
            axis.merge(mark.get("axis"));
        }
        // 数据：无阈值时为 [目标, 剩余]；有阈值时每段一个颜色（颜色值用字符串，保证是分类比例尺）。
        let name = g.name.clone();
        let total_rows: Vec<Vec<(&str, Value)>> = if g.thresholds.is_empty() {
            vec![
                vec![
                    ("x", name.clone()),
                    ("y", Value::Num(g.target)),
                    ("color", Value::from("target")),
                ],
                vec![
                    ("x", name.clone()),
                    ("y", Value::Num((g.total - g.target).max(0.0))),
                    ("color", Value::from("total")),
                ],
            ]
        } else {
            g.thresholds
                .iter()
                .enumerate()
                .map(|(i, &t)| {
                    let y = if i == 0 { t } else { t - g.thresholds[i - 1] };
                    vec![
                        ("x", name.clone()),
                        ("y", Value::Num(y.max(0.0))),
                        ("color", Value::from(i.to_string())),
                    ]
                })
                .collect()
        };
        let target_rows = vec![vec![
            ("x", name),
            ("y", Value::Num(g.target)),
            ("color", Value::from("target")),
        ]];
        let encode = opt! {"x" => "x", "y" => "y", "color" => "color"};
        let mut arc = opt! {
            "type" => "interval",
            "data" => Table::from_rows(total_rows),
            "encode" => encode.clone(),
            "transform" => vec![opt!{"type" => "stackY"}],
            "legend" => false,
            "tooltip" => false,
        };
        let arc_o = arc.obj_mut();
        arc_o.set("scale", scale.clone());
        arc_o.set("coordinate", coordinate.clone());
        arc_o.set("axis", axis.clone());
        if let Some(stroke) = arc_style.get("stroke").str() {
            arc_o.set("style", opt! {"stroke" => stroke});
        }
        let text = gauge_text(&text_style, &GaugeData { ..g.clone() });
        let mut indicator = opt! {
            "type" => "gauge",
            "_part" => "indicator",
            "data" => Table::from_rows(target_rows),
            "encode" => encode,
            "legend" => false,
            "tooltip" => false,
            "_text" => text,
        };
        let ind_o = indicator.obj_mut();
        ind_o.set("scale", scale);
        ind_o.set("coordinate", coordinate);
        ind_o.set("axis", axis);
        ind_o.set("style", indicator_style);
        ind_o.set("_textStyle", text_style);
        ind_o.set("_percent", Opt::Num(g.target / g.total.max(1e-12)));
        vec![arc, indicator]
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        let bw = ctx.bandwidth("x");
        for &i in &ctx.state.index {
            let r = i as usize;
            let (x, y) = (xs[r] + bw / 2.0, ys[r]);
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

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let Some(&p) = el.norm.first() else { return };
        let aspect = ctx.coord.aspect;
        let tip = ctx.coord.map(p);
        let ((cx, cy), r) = ctx.coord.center();
        let style = ctx.opts.get("style").clone();
        // 指针：沿圆心 → 数值点方向，长度为外半径 × radius（默认 0.6）。
        let (dx, dy) = (tip.0 - cx, (tip.1 - cy) / aspect);
        let len = dx.hypot(dy);
        let pointer_on = !style.get("pointerShape").is_false();
        // 自定义指针 / 指针轴心（G 图形树或注册的自定义图形）：树的坐标系原点在圆心、x 轴沿指针方向（px）；
        // 闭包拿到画布 px 的圆心、数值点与角度（同 G2 回调的 `points`、`coordinate.getCenter()`）。
        let frame = crate::shape::PxFrame::screen(aspect);
        let mut args = ctx.shape_args("pointer", el);
        let angle = dy.atan2(dx);
        args.angle = angle;
        args.value = ctx.opts.get("_percent").num().unwrap_or(0.0);
        args.radius = r / frame.scale.0;
        let center_px = frame.unmap((cx, cy));
        let local = crate::shape::Affine::translate(center_px.0, center_px.1)
            .then(&crate::shape::Affine::rotate(angle.to_degrees()));
        let custom_pointer = (len > 1e-9)
            .then(|| crate::shape::resolve(style.get("pointerShape"), "", &args))
            .flatten();
        let custom_pin = {
            let mut a = args.clone();
            a.part = "pin";
            crate::shape::resolve(style.get("pinShape"), "", &a)
        };
        // 指针线段（格坐标）：中心文字避开它。
        let needle = (len > 1e-9 && (custom_pointer.is_some() || pointer_on)).then(|| {
            let length = style.get("radius").num().unwrap_or(0.6).clamp(0.05, 1.2) * r;
            let (ux, uy) = (dx / len, dy / len);
            ((cx, cy), (cx + ux * length, cy + uy * length * aspect))
        });
        if let Some((tree, from_fn)) = &custom_pointer {
            let m = if *from_fn {
                crate::shape::Affine::default()
            } else {
                local
            };
            ctx.painter(el).draw(tree, frame, m);
        } else if len > 1e-9 && pointer_on {
            let length = style.get("radius").num().unwrap_or(0.6).clamp(0.05, 1.2) * r;
            let (ux, uy) = (dx / len, dy / len);
            let end = (cx + ux * length, cy + uy * length * aspect);
            ctx.paint(el);
            // lineWidth ≥ 3 时画三条平行线（子像素宽度），更醒目。
            let (sx, sy) = ctx.canvas.sub();
            let offsets: &[f64] = if style.get("lineWidth").num().unwrap_or(4.0) >= 3.0 {
                &[-0.5, 0.0, 0.5]
            } else {
                &[0.0]
            };
            for &o in offsets {
                let (ox, oy) = (-uy * o / f64::from(sx), ux * o / f64::from(sy));
                ctx.canvas.line(cx + ox, cy + oy, end.0 + ox, end.1 + oy);
            }
        }
        if let Some((tree, from_fn)) = &custom_pin {
            let m = if *from_fn {
                crate::shape::Affine::default()
            } else {
                crate::shape::Affine::translate(center_px.0, center_px.1)
            };
            ctx.painter(el).draw(tree, frame, m);
        } else if !style.get("pinShape").is_false() {
            ctx.glyph(cx.floor() as i32, cy.floor() as i32, '◉', el);
        }
        // 中心文字（G2 默认在绘图区 50% / 60% 处，灰色粗体）。
        let text = ctx.opts.get("_text").str().unwrap_or("").to_string();
        if text.is_empty() {
            return;
        }
        let ts = ctx.opts.get("_textStyle").clone();
        let lines: Vec<&str> = text.lines().collect();
        let coord = ctx.coord;
        let tx = coord.x + ratio(ts.get("x")).unwrap_or(0.5) * coord.width;
        let ty = coord.y + ratio(ts.get("y")).unwrap_or(0.6) * coord.height;
        let n = lines.len() as f64;
        let mut top = (ty - (n - 1.0) / 2.0).round();
        if top <= cy.floor() {
            top = cy.floor() + 1.0;
        }
        let color = style_rgb(&ts, "fill").unwrap_or(Rgb(0x88, 0x88, 0x88));
        let weight = ts.get("fontWeight");
        let bold = weight.num().is_none_or(|w| w >= 600.0)
            && weight
                .str()
                .is_none_or(|w| w == "bold" || w.parse::<f64>().is_ok_and(|n| n >= 600.0));
        let st = Style {
            fg: Some(color),
            bg: None,
            attrs: if bold { attr::BOLD } else { 0 },
        };
        // 渐变文字（G2 示例的 `textFill: 'l(270) …'`）：每个字按它在文字块里的位置取色。
        let texture = ts
            .get("fill")
            .str()
            .and_then(crate::texture::Texture::parse)
            .map(std::sync::Arc::new);
        let block_w = lines
            .iter()
            .map(|l| unicode_width::UnicodeWidthStr::width(*l))
            .max()
            .unwrap_or(0) as f64;
        let area = (coord.x, coord.x + coord.width, coord.y + coord.height + 1.0);
        // 中心的数值是仪表盘的主角：一行、放得下（两行高、两倍宽）时放大（G2 默认 20px，比正文大得多）。
        // 指针指向两端（低于水平线）时会穿过文字所在行：文字挪到指针下方或旁边，放不下就不放大。
        if let [line] = lines.as_slice()
            && texture.is_none()
            && center_text_big(&ts, block_w, coord.width)
            && let Some((x0, top)) = place_text(needle, (tx, top), (block_w * 2.0, 2.0), area)
        {
            ctx.effects
                .scaled
                .push((x0 as i32, top as i32, line.to_string(), st, el.id));
            return;
        }
        let (left, top) = place_text(
            needle,
            (tx, top),
            (block_w, n),
            (f64::MIN, f64::MAX, f64::MAX),
        )
        .unwrap_or(((tx - block_w / 2.0).round(), top));
        let tx = left + block_w / 2.0;
        let bbox = (left, top, left + block_w, top + n);
        for (i, line) in lines.iter().enumerate() {
            let w = unicode_width::UnicodeWidthStr::width(*line) as f64;
            let at = ((tx - w / 2.0).round() as i32, top as i32 + i as i32);
            match &texture {
                Some(t) => ctx.text_textured(at, line, st, el, t, bbox),
                None => ctx.text(at.0, at.1, line, st, el),
            }
        }
    }
}

/// 指针线段是否经过格矩形 `[x0, x1) × [y0, y1)`（沿线段取样）。
fn needle_hits(
    needle: Option<((f64, f64), (f64, f64))>,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
) -> bool {
    let Some(((ax, ay), (bx, by))) = needle else {
        return false;
    };
    let steps = (((bx - ax).abs() + (by - ay).abs()) * 4.0).ceil().max(1.0) as usize;
    (0..=steps).any(|i| {
        let t = i as f64 / steps as f64;
        let (x, y) = (ax + (bx - ax) * t, ay + (by - ay) * t);
        x >= x0 && x < x1 && y >= y0 && y < y1
    })
}

/// 中心文字块的位置（左上角，格）：默认居中于 `center`，与指针相交时依次试指针下方、指针另一侧；
/// 都放不下（超出 `area` = (左, 右, 底)）返回 `None`。
///
/// 示例：值 3%（指针指向左下）-> 文字挪到指针末端下面一行，或挪到指针右边。
fn place_text(
    needle: Option<((f64, f64), (f64, f64))>,
    (cx, top): (f64, f64),
    (w, h): (f64, f64),
    (left, right, bottom): (f64, f64, f64),
) -> Option<(f64, f64)> {
    let ok = |x0: f64, y0: f64| {
        x0 >= left.floor()
            && x0 + w <= right.ceil()
            && y0 + h <= bottom
            // 左右各留一格，指针不贴着文字。
            && !needle_hits(needle, x0 - 1.0, x0 + w + 1.0, y0, y0 + h)
    };
    let x0 = (cx - w / 2.0).round();
    if ok(x0, top) {
        return Some((x0, top));
    }
    let ((ax, ay), (bx, by)) = needle?;
    let below = ay.max(by).floor() + 1.0;
    if below > top && ok(x0, below) {
        return Some((x0, below));
    }
    // 指针在左下（右下）：文字放到它右边（左边）。
    let beside = if bx < ax {
        (ax.min(bx) + (ax - bx).abs()).ceil() + 1.0
    } else {
        ax.min(bx).floor() - w - 1.0
    };
    ok(beside, top).then_some((beside, top))
}

/// 仪表盘 / 水波图中心文字是否放大两倍：字号（默认 20px，G2 默认值）≥ 18px，且两倍宽放得下。
fn center_text_big(style: &Opt, width: f64, room: f64) -> bool {
    style.get("fontSize").num().unwrap_or(20.0) >= 18.0 && width * 2.0 <= room && width > 0.0
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_ascii_uppercase().to_string() + c.as_str()
    })
}

/// G2 `prettyNumber`：保留 10 位小数后去掉多余的 0。
fn pretty_number(n: f64) -> String {
    let s = format!("{n:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// 水波图（G2 liquid，复合 mark）。
pub struct Liquid;

/// 液体形状的折线（格坐标）：圆心 (cx, cy)，半径 r（格，横向），格子宽高比 aspect。
fn liquid_shape(name: &str, (cx, cy): (f64, f64), r: f64, aspect: f64) -> Vec<(f64, f64)> {
    // 在"视觉空间"（横纵同单位）里用 G2 的路径生成，再把纵向压回行。
    let (x, y) = (0.0, 0.0);
    let d = match name {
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
            let pcy = rr + y - h / 2.0;
            let theta = (rr / ((h - rr) * 0.85)).asin();
            let (ddy, ddx) = (theta.sin() * rr, theta.cos() * rr);
            let (x0, y0) = (x - ddx, pcy + ddy);
            let cpy = pcy + rr / theta.sin();
            format!(
                "M {x0} {y0} A {rr} {rr} 0 1 1 {} {y0} Q {x} {cpy} {x} {} Q {x} {cpy} {x0} {y0} Z",
                x0 + ddx * 2.0,
                y + h / 2.0
            )
        }
        _ => format!(
            "M {x} {} a {r} {r} 0 1 0 0 {} a {r} {r} 0 1 0 0 {} Z",
            y - r,
            r * 2.0,
            -r * 2.0
        ),
    };
    svgpath::parse(&d)
        .into_iter()
        .flat_map(|s| s.points)
        .map(|(px, py)| (cx + px, cy + py * aspect))
        .collect()
}

/// liquid 的几何参数（两部分共用）。
struct LiquidLayout {
    shape: &'static str,
    /// 自定义形状（单位半径的轮廓，视觉单位，原点在中心）。
    custom: Option<Vec<(f64, f64)>>,
    center: (f64, f64),
    radius: f64,
    inner: f64,
    percent: f64,
    wave_length: f64,
}

impl LiquidLayout {
    fn new(ctx: &DrawCtx<'_>) -> LiquidLayout {
        let c = ctx.coord;
        let aspect = c.aspect;
        let side = c.width.min(c.height / aspect);
        let radius = (side / 2.0 * 0.95).max(1.0);
        let style = ctx.opts.get("style");
        let shape = match style.get("shape").str() {
            Some("rect") => "rect",
            Some("pin") => "pin",
            Some("triangle") => "triangle",
            Some("diamond") => "diamond",
            _ => "circle",
        };
        // 自定义形状：G 图形树（单位半径，原点在中心）或注册的自定义图形（闭包按 x = y = 0、r = 1 调用，
        // 同 G2 `shape(x, y, r)`），取第一个闭合轮廓。
        let custom = {
            let args = crate::shape::ShapeArgs {
                part: "liquid",
                radius: 1.0,
                ..Default::default()
            };
            crate::shape::resolve(style.get("shape"), "", &args)
                .map(|(tree, _)| crate::shape::outline(&tree))
                .filter(|p| p.len() >= 3)
        };
        let border = style.get("outlineBorder").num().unwrap_or(2.0);
        let distance = style.get("outlineDistance").num().unwrap_or(0.0);
        let gap = ((border / 2.0 + distance) / 8.0).max(1.5);
        LiquidLayout {
            shape,
            custom,
            center: (c.x + c.width / 2.0, c.y + c.height / 2.0),
            radius,
            inner: (radius - gap).max(1.0),
            percent: ctx
                .opts
                .get("_percent")
                .num()
                .unwrap_or(0.0)
                .clamp(0.0, 1.0),
            wave_length: style.get("waveLength").num().unwrap_or(192.0).max(8.0) / 8.0,
        }
    }

    /// 内部填充区（格坐标多边形）。
    fn inner_poly(&self, aspect: f64) -> Vec<(f64, f64)> {
        self.poly(self.inner, aspect)
    }

    /// 半径 `r`（格）的形状轮廓。
    fn poly(&self, r: f64, aspect: f64) -> Vec<(f64, f64)> {
        match &self.custom {
            Some(unit) => unit
                .iter()
                .map(|&(u, v)| (self.center.0 + u * r, self.center.1 + v * r * aspect))
                .collect(),
            None => liquid_shape(self.shape, self.center, r, aspect),
        }
    }

    /// 某列处的前、后两层水面（行坐标）。
    fn surfaces(&self, x: f64, poly: &[(f64, f64)], aspect: f64) -> (f64, f64) {
        let (top, bottom) = poly
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                (a.min(p.1), b.max(p.1))
            });
        let level = bottom - (bottom - top) * self.percent;
        // 振幅：内半径的 6%（视觉单位），至少半个子像素行。
        let amp = (self.inner * 0.06 * aspect).max(0.35);
        let k = 2.0 * PI / self.wave_length;
        let dx = x - self.center.0;
        (
            level + amp * (k * dx).sin(),
            level + amp * (k * dx + PI * 0.7).sin() - amp * 0.4,
        )
    }

    /// 某格（中心点）的水色：前层、后层、背景或空。
    fn color_at(
        &self,
        x: f64,
        y: f64,
        poly: &[(f64, f64)],
        aspect: f64,
        colors: &LiquidColors,
    ) -> Option<Rgb> {
        if !inside(poly, x, y) {
            return None;
        }
        if self.percent > 0.0 {
            let (front, back) = self.surfaces(x, poly, aspect);
            if y >= front {
                return Some(colors.front);
            }
            if y >= back {
                return Some(colors.back);
            }
        }
        colors.background
    }
}

struct LiquidColors {
    front: Rgb,
    back: Rgb,
    background: Option<Rgb>,
}

impl LiquidColors {
    fn new(ctx: &DrawCtx<'_>) -> LiquidColors {
        let style = ctx.opts.get("style");
        let light = ctx.theme.background.unwrap_or(Rgb(255, 255, 255));
        LiquidColors {
            front: ctx.color,
            back: ctx.color.lerp(light, 0.45),
            background: style_rgb(style, "backgroundFill"),
        }
    }
}

impl Mark for Liquid {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![],
            pre: vec![],
            post: vec![],
            default_shape: "liquid",
            tooltip: TooltipMode::None,
            label_position: "inside",
        }
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        if part(mark).is_some() {
            return Vec::new();
        }
        let d = inline_value(mark.get("data"));
        let percent = d
            .num()
            .or_else(|| d.get("percent").num())
            .unwrap_or(0.0)
            .max(0.0);
        let style = mark.get("style");
        let mut content = sub_object(style, "text");
        content.merge(&sub_object(style, "content"));
        let text = content
            .get("text")
            .str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("{} %", pretty_number(percent * 100.0)));
        let data = Table::from_rows(vec![vec![
            ("type", Value::from("liquid")),
            ("percent", Value::Num(percent)),
        ]]);
        let base = |name: &str, res: &str| {
            let mut m = mark.clone();
            let o = m.obj_mut();
            o.set("_part", Opt::from(name));
            o.set("_percent", Opt::Num(percent));
            o.set("data", Opt::from(data.clone()));
            o.set("axis", Opt::Bool(false));
            o.set("legend", Opt::Bool(false));
            o.set("tooltip", Opt::Bool(false));
            o.set("terminal", opt! {"resolution" => res});
            o.remove("encode");
            m
        };
        let fill = base("fill", "halfblock");
        let mut outline = base("outline", "braille");
        outline.obj_mut().set("_text", Opt::from(text));
        outline.obj_mut().set("_textStyle", content);
        vec![fill, outline]
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        if let Some(&i) = ctx.state.index.first() {
            out.push(Geom {
                index: i,
                points: vec![(0.5, 0.5)],
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::HalfBlock
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let aspect = ctx.coord.aspect;
        let layout = LiquidLayout::new(ctx);
        let colors = LiquidColors::new(ctx);
        match part(ctx.opts) {
            Some("fill") => {
                let poly = layout.inner_poly(aspect);
                let (sx, sy) = ctx.canvas.sub();
                let (sxf, syf) = (f64::from(sx), f64::from(sy));
                let (x0, y0, x1, y1) = poly.iter().fold(
                    (
                        f64::INFINITY,
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                        f64::NEG_INFINITY,
                    ),
                    |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)),
                );
                if !x0.is_finite() {
                    return;
                }
                let mut current: Option<Rgb> = None;
                for py in (y0 * syf).floor() as i64..=(y1 * syf).ceil() as i64 {
                    for px in (x0 * sxf).floor() as i64..=(x1 * sxf).ceil() as i64 {
                        let (x, y) = ((px as f64 + 0.5) / sxf, (py as f64 + 0.5) / syf);
                        let Some(c) = layout.color_at(x, y, &poly, aspect, &colors) else {
                            continue;
                        };
                        if current != Some(c) {
                            ctx.canvas.set_paint(Paint::opaque(c, ctx.priority, el.id));
                            current = Some(c);
                        }
                        ctx.canvas.plot(px, py);
                    }
                }
            }
            _ => {
                // 外框：形状放大到外半径。
                let mut outer = layout.poly(layout.radius, aspect);
                if let Some(&first) = outer.first() {
                    outer.push(first);
                }
                let stroke = style_rgb(ctx.opts.get("style"), "outlineStroke").unwrap_or(ctx.color);
                ctx.canvas
                    .set_paint(Paint::opaque(stroke, ctx.priority, el.id));
                ctx.canvas.polyline(&outer);
                // 百分比文字：背景取所在格的水色，保证字压在水波上时也看得清。
                let text = ctx.opts.get("_text").str().unwrap_or("").to_string();
                if text.is_empty() {
                    return;
                }
                let ts = ctx.opts.get("_textStyle").clone();
                let poly = layout.inner_poly(aspect);
                let fg = style_rgb(&ts, "fill").unwrap_or(Rgb(0x88, 0x88, 0x88));
                let lines: Vec<&str> = text.lines().collect();
                if let [line] = lines.as_slice() {
                    let w = unicode_width::UnicodeWidthStr::width(*line) as f64;
                    if center_text_big(&ts, w, layout.radius * 1.6) {
                        let (x, y) = (
                            (layout.center.0 - w).round() as i32,
                            (layout.center.1 - 1.0).round() as i32,
                        );
                        let bg = layout.color_at(
                            layout.center.0,
                            f64::from(y) + 1.0,
                            &poly,
                            aspect,
                            &colors,
                        );
                        let style = Style {
                            fg: Some(fg),
                            bg,
                            attrs: attr::BOLD,
                        };
                        ctx.effects
                            .scaled
                            .push((x, y, line.to_string(), style, el.id));
                        return;
                    }
                }
                let top = (layout.center.1 - (lines.len() as f64 - 1.0) / 2.0).floor() as i32;
                for (li, line) in lines.iter().enumerate() {
                    let w = unicode_width::UnicodeWidthStr::width(*line) as f64;
                    let mut x = (layout.center.0 - w / 2.0).round() as i32;
                    let y = top + li as i32;
                    for ch in line.chars() {
                        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as i32;
                        if cw == 0 {
                            continue;
                        }
                        let bg = layout.color_at(
                            f64::from(x) + 0.5,
                            f64::from(y) + 0.5,
                            &poly,
                            aspect,
                            &colors,
                        );
                        let style = Style {
                            fg: Some(fg),
                            bg,
                            attrs: attr::BOLD,
                        };
                        ctx.glyphs.push((x, y, ch, style, el.id));
                        x += cw;
                    }
                }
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

    fn render(spec: &str, w: u16, h: u16) -> String {
        let mut chart = Chart::from_json(spec).expect("spec");
        let r = chart.render(w, h, &ChartState::default(), Instant::now());
        // 放大的文字在字符格里是块字形：把原文附在后面，便于断言。
        let big: Vec<String> = r.scaled_text().iter().map(|t| t.text.clone()).collect();
        format!("{}\n[big] {}", r.to_plain(), big.join(" | "))
    }

    #[test]
    fn gauge_data_accepts_number_inline_and_thresholds() {
        let g = GaugeData::from(&Opt::Num(1.4));
        assert_eq!((g.target, g.total), (1.0, 1.0));
        let spec = opt! {"value" => opt!{"target" => 120.0, "total" => 400.0, "thresholds" => vec![100.0, 400.0]}};
        let g = GaugeData::from(&spec);
        assert_eq!((g.target, g.total), (120.0, 400.0));
        assert_eq!(g.thresholds, vec![100.0, 400.0]);
        assert_eq!(g.name, Value::from("score"));
    }

    #[test]
    fn gauge_text_evaluates_content_expression() {
        let g = GaugeData {
            target: 159.0,
            total: 400.0,
            name: Value::from("score"),
            thresholds: vec![],
        };
        let style = opt! {"content" => opt!{"expr" => "('\\u5F97\\u5206\\uFF1A' + (d) + '\n' + (d / total * 100) + '%')"}};
        assert_eq!(gauge_text(&style, &g), "得分：159\n39.75%");
        assert_eq!(gauge_text(&Opt::obj(), &g), "159");
    }

    #[test]
    fn gauge_text_binds_second_callback_parameter_to_total() {
        // G2 `textContent: (target, total) => …` 转换后参数名是 d、i。
        let g = GaugeData {
            target: 120.0,
            total: 400.0,
            name: Value::from("score"),
            thresholds: vec![],
        };
        let style = opt! {"content" => opt!{"expr" => "('占比：' + (d / i * 100) + '%')"}};
        assert_eq!(gauge_text(&style, &g), "占比：30%");
    }

    #[test]
    fn center_text_moves_off_a_needle_pointing_below_the_pivot() {
        // 值 3%：指针从圆心 (29.5, 8.9) 指向左下 (18, 9.8)，经过文字默认所在的第 9 行。
        let needle = Some(((29.5, 8.9), (18.0, 9.8)));
        let (x0, top) = place_text(needle, (29.5, 9.0), (4.0, 2.0), (0.0, 60.0, 13.0)).unwrap();
        assert!(
            !needle_hits(needle, x0 - 1.0, x0 + 5.0, top, top + 2.0),
            "{x0} {top}"
        );
        assert_eq!(top, 10.0, "moved below the needle");
        // 下面放不下：挪到指针右边。
        let (x0, top) = place_text(needle, (29.5, 9.0), (4.0, 2.0), (0.0, 60.0, 11.0)).unwrap();
        assert_eq!(top, 9.0);
        assert!(x0 > 29.5, "beside the needle: {x0}");
        // 指针朝上：位置不变。
        let up = Some(((29.5, 8.9), (35.0, 3.0)));
        assert_eq!(
            place_text(up, (29.5, 9.0), (4.0, 2.0), (0.0, 60.0, 13.0)),
            Some((28.0, 9.0))
        );
    }

    #[test]
    fn gauge_renders_arc_needle_and_value() {
        let out = render(
            r#"{"type":"gauge","data":{"value":{"target":120,"total":400,"name":"score"}},"legend":false}"#,
            60,
            20,
        );
        assert!(out.contains("[big] 120"), "中心数值放大：{out}");
        assert!(out.contains('◉'), "{out}");
        // 弧形轨道用子像素绘制：至少有若干非空白的图形字符。
        let marks = out
            .chars()
            .filter(|c| ('\u{2800}'..='\u{28ff}').contains(c) || "▀▄█".contains(*c))
            .count();
        assert!(marks > 20, "{out}");
    }

    #[test]
    fn liquid_fills_bottom_and_shows_percent() {
        let out = render(r#"{"type":"liquid","data":0.3}"#, 40, 16);
        assert!(out.contains("[big] 30 %"), "{out}");
        let rows: Vec<&str> = out.lines().filter(|l| !l.starts_with("[big]")).collect();
        let filled = |r: &str| r.chars().filter(|c| "▀▄█".contains(*c)).count();
        let top_half: usize = rows[..rows.len() / 2].iter().map(|r| filled(r)).sum();
        let bottom_half: usize = rows[rows.len() / 2..].iter().map(|r| filled(r)).sum();
        assert!(bottom_half > top_half * 2, "水在下半部分\n{out}");
    }

    #[test]
    fn liquid_shapes_are_closed_and_bounded() {
        for name in ["circle", "rect", "pin", "triangle", "diamond", "unknown"] {
            let poly = liquid_shape(name, (20.0, 10.0), 8.0, 0.5);
            assert!(poly.len() >= 3, "{name}");
            for &(x, y) in &poly {
                assert!(
                    (11.0..=29.0).contains(&x) && (5.0..=15.0).contains(&y),
                    "{name}: {x},{y}"
                );
            }
        }
        assert_eq!(pretty_number(58.099999999999994), "58.1");
        assert_eq!(pretty_number(30.0), "30");
    }
}
