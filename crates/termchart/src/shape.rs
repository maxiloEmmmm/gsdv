//! 自定义图形：G 图形树（spec 里的 JSON，或 Rust 闭包返回的同样结构的 [`Opt`]）画进子像素画布与字形层。
//!
//! G2 用 JS 回调命令式地画自定义图形（`style.render`、仪表盘 `pointerShape` / `pinShape`、水波图
//! `shape`、slider `handleIconShape`、图例 `itemMarker`、`register('shape.interval.xxx')` 等）。termchart
//! 不执行 JS，同样的效果用两种方式组合：
//!
//! - **声明式**：spec 里直接写 G 图形树 `{type, style, children}`（`g` / `group`、`rect`、`circle`、
//!   `ellipse`、`line`、`polyline`、`polygon`、`path`、`text`、`image`），坐标是 px，相对挂载点
//!   （每处用法的坐标系见各自文档）；`style.transform` 支持 `translate` / `rotate` / `scale`，
//!   `style.x` / `style.y` 平移整个分组。
//! - **Rust 闭包**：[`register`] 一个 [`ShapeFn`]（参数见 [`ShapeArgs`]，返回图形树），spec 里按名字引用
//!   （与 G2 的 `register` 相同，全局注册）。图元形状的名字是 `<mark>.<shape>`（`interval.petal`），
//!   图例符号是 `symbol.<名字>`，其余（`pointerShape`、`render`、liquid `shape`、`handleIconShape`）直接是名字。
//!
//! 终端画法：填充、描边按 mark 的子像素分辨率画（盲文时填充作背景、描边画成点）；渐变填充按包围盒取色；
//! 文字整格放置，`fontSize` ≥ 24 时放大成两倍（[`crate::raster::Raster::put_scaled`]），旋转接近 ±90° 时竖排，
//! 其他角度按水平写；`shadowColor` / `shadowBlur` / `shadowOffsetX` / `Y` 在图形后面画偏移的半透明副本。

use crate::canvas::{Canvas, Paint};
use crate::color::Rgb;
use crate::mark::Tint;
use crate::opts::Opt;
use crate::raster::{Style, attr};
use crate::theme::Theme;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

/// 自定义图形闭包的参数（坐标、长度都是 px：横向一格 8px、纵向一行 `8 / 格子宽高比` px（通常 16px），原点是画布左上角，
/// 与 G2 回调拿到的画布像素坐标一致）。
#[derive(Debug, Clone, Default)]
pub struct ShapeArgs {
    /// 用途：`shape`（shape mark 的 `render`）、`element`（图元形状）、`pointer`、`pin`、`liquid`、
    /// `handle`（slider 手柄）、`marker`（图例符号）、`mask`（框选遮罩的手柄）。
    pub part: &'static str,
    /// 挂载点（shape mark 的 `style.x / y`、图元的中心、手柄 / 图例符号的中心）。
    pub x: f64,
    /// 挂载点。
    pub y: f64,
    /// 图元的顶点（G2 回调的 `points`），没有时为空。
    pub points: Vec<(f64, f64)>,
    /// 坐标系中心（极坐标）或绘图区中心。
    pub center: (f64, f64),
    /// 半径（仪表盘外半径、水波图形状半径、图例符号 / 手柄的半尺寸）。
    pub radius: f64,
    /// 角度（弧度，仪表盘指针方向，从 x 轴正方向顺时针，与 G2 的 `Math.atan2(y - cy, x - cx)` 相同）。
    pub angle: f64,
    /// 数值（仪表盘的目标值占比、水波图的百分比、slider 手柄的位置 0..1）。
    pub value: f64,
    /// 序号（图例项、数据行）。
    pub index: usize,
    /// 名字（图例项的标签、slider 手柄的 `start` / `end`）。
    pub label: String,
    /// 图元 / 图例项颜色。
    pub color: Rgb,
    /// 可用区域（px：x, y, 宽, 高；shape mark 是绘图区，其余是图元包围盒）。
    pub bounds: (f64, f64, f64, f64),
    /// 每格的 px（横、纵）。
    pub cell_px: (f64, f64),
    /// 所在 mark / 组件的样式选项（G2 把 `style` 传给形状工厂，例如 petal 的 `offset` / `ratio`）。
    pub style: Opt,
}

/// 自定义图形闭包：返回 G 图形树（[`Opt`]，结构同 JSON spec）。
pub type ShapeFn = Arc<dyn Fn(&ShapeArgs) -> Opt + Send + Sync>;

fn registry() -> &'static RwLock<HashMap<String, ShapeFn>> {
    static R: OnceLock<RwLock<HashMap<String, ShapeFn>>> = OnceLock::new();
    R.get_or_init(|| RwLock::new(HashMap::new()))
}

/// 注册自定义图形（全局，同 G2 `register`，覆盖同名）。
pub fn register(name: &str, f: impl Fn(&ShapeArgs) -> Opt + Send + Sync + 'static) {
    if let Ok(mut r) = registry().write() {
        r.insert(name.to_string(), Arc::new(f));
    }
}

/// 查找自定义图形。
pub fn lookup(name: &str) -> Option<ShapeFn> {
    registry().read().ok()?.get(name).cloned()
}

/// 是否注册了这个名字。
pub fn is_registered(name: &str) -> bool {
    registry().read().is_ok_and(|r| r.contains_key(name))
}

/// spec 里的图形值 → 图形树：对象 / 数组原样使用；字符串按注册的名字调用闭包（`prefix` 非空时先找
/// `prefix.名字`）。其他（缺省、无法执行的 JS 回调）返回 `None`。
/// 第二个值表示树来自闭包（坐标是画布 px），否则来自 spec（坐标相对挂载点）。
pub fn resolve(value: &Opt, prefix: &str, args: &ShapeArgs) -> Option<(Opt, bool)> {
    match value {
        Opt::Obj(_) if value.get("__unsupported_fn").is_null() && !value.get("type").is_null() => {
            Some((value.clone(), false))
        }
        Opt::Arr(a) if !a.is_empty() => Some((value.clone(), false)),
        Opt::Str(name) => {
            let f = registered(prefix, name)?;
            Some((f(args), true))
        }
        _ => None,
    }
}

/// 图例项 `itemMarker` 的解析结果（与后端无关）。
#[derive(Debug, Clone)]
pub enum ItemMarkerSpec {
    /// 名字：符号名、注册的符号（`symbol.<名字>`）或图片地址，由后端解释。
    Named(String),
    /// spec 里的 G 图形树（坐标相对标记中心）。
    Tree(Opt),
}

/// 解析图例项的 `itemMarker`：字符串原样；G 图形树（对象 / 数组）；回调或表达式按项求值
/// （`d` 是项的值，`d.label` / `d.value` / `d.color`，`i` 是序号），结果当作名字。
pub fn item_marker_spec(
    o: &Opt,
    label: &str,
    value: &crate::data::Value,
    color: crate::color::Rgb,
    index: usize,
) -> Option<ItemMarkerSpec> {
    match o {
        Opt::Null => None,
        Opt::Str(name) => Some(ItemMarkerSpec::Named(name.to_string())),
        Opt::Func(f) => {
            let row = crate::data::Table::from_rows([[
                ("label", crate::data::Value::from(label)),
                ("value", value.clone()),
            ]]);
            let r = crate::data::Row {
                table: &row,
                index: 0,
            };
            Some(ItemMarkerSpec::Named(f(r, Some(value)).to_string()))
        }
        Opt::Obj(_) if !o.get("type").is_null() => Some(ItemMarkerSpec::Tree(o.clone())),
        Opt::Arr(_) => Some(ItemMarkerSpec::Tree(o.clone())),
        _ => {
            let expr = crate::expr::Expr::parse(o.expr_src()?).ok()?;
            let scope = crate::guide::LegendScope {
                label: label.to_string(),
                value: value.clone(),
                color,
                index,
            };
            Some(ItemMarkerSpec::Named(expr.eval(&scope).to_string()))
        }
    }
}

/// 按名字查找（`prefix` 非空时先找 `prefix.名字`）。
pub fn registered(prefix: &str, name: &str) -> Option<ShapeFn> {
    (!prefix.is_empty())
        .then(|| lookup(&format!("{prefix}.{name}")))
        .flatten()
        .or_else(|| lookup(name))
}

/// px → 格的映射：`cell = origin + px × scale`。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PxFrame {
    /// px 原点所在的格坐标。
    pub origin: (f64, f64),
    /// 每 px 多少格（横、纵）。
    pub scale: (f64, f64),
    /// 格子宽高比（宽 / 高，通常 0.5；圆按视觉上的圆画）。
    pub aspect: f64,
}

impl PxFrame {
    /// 画布像素：原点是画布左上角，横向 8px 一格、纵向 `8 / aspect` px 一行（`aspect` 是格子宽 / 高）。
    pub fn screen(aspect: f64) -> PxFrame {
        PxFrame {
            origin: (0.0, 0.0),
            scale: (1.0 / 8.0, aspect.max(0.1) / 8.0),
            aspect: aspect.max(0.1),
        }
    }

    /// px → 格。
    pub fn map(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (
            self.origin.0 + x * self.scale.0,
            self.origin.1 + y * self.scale.1,
        )
    }

    /// 格 → px。
    pub fn unmap(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (
            (x - self.origin.0) / self.scale.0,
            (y - self.origin.1) / self.scale.1,
        )
    }
}

/// 2×3 仿射矩阵（px 空间）：`[a, b, c, d, e, f]` 表示 `x' = a x + c y + e`、`y' = b x + d y + f`。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine(pub [f64; 6]);

impl Default for Affine {
    fn default() -> Self {
        Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
    }
}

impl Affine {
    /// 平移。
    pub fn translate(x: f64, y: f64) -> Affine {
        Affine([1.0, 0.0, 0.0, 1.0, x, y])
    }

    /// 旋转（度，顺时针，与 G / CSS 相同）。
    pub fn rotate(deg: f64) -> Affine {
        let (s, c) = deg.to_radians().sin_cos();
        Affine([c, s, -s, c, 0.0, 0.0])
    }

    /// 缩放。
    pub fn scale(sx: f64, sy: f64) -> Affine {
        Affine([sx, 0.0, 0.0, sy, 0.0, 0.0])
    }

    /// `self ∘ other`：先 `other` 再 `self`。
    pub fn then(&self, other: &Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [a2, b2, c2, d2, e2, f2] = other.0;
        Affine([
            a * a2 + c * b2,
            b * a2 + d * b2,
            a * c2 + c * d2,
            b * c2 + d * d2,
            a * e2 + c * f2 + e,
            b * e2 + d * f2 + f,
        ])
    }

    /// 变换一个点。
    pub fn apply(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// 平均缩放倍数（线宽、半径用）。
    pub fn scale_factor(&self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        (a * d - b * c).abs().sqrt()
    }

    /// x 轴方向的角度（度）。
    pub fn angle(&self) -> f64 {
        self.0[1].atan2(self.0[0]).to_degrees()
    }
}

/// 解析 CSS / G 的 `transform` 字符串（`translate(x, y) rotate(deg) scale(s)`，从左到右组合）。
/// `origin` 是旋转、缩放的中心（`transformOrigin: center` 时的图形中心）。
pub fn parse_transform(text: &str, origin: (f64, f64)) -> Affine {
    let mut m = Affine::default();
    let mut rest = text.trim();
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim().trim_start_matches(',').trim();
        let Some(close) = rest[open..].find(')') else {
            break;
        };
        let args: Vec<f64> = rest[open + 1..open + close]
            .split([',', ' '])
            .filter(|s| !s.trim().is_empty())
            .filter_map(|s| {
                s.trim()
                    .trim_end_matches("deg")
                    .trim_end_matches("px")
                    .parse()
                    .ok()
            })
            .collect();
        let arg = |i: usize, d: f64| args.get(i).copied().unwrap_or(d);
        let around = |inner: Affine| {
            Affine::translate(origin.0, origin.1)
                .then(&inner)
                .then(&Affine::translate(-origin.0, -origin.1))
        };
        let step = match name {
            "translate" => Affine::translate(arg(0, 0.0), arg(1, 0.0)),
            "translateX" => Affine::translate(arg(0, 0.0), 0.0),
            "translateY" => Affine::translate(0.0, arg(0, 0.0)),
            "rotate" => around(Affine::rotate(arg(0, 0.0))),
            "scale" => around(Affine::scale(arg(0, 1.0), arg(1, arg(0, 1.0)))),
            "scaleX" => around(Affine::scale(arg(0, 1.0), 1.0)),
            "scaleY" => around(Affine::scale(1.0, arg(0, 1.0))),
            _ => Affine::default(),
        };
        m = m.then(&step);
        rest = &rest[open + close + 1..];
    }
    m
}

/// 阴影（`shadowColor` / `shadowBlur` / `shadowOffsetX` / `shadowOffsetY`，px）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// 颜色。
    pub color: Rgb,
    /// 不透明度（颜色自带的 alpha × 0.6：终端里整格的影子比像素级的柔和阴影重得多）。
    pub alpha: f64,
    /// 模糊半径（px）。
    pub blur: f64,
    /// 偏移（px）。
    pub dx: f64,
    /// 偏移（px）。
    pub dy: f64,
}

impl Shadow {
    /// 从样式读取；没有 `shadowColor`，或者既没有模糊也没有偏移时为 `None`。
    pub fn from_style(style: &Opt) -> Option<Shadow> {
        let text = style.get("shadowColor").str()?;
        let color = crate::mark::special::color_or_gradient(text)?;
        let alpha = Rgb::parse_alpha(text).unwrap_or(1.0) * 0.6;
        let num = |k: &str| style.get(k).num().unwrap_or(0.0);
        let (blur, dx, dy) = (
            num("shadowBlur").max(0.0),
            num("shadowOffsetX"),
            num("shadowOffsetY"),
        );
        (alpha > 0.0 && (blur > 0.0 || dx != 0.0 || dy != 0.0)).then_some(Shadow {
            color,
            alpha,
            blur,
            dx,
            dy,
        })
    }
}

/// 读取 `filter: blur(Npx)` 的半径（px）。
pub fn blur_radius(style: &Opt) -> Option<f64> {
    let f = style.get("filter").str()?;
    let body = f.trim().strip_prefix("blur(")?.strip_suffix(')')?;
    let r: f64 = body.trim().trim_end_matches("px").trim().parse().ok()?;
    (r > 0.0).then_some(r)
}

/// 合成之后的格级效果：放大文字、阴影 / 光晕（格的背景色与效果色混合）。
#[derive(Debug, Clone, Default)]
pub struct Effects {
    /// 放大的文字（列、行、文字、样式、图元）。
    pub scaled: Vec<(i32, i32, String, Style, u32)>,
    /// 竖排文字（列、首行、文字（已按阅读方向排好）、样式、图元）。
    pub vertical: Vec<(i32, i32, String, Style, u32)>,
}

/// 绘制目标：子像素画布 + 字形层 + 格级效果。
pub struct Painter<'a> {
    /// 子像素画布。
    pub canvas: &'a mut Canvas,
    /// 字形层（列、行、字、样式、图元）。
    pub glyphs: &'a mut Vec<(i32, i32, char, Style, u32)>,
    /// 格级效果。
    pub effects: &'a mut Effects,
    /// 主题。
    pub theme: &'a Theme,
    /// 优先级。
    pub priority: u16,
    /// 图元（命中测试）。
    pub element: u32,
    /// 继承的不透明度。
    pub opacity: f64,
    /// 交互状态的颜色调整。
    pub tint: Tint,
    /// 没写颜色时用的颜色（图元颜色）。
    pub color: Rgb,
    /// 图片（`image` 节点）。
    pub images: Option<&'a crate::image::ImageStore>,
}

/// 一个节点的绘制样式（已经合并了父节点继承的不透明度）。
struct NodeStyle {
    fill: Option<String>,
    stroke: Option<Rgb>,
    fill_alpha: f64,
    stroke_alpha: f64,
    line_width: f64,
    dashed: bool,
    shadow: Option<Shadow>,
}

fn node_style(style: &Opt, inherited: f64, default_color: Rgb) -> NodeStyle {
    let num = |k: &str| style.get(k).num();
    let opacity = inherited * num("opacity").unwrap_or(1.0);
    let paint = |k: &str| -> Option<String> {
        match style.get(k) {
            Opt::Str(s) if !s.is_empty() && &**s != "none" && &**s != "transparent" => {
                Some(s.to_string())
            }
            _ => None,
        }
    };
    let stroke_text = paint("stroke");
    // 既没有填充也没有描边的图形（手柄、指针常常只给路径，颜色来自组件的 `*Fill` 选项）用默认颜色填充。
    let fill = paint("fill").or_else(|| {
        (stroke_text.is_none() && num("lineWidth").is_none()).then(|| format!("{default_color}"))
    });
    let stroke = stroke_text
        .as_deref()
        .and_then(crate::mark::special::color_or_gradient)
        .or_else(|| {
            // 只有线宽没有颜色：G 的默认描边是黑色，终端里用图元颜色。
            (fill.is_none() && num("lineWidth").is_some_and(|w| w > 0.0)).then_some(default_color)
        });
    let alpha_of = |t: &Option<String>| t.as_deref().and_then(Rgb::parse_alpha).unwrap_or(1.0);
    NodeStyle {
        fill_alpha: opacity * num("fillOpacity").unwrap_or(1.0) * alpha_of(&fill),
        stroke_alpha: opacity * num("strokeOpacity").unwrap_or(1.0) * alpha_of(&stroke_text),
        fill,
        stroke,
        line_width: num("lineWidth").unwrap_or(1.0).max(0.0),
        dashed: !style.get("lineDash").arr().is_empty(),
        shadow: Shadow::from_style(style),
    }
}

/// 椭圆 / 圆的折线（px），64 段。
fn ellipse_points(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<(f64, f64)> {
    (0..=64)
        .map(|i| {
            let t = i as f64 / 64.0 * std::f64::consts::TAU;
            (cx + rx * t.cos(), cy + ry * t.sin())
        })
        .collect()
}

/// path 的 `d`：字符串，或 G 的命令数组 `[["M", x, y], ["L", x, y], ["Z"]]`。
pub fn path_d(value: &Opt) -> Option<String> {
    match value {
        Opt::Str(s) => Some(s.to_string()),
        Opt::Arr(cmds) => {
            let mut d = String::new();
            for cmd in cmds {
                for (i, part) in cmd.arr().iter().enumerate() {
                    if i > 0 {
                        d.push(' ');
                    }
                    match part {
                        Opt::Str(s) => d.push_str(s),
                        Opt::Num(n) => d.push_str(&n.to_string()),
                        _ => {}
                    }
                }
                d.push(' ');
            }
            Some(d)
        }
        _ => None,
    }
}

/// 图形树里第一个闭合轮廓（树自己的坐标，已应用变换）：liquid 的自定义形状、图例符号等只取轮廓的地方。
pub fn outline(tree: &Opt) -> Vec<(f64, f64)> {
    // G2 的 liquid `shape`、符号函数直接返回路径（SVG 字符串或命令数组）。
    let is_commands = tree
        .arr()
        .first()
        .is_some_and(|c| c.arr().first().and_then(Opt::str).is_some());
    if tree.str().is_some() || is_commands {
        return path_d(tree)
            .map(|d| crate::mark::svgpath::parse(&d))
            .and_then(|p| p.into_iter().map(|s| s.points).find(|p| p.len() >= 3))
            .unwrap_or_default();
    }
    fn walk(node: &Opt, m: Affine) -> Option<Vec<(f64, f64)>> {
        if let Opt::Arr(items) = node {
            return items.iter().find_map(|n| walk(n, m));
        }
        let style = node.get("style");
        let num = |k: &str| style.get(k).num().unwrap_or(0.0);
        let kind = node.get("type").str().unwrap_or("g");
        let mut m = m;
        if matches!(kind, "g" | "group") {
            m = m.then(&Affine::translate(num("x"), num("y")));
        }
        if let Some(t) = style.get("transform").str() {
            m = m.then(&parse_transform(t, (0.0, 0.0)));
        }
        let pts: Option<Vec<(f64, f64)>> = match kind {
            "rect" => {
                let (x, y, w, h) = (num("x"), num("y"), num("width"), num("height"));
                Some(vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
            }
            "circle" => Some(ellipse_points(num("cx"), num("cy"), num("r"), num("r"))),
            "ellipse" => Some(ellipse_points(num("cx"), num("cy"), num("rx"), num("ry"))),
            "polygon" => Some(
                style
                    .get("points")
                    .arr()
                    .iter()
                    .filter_map(|p| Some((p.arr().first()?.num()?, p.arr().get(1)?.num()?)))
                    .collect(),
            ),
            "path" => path_d(style.get("d"))
                .or_else(|| path_d(style.get("path")))
                .and_then(|d| {
                    crate::mark::svgpath::parse(&d)
                        .into_iter()
                        .map(|s| s.points)
                        .find(|p| p.len() >= 3)
                }),
            _ => None,
        };
        if let Some(p) = pts.filter(|p| p.len() >= 3) {
            return Some(p.into_iter().map(|q| m.apply(q)).collect());
        }
        node.get("children").arr().iter().find_map(|c| walk(c, m))
    }
    walk(tree, Affine::default()).unwrap_or_default()
}

/// 一个节点里的几何：闭合多边形、开放折线（px，已变换）。
#[derive(Default)]
struct Geometry {
    closed: Vec<Vec<(f64, f64)>>,
    open: Vec<Vec<(f64, f64)>>,
}

impl Painter<'_> {
    /// 画一棵图形树。`frame` 把 px 映射到格，`m` 是外层变换（px）。
    pub fn draw(&mut self, tree: &Opt, frame: PxFrame, m: Affine) {
        // 闭包直接返回路径（SVG 字符串或 G 的命令数组，同 G2 的符号函数）：按默认颜色填充。
        let is_commands = tree
            .arr()
            .first()
            .is_some_and(|c| c.arr().first().and_then(Opt::str).is_some());
        if tree.str().is_some() || is_commands {
            let mut style = Opt::obj();
            style.obj_mut().set("d", tree.clone());
            let mut node = Opt::obj();
            node.obj_mut().set("type", Opt::from("path"));
            node.obj_mut().set("style", style);
            self.node(&node, frame, m, 1.0);
            return;
        }
        match tree {
            Opt::Arr(items) => {
                for item in items {
                    self.draw(item, frame, m);
                }
            }
            Opt::Obj(_) => self.node(tree, frame, m, 1.0),
            _ => {}
        }
    }

    fn node(&mut self, node: &Opt, frame: PxFrame, outer: Affine, inherited: f64) {
        let style = node.get("style");
        let kind = node.get("type").str().unwrap_or("g");
        let num = |k: &str| style.get(k).num().unwrap_or(0.0);
        // 变换：分组的 x / y 是平移；`transform` 绕 `transformOrigin`（`center` 取图形的锚点）。
        let anchor = match kind {
            "circle" | "ellipse" => (num("cx"), num("cy")),
            "rect" | "image" => (
                num("x") + num("width") / 2.0,
                num("y") + num("height") / 2.0,
            ),
            _ => (num("x"), num("y")),
        };
        let mut m = outer;
        if matches!(kind, "g" | "group") {
            m = m.then(&Affine::translate(num("x"), num("y")));
        }
        if let Some(t) = style.get("transform").str() {
            let origin = if matches!(kind, "g" | "group") {
                (0.0, 0.0)
            } else {
                anchor
            };
            m = m.then(&parse_transform(t, origin));
        }
        let ns = node_style(style, inherited * self.opacity_scale(), self.color);
        let mut geom = Geometry::default();
        match kind {
            "rect" => {
                let (x, y, w, h) = (num("x"), num("y"), num("width"), num("height"));
                geom.closed
                    .push(vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)]);
            }
            "circle" => {
                // 横纵 px 比例不同（按画布比例换算）时也画成视觉上的圆。
                let r = num("r");
                let k = (frame.scale.1 / (frame.aspect * frame.scale.0)).sqrt();
                geom.closed
                    .push(ellipse_points(num("cx"), num("cy"), r * k, r / k));
            }
            "ellipse" => {
                geom.closed
                    .push(ellipse_points(num("cx"), num("cy"), num("rx"), num("ry")))
            }
            "line" => geom
                .open
                .push(vec![(num("x1"), num("y1")), (num("x2"), num("y2"))]),
            "polyline" | "polygon" => {
                let pts: Vec<(f64, f64)> = style
                    .get("points")
                    .arr()
                    .iter()
                    .filter_map(|p| Some((p.arr().first()?.num()?, p.arr().get(1)?.num()?)))
                    .collect();
                if kind == "polygon" {
                    geom.closed.push(pts);
                } else {
                    geom.open.push(pts);
                }
            }
            "path" => {
                let d = path_d(style.get("d")).or_else(|| path_d(style.get("path")));
                for sub in d
                    .map(|d| crate::mark::svgpath::parse(&d))
                    .unwrap_or_default()
                {
                    if sub.closed || ns.fill.is_some() {
                        geom.closed.push(sub.points);
                    } else {
                        geom.open.push(sub.points);
                    }
                }
            }
            "text" => self.text(style, frame, m, inherited),
            "image" => self.image(style, frame, m),
            _ => {}
        }
        let to_cells = |pts: &Vec<(f64, f64)>| -> Vec<(f64, f64)> {
            pts.iter().map(|&p| frame.map(m.apply(p))).collect()
        };
        let closed: Vec<Vec<(f64, f64)>> = geom.closed.iter().map(to_cells).collect();
        let open: Vec<Vec<(f64, f64)>> = geom.open.iter().map(to_cells).collect();
        if !closed.is_empty() || !open.is_empty() {
            if let Some(shadow) = ns.shadow {
                self.shadow(&closed, &open, shadow, frame, &ns);
            }
            self.paint_geometry(&closed, &open, &ns, m.scale_factor(), frame);
        }
        for child in node.get("children").arr() {
            self.node(
                child,
                frame,
                m,
                inherited * style.get("opacity").num().unwrap_or(1.0),
            );
        }
    }

    fn opacity_scale(&self) -> f64 {
        self.opacity
    }

    /// 阴影：偏移后的半透明副本画在图形下面（模糊时再向外扩一圈更淡的）。
    fn shadow(
        &mut self,
        closed: &[Vec<(f64, f64)>],
        open: &[Vec<(f64, f64)>],
        shadow: Shadow,
        frame: PxFrame,
        ns: &NodeStyle,
    ) {
        let (ox, oy) = (shadow.dx * frame.scale.0, shadow.dy * frame.scale.1);
        let (bx, by) = (
            shadow.blur * frame.scale.0 / 2.0,
            shadow.blur * frame.scale.1 / 2.0,
        );
        let shift = |pts: &Vec<(f64, f64)>, dx: f64, dy: f64| -> Vec<(f64, f64)> {
            pts.iter().map(|&(x, y)| (x + dx, y + dy)).collect()
        };
        let priority = self.priority.saturating_sub(1);
        let ring = |painter: &mut Painter<'_>, alpha: f64, dx: f64, dy: f64| {
            painter.canvas.set_paint(
                Paint::opaque(shadow.color, priority, painter.element).with_opacity(alpha),
            );
            for poly in closed {
                if ns.fill.is_some() {
                    painter.canvas.fill_polygon(&shift(poly, ox + dx, oy + dy));
                } else {
                    painter.canvas.polyline(&shift(poly, ox + dx, oy + dy));
                }
            }
            for line in open {
                painter.canvas.polyline(&shift(line, ox + dx, oy + dy));
            }
        };
        if bx > 0.0 || by > 0.0 {
            for (dx, dy) in [(bx, 0.0), (-bx, 0.0), (0.0, by), (0.0, -by)] {
                ring(self, shadow.alpha * 0.5, dx, dy);
            }
        }
        ring(self, shadow.alpha, 0.0, 0.0);
    }

    fn paint_geometry(
        &mut self,
        closed: &[Vec<(f64, f64)>],
        open: &[Vec<(f64, f64)>],
        ns: &NodeStyle,
        scale: f64,
        frame: PxFrame,
    ) {
        if let Some(fill) = &ns.fill {
            let bbox = closed.iter().flatten().fold(
                (
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ),
                |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)),
            );
            let base = Paint::opaque(
                crate::mark::special::color_or_gradient(fill).unwrap_or(self.color),
                self.priority,
                self.element,
            )
            .with_opacity(ns.fill_alpha);
            match crate::texture::Texture::parse(fill).filter(|_| bbox.0.is_finite()) {
                Some(t) => {
                    let t = Arc::new(t);
                    let shade = crate::mark::texture_shader(&t, bbox, self.tint, self.canvas.sub());
                    let per_cell = t.per_cell(self.canvas.resolution());
                    self.canvas.set_shader(base, shade, per_cell);
                }
                None => self.canvas.set_paint(Paint {
                    color: self.tint.apply(base.color),
                    ..base
                }),
            }
            for poly in closed {
                self.canvas.fill_polygon(poly);
            }
        }
        let Some(stroke) = ns.stroke else { return };
        if ns.line_width <= 0.0 && ns.fill.is_some() {
            return;
        }
        // 不到 2×2 格的填充图形（手柄、图例符号）：描边会把整个填充盖住，只画填充。
        let tiny = closed.iter().flatten().fold(
            (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ),
            |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)),
        );
        if ns.fill.is_some() && open.is_empty() && tiny.2 - tiny.0 < 2.0 && tiny.3 - tiny.1 < 2.0 {
            return;
        }
        self.canvas.set_paint(
            Paint::opaque(self.tint.apply(stroke), self.priority + 1, self.element)
                .with_opacity(ns.stroke_alpha),
        );
        // 线宽：比 1px 粗的线沿法向多画几条（每个子像素一条）。
        let (sx, sy) = self.canvas.sub();
        let width_cells = ns.line_width * scale * frame.scale.0;
        let extra = ((width_cells * f64::from(sx)).round() as i32 - 1).clamp(0, 6);
        let mut lines: Vec<Vec<(f64, f64)>> = open.to_vec();
        for poly in closed {
            let mut ring = poly.clone();
            ring.extend(poly.first());
            lines.push(ring);
        }
        for line in &lines {
            let segments: Vec<Vec<(f64, f64)>> = if ns.dashed {
                dash(line)
            } else {
                vec![line.clone()]
            };
            for seg in &segments {
                for k in 0..=extra {
                    let o = (f64::from(k) - f64::from(extra) / 2.0) / f64::from(sx);
                    let oy = o * f64::from(sx) / f64::from(sy);
                    let moved: Vec<(f64, f64)> =
                        seg.iter().map(|&(x, y)| (x + o, y + oy)).collect();
                    self.canvas.polyline(&moved);
                }
            }
        }
    }

    fn text(&mut self, style: &Opt, frame: PxFrame, m: Affine, inherited: f64) {
        let text = match style.get("text") {
            Opt::Str(s) => s.to_string(),
            Opt::Num(n) => crate::data::Value::Num(*n).to_string(),
            _ => return,
        };
        let text = crate::mark::special::unescape_unicode(&text);
        if text.trim().is_empty() {
            return;
        }
        let num = |k: &str| style.get(k).num().unwrap_or(0.0);
        let (x, y) = frame.map(m.apply((num("x"), num("y"))));
        let color = style
            .get("fill")
            .str()
            .and_then(crate::mark::special::color_or_gradient)
            .unwrap_or(self.color);
        let alpha = inherited
            * self.opacity
            * style.get("opacity").num().unwrap_or(1.0)
            * style.get("fillOpacity").num().unwrap_or(1.0)
            * style
                .get("fill")
                .str()
                .and_then(Rgb::parse_alpha)
                .unwrap_or(1.0);
        let (fg, dim) = self.theme.apply_opacity(self.tint.apply(color), alpha);
        let bold = matches!(style.get("fontWeight"), Opt::Str(s) if &**s == "bold" || s.parse::<f64>().is_ok_and(|w| w >= 600.0))
            || style.get("fontWeight").num().is_some_and(|w| w >= 600.0);
        let st = Style {
            fg: Some(fg),
            bg: None,
            attrs: dim | if bold { attr::BOLD } else { 0 },
        };
        let align = style.get("textAlign").str().unwrap_or("start");
        let baseline = style.get("textBaseline").str().unwrap_or("alphabetic");
        let font_size = style.get("fontSize").num().unwrap_or(12.0);
        let w = unicode_width::UnicodeWidthStr::width(text.as_str()) as f64;
        let lines = place_text(&text, (x, y), w, align, baseline, font_size, m.angle());
        match lines {
            TextPlacement::Row { x, y, scaled } => {
                if scaled {
                    self.effects.scaled.push((x, y, text, st, self.element));
                } else {
                    let mut cx = x;
                    for ch in text.chars() {
                        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as i32;
                        if cw == 0 {
                            continue;
                        }
                        self.glyphs.push((cx, y, ch, st, self.element));
                        cx += cw;
                    }
                }
            }
            TextPlacement::Column { x, y, text } => {
                self.effects.vertical.push((x, y, text, st, self.element));
            }
        }
    }

    /// 图片节点：按半块（上下两个像素）直接写成字形，与画布分辨率无关。
    fn image(&mut self, style: &Opt, frame: PxFrame, m: Affine) {
        let num = |k: &str| style.get(k).num().unwrap_or(0.0);
        let src = style
            .get("src")
            .str()
            .or_else(|| style.get("img").str())
            .unwrap_or("");
        let (x0, y0) = frame.map(m.apply((num("x"), num("y"))));
        let (x1, y1) = frame.map(m.apply((num("x") + num("width"), num("y") + num("height"))));
        let (left, top) = (x0.min(x1).round() as i32, y0.min(y1).round() as i32);
        let cols = ((x1 - x0).abs().round() as i32).max(1);
        let rows = ((y1 - y0).abs().round() as i32).max(1);
        let image = self
            .images
            .and_then(|s| s.get(src))
            .filter(|i| i.rgba.is_some());
        let Some(image) = image else {
            self.glyphs.push((
                left + cols / 2,
                top + rows / 2,
                '▣',
                Style::fg(self.color),
                self.element,
            ));
            return;
        };
        for r in 0..rows {
            for c in 0..cols {
                let u0 = f64::from(c) / f64::from(cols);
                let u1 = f64::from(c + 1) / f64::from(cols);
                let half = |k: i32| {
                    let v0 = (f64::from(r) + f64::from(k) / 2.0) / f64::from(rows);
                    image
                        .sample_area(u0, v0, u1, v0 + 0.5 / f64::from(rows))
                        .filter(|(_, a)| *a > 0.3)
                        .map(|(c, _)| self.tint.apply(c))
                };
                let (top_c, bottom_c) = (half(0), half(1));
                if top_c.is_none() && bottom_c.is_none() {
                    continue;
                }
                let (ch, st) = match (top_c, bottom_c) {
                    (Some(t), Some(b)) => (
                        '▀',
                        Style {
                            fg: Some(t),
                            bg: Some(b),
                            attrs: 0,
                        },
                    ),
                    (Some(t), None) => ('▀', Style::fg(t)),
                    (None, Some(b)) => ('▄', Style::fg(b)),
                    (None, None) => unreachable!(),
                };
                self.glyphs.push((left + c, top + r, ch, st, self.element));
            }
        }
    }
}

/// 在一块区域（格：x, y, 宽, 高）里画图形树：组件（slider 手柄、图例符号）没有 mark 的画布，
/// 用临时的盲文画布画完合成进 `raster`。`frame` 是画布坐标（不是区域坐标）。
#[allow(clippy::too_many_arguments)]
pub fn render_tree(
    raster: &mut crate::raster::Raster,
    theme: &Theme,
    tree: &Opt,
    frame: PxFrame,
    m: Affine,
    region: (i32, i32, i32, i32),
    color: Rgb,
    images: Option<&crate::image::ImageStore>,
) {
    let (rx, ry, rw, rh) = region;
    if rw <= 0 || rh <= 0 {
        return;
    }
    let mut canvas = Canvas::new(crate::canvas::Resolution::Braille, rw as u32, rh as u32);
    let local = PxFrame {
        origin: (
            frame.origin.0 - f64::from(rx),
            frame.origin.1 - f64::from(ry),
        ),
        ..frame
    };
    let mut glyphs = Vec::new();
    let mut effects = Effects::default();
    Painter {
        canvas: &mut canvas,
        glyphs: &mut glyphs,
        effects: &mut effects,
        theme,
        priority: 900,
        element: crate::raster::NO_ELEMENT,
        opacity: 1.0,
        tint: Tint::default(),
        color,
        images,
    }
    .draw(tree, local, m);
    canvas.composite(raster, rx, ry);
    for (x, y, ch, st, _) in glyphs {
        raster.put(x + rx, y + ry, ch, st);
    }
    for (x, y, text, st, _) in effects.vertical {
        raster.vertical_text(x + rx, y + ry, &text, st, i32::MAX);
    }
    for (x, y, text, st, _) in effects.scaled {
        if raster
            .put_scaled(x + rx, y + ry, &text, st, i32::MAX)
            .is_none()
        {
            raster.text(x + rx, y + ry, &text, st, i32::MAX);
        }
    }
}

/// 半透明覆盖一格（遮罩、阴影、光晕）：背景（没有时用 `page`）与前景都向 `color` 混合 `alpha`。
pub fn tint_cell(cell: &mut crate::raster::Cell, color: Rgb, alpha: f64, page: Rgb) {
    let under = cell.bg.unwrap_or(page);
    cell.bg = Some(under.lerp(color, alpha));
    if let Some(fg) = cell.fg {
        cell.fg = Some(fg.lerp(color, alpha));
    }
}

/// 符号名 → 字形（图例 `itemMarker`、slider `handleIconShape`）：G2 的符号名、或者一个字符本身。
pub fn symbol_glyph(name: &str) -> Option<char> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Some(c);
    }
    Some(match name {
        "line" | "hyphen" | "dash" | "smooth" | "hv" | "vh" | "hvh" | "vhv" | "trail" => '━',
        "point" | "circle" | "dot" => '●',
        "hollow" | "hollowCircle" | "hollowPoint" => '○',
        "square" | "rect" => '■',
        "hollowSquare" => '□',
        "diamond" => '◆',
        "hollowDiamond" => '◇',
        "triangle" | "triangle-up" => '▲',
        "triangleDown" | "triangle-down" => '▼',
        "hollowTriangle" => '△',
        "cross" => '×',
        "plus" => '+',
        "hexagon" => '⬢',
        "bowtie" => '⋈',
        "tick" => '|',
        "star" => '★',
        "heart" => '♥',
        "arrow" => '➤',
        _ => return None,
    })
}

/// 虚线：按格交替（一格画、一格空），与折线的 `lineDash` 一致。
fn dash(line: &[(f64, f64)]) -> Vec<Vec<(f64, f64)>> {
    let mut out = Vec::new();
    let mut cur: Vec<(f64, f64)> = Vec::new();
    let mut travelled = 0.0;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = ((b.0 - a.0).powi(2) + ((b.1 - a.1) * 2.0).powi(2)).sqrt();
        let steps = (len * 2.0).ceil().max(1.0) as usize;
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let on = ((travelled + len * t) as i64) % 2 == 0;
            if on {
                cur.push(p);
            } else if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        }
        travelled += len;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// 文字放置结果。
#[derive(Debug, Clone, PartialEq)]
pub enum TextPlacement {
    /// 横排：左端格、行，是否放大两倍。
    Row {
        /// 左端列。
        x: i32,
        /// 行。
        y: i32,
        /// 放大两倍。
        scaled: bool,
    },
    /// 竖排：列、首行、文字（从上往下一行一个字）。
    Column {
        /// 列。
        x: i32,
        /// 首行。
        y: i32,
        /// 从上到下的字。
        text: String,
    },
}

/// 字号放大的阈值（px）：G2 正文 12px、标题 14px，≥ 24px 的字（统计卡片、仪表盘中心数字）放大两倍。
pub const BIG_FONT: f64 = 24.0;

/// 文字在格子里的位置：`(x, y)` 是锚点（格），`w` 是显示宽度，`angle` 是旋转角（度）。
/// 旋转角就近取 0 / 90 / 180 / 270：±90° 竖排（每个字正立，按阅读顺序从上往下；-90° 时锚点在文字末端），
/// 180° 按水平写（终端里倒过来的字读不出来）。
pub fn place_text(
    text: &str,
    (x, y): (f64, f64),
    w: f64,
    align: &str,
    baseline: &str,
    font_size: f64,
    angle: f64,
) -> TextPlacement {
    let a = angle.rem_euclid(360.0);
    let vertical = (45.0..135.0).contains(&a) || (225.0..315.0).contains(&a);
    if vertical {
        let chars: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
        let n = chars.len() as f64;
        // 每个字正立、按阅读顺序从上往下排；逆时针 90°（从下往上读）只影响对齐的那一端。
        let upward = (225.0..315.0).contains(&a);
        let text: String = chars.iter().collect();
        // 文字方向上的对齐（start / center / end）沿竖直方向。
        let start = match (align, upward) {
            ("center" | "middle", _) => y - n / 2.0,
            ("end" | "right", false) | ("start" | "left", true) => y - n,
            _ => y,
        };
        return TextPlacement::Column {
            x: x.floor() as i32,
            y: start.round() as i32,
            text,
        };
    }
    let scaled = font_size >= BIG_FONT;
    let (w, h) = if scaled { (w * 2.0, 2.0) } else { (w, 1.0) };
    let left = match align {
        "center" | "middle" => x - w / 2.0,
        "end" | "right" => x - w,
        _ => x,
    };
    let top = match baseline {
        "top" | "hanging" => y,
        "bottom" | "alphabetic" | "ideographic" => y - h,
        _ => y - h / 2.0,
    };
    TextPlacement::Row {
        x: left.round() as i32,
        y: top.round() as i32,
        scaled,
    }
}

#[cfg(test)]
#[path = "shape_test.rs"]
mod tests;
