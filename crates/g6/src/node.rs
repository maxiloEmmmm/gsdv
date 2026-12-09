//! 节点：类型 → 形状，合并后的样式 → 尺寸、配色、标签、图标、圆环分段。

use crate::color;
use crate::style::Ctx;
use crate::theme::{Kind, TABLEAU, named};
use crate::value::{Datum, id, num, size, text, truthy};
use diagram::diag::WarningKind;
use diagram::network::{LabelTurn, NetLabel, NetNode, NetPort, Placement};
use serde_json::{Map, Value};
use vizshape::geom::{Paint, Symbol};
use vizshape::motion::Pulse;

/// 节点上不画但可以安全忽略的样式（交互、动画、层级、渲染器细节）。
const SILENT: &[&str] = &[
    "cursor",
    "zIndex",
    "draggable",
    "droppable",
    "pointerEvents",
    "labelIsBillboard",
    "isBillboard",
    "labelZIndex",
    "iconZIndex",
    "portZIndex",
    "badgeZIndex",
    "haloZIndex",
    "transform",
    "class",
    "labelTextBaseline",
    "labelTextAlign",
    "labelLineHeight",
    "labelFontFamily",
    "labelFontStyle",
    "labelFontVariant",
    "labelLetterSpacing",
    "labelCursor",
    "labelPadding",
    "labelOpacity",
    "labelBackgroundFill",
    "labelBackgroundOpacity",
    "labelBackgroundRadius",
    "labelBackgroundPadding",
    "labelBackgroundStroke",
    "labelBackgroundLineWidth",
    "labelBackgroundFillOpacity",
    "iconFontFamily",
    "iconFontWeight",
    "iconOpacity",
    "iconTextAlign",
    "iconTextBaseline",
    "iconLineHeight",
    "fillOpacity",
    "strokeOpacity",
    "opacity",
    "lineJoin",
    "lineCap",
    "shadowColor",
    "shadowBlur",
    "shadowOffsetX",
    "shadowOffsetY",
    "shadowType",
    "z",
    "donutOpacity",
    "donutLineWidth",
    "donutStroke",
    "innerR",
    "outerR",
    "collapsed",
    "childrenNode",
    "childrenData",
    "labelMaxLines",
    "visibility",
    "states",
    "labelTextOverflow",
    "increasedLineWidthForHitTesting",
    "anchorPoints",
    "label",
    "halo",
    "port",
    "ports",
    "badge",
    "badges",
    "icon",
    "iconWidth",
    "iconHeight",
    "radius",
    "direction",
    "portLinkToCenter",
    "haloStroke",
    "haloLineWidth",
    "haloStrokeOpacity",
    "haloOpacity",
    "haloFill",
    "haloLineDash",
    "labelWordWrapWidth",
    "iconRadius",
];

/// 认识并画出来的样式键。
const USED: &[&str] = &[
    "size",
    "x",
    "y",
    "fill",
    "stroke",
    "lineWidth",
    "lineDash",
    "labelText",
    "labelPlacement",
    "labelOffsetX",
    "labelOffsetY",
    "labelFontSize",
    "labelFontWeight",
    "labelFill",
    "labelFillOpacity",
    "labelBackground",
    "labelWordWrap",
    "labelMaxWidth",
    "iconText",
    "iconFill",
    "iconFontSize",
    "iconSrc",
    "src",
    "img",
    "donuts",
    "donutPalette",
    "innerHTML",
    "labelTransform",
    "breathe",
    "ripple",
];

/// 节点 / combo 的标签位置。示例：`"bottom"` -> `Bottom`；`"left-top"` -> `TopLeft`；未知 -> `None`。
pub fn placement(s: &str) -> Option<Placement> {
    Some(match s {
        "center" => Placement::Center,
        "top" => Placement::Top,
        "bottom" => Placement::Bottom,
        "left" => Placement::Left,
        "right" => Placement::Right,
        "top-left" | "left-top" => Placement::TopLeft,
        "top-right" | "right-top" => Placement::TopRight,
        "bottom-left" | "left-bottom" => Placement::BottomLeft,
        "bottom-right" | "right-bottom" => Placement::BottomRight,
        _ => return None,
    })
}

/// 标签（`label: false` 或没有 `labelText` 时 `None`）。`base` 是元素宽，`labelMaxWidth: '200%'` 按它算。
///
/// 示例：`{labelText: "a", labelPlacement: "top"}` -> 文字 a、在上方、12px。
pub fn label(
    ctx: &mut Ctx,
    m: &Map<String, Value>,
    kind: Kind,
    base: f64,
    max_chars: usize,
) -> Option<NetLabel> {
    if m.get("label").is_some_and(|v| !truthy(v)) {
        return None;
    }
    let mut t = text(m.get("labelText")?)?;
    if t.chars().count() > max_chars {
        ctx.eval.warnings.push(
            WarningKind::Degraded,
            format!(
                "{} label longer than {max_chars} characters was truncated",
                kind.key()
            ),
        );
        t = t.chars().take(max_chars).collect();
    }
    if t.trim().is_empty() {
        return None;
    }
    let p = m.get("labelPlacement").and_then(text);
    let placement = match (kind, p.as_deref()) {
        (Kind::Edge, Some("start")) => Placement::Ratio(0.0),
        (Kind::Edge, Some("end")) => Placement::Ratio(1.0),
        (Kind::Edge, Some("center") | None) => Placement::Ratio(0.5),
        (Kind::Edge, Some(_)) => match m.get("labelPlacement").and_then(num) {
            Some(r) => Placement::Ratio(r.clamp(0.0, 1.0)),
            None => Placement::Ratio(0.5),
        },
        (_, Some(s)) => placement(s).unwrap_or_else(|| {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                format!("{} labelPlacement `{s}` unknown; using bottom", kind.key()),
            );
            Placement::Bottom
        }),
        (_, None) => Placement::Bottom,
    };
    let weight = m.get("labelFontWeight");
    let bold = weight
        .and_then(text)
        .is_some_and(|w| w == "bold" || w == "bolder")
        || weight.and_then(num).is_some_and(|w| w >= 600.0);
    let wrap = m
        .get("labelWordWrap")
        .is_some_and(truthy)
        .then(|| match m.get("labelMaxWidth") {
            Some(Value::String(s)) if s.ends_with('%') => {
                s.trim_end_matches('%').parse::<f64>().unwrap_or(200.0) / 100.0 * base
            }
            Some(v) => num(v).unwrap_or(base * 2.0),
            None => base * 2.0,
        });
    let turn = match kind {
        // 与 G6 一样默认沿边转（`labelAutoRotate` 默认真，不倒读），`false` 横排；终端总是横排。
        // 对照：转与不转容差分一样，严格分转了略好（edges 62.2 -> 61.4），带底色斜着读得清。
        Kind::Edge if m.get("labelAutoRotate").is_none_or(truthy) => LabelTurn::AlongEdge,
        Kind::Node => node_turn(m),
        _ => LabelTurn::None,
    };
    Some(NetLabel {
        text: t,
        placement,
        offset: (
            m.get("labelOffsetX").and_then(num).unwrap_or(0.0),
            m.get("labelOffsetY").and_then(num).unwrap_or(0.0),
        ),
        font_size: m.get("labelFontSize").and_then(num).unwrap_or(12.0),
        bold,
        // `labelOpacity`（状态样式里常见）再淡一层。
        color: ctx.color(m, "labelFill", "labelFillOpacity").map(|c| {
            let lo = m
                .get("labelOpacity")
                .and_then(num)
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
            color::over(c, lo as f32, ctx.bg)
        }),
        background: m.get("labelBackground").is_some_and(truthy),
        wrap,
        turn,
    })
}

/// 节点标签的旋转：`labelTransform` 里的旋转 / 平移是标签自己的（绕锚点）；否则节点的 `transform` 里有旋转时
/// 标签随整个节点绕中心转（节点 `transform` 的平移会移动节点，不支持，忽略）。
///
/// 示例：`{labelTransform: [["rotate", 90], ["translate", 18]]}` -> `Label { π/2, (18, 0) }`；
/// `{transform: [["rotate", 90]]}` -> `Element(π/2)`；都没有 -> `None`。
fn node_turn(m: &Map<String, Value>) -> LabelTurn {
    if let Some((angle, (tx, ty))) = m.get("labelTransform").and_then(transform)
        && (angle != 0.0 || tx != 0.0 || ty != 0.0)
    {
        // 总平移 T 是在未转的坐标系里；`LabelTurn::Label` 的平移沿转过的坐标轴：shift = R(-θ) T。
        let (s, c) = angle.sin_cos();
        return LabelTurn::Label {
            angle,
            shift: (tx * c + ty * s, -tx * s + ty * c),
        };
    }
    match m.get("transform").and_then(transform) {
        Some((angle, _)) if angle != 0.0 => LabelTurn::Element(angle),
        _ => LabelTurn::None,
    }
}

/// G 的变换（`[["rotate", 度], ["translate", x, y]]` 数组，或 `"rotate(90deg) translate(18px, 0)"` 串）
/// → (总转角（弧度，顺时针）, 总平移)：按书写顺序复合（后写的先作用于点，与 CSS 一样），点 p 变成
/// `R(θ) p + T`。不认识的操作（scale 等）忽略；非有限值丢弃；角度限在 ±3600°、平移 ±1e4。
///
/// 示例：`[["rotate", 90], ["translate", 18]]` -> `(π/2, (0, 18))`；`"translate(5px, 0) rotate(180deg)"` ->
/// `(π, (5, 0))`；`"scale(2)"` -> `(0, (0, 0))`。
fn transform(v: &Value) -> Option<(f64, (f64, f64))> {
    let ops: Vec<(String, Vec<f64>)> = match v {
        Value::Array(a) => a
            .iter()
            .take(16)
            .filter_map(|op| {
                let op = op.as_array()?;
                let name = op.first()?.as_str()?.to_string();
                let args = op[1..].iter().filter_map(num).collect();
                Some((name, args))
            })
            .collect(),
        Value::String(s) => s
            .split(')')
            .take(16)
            .filter_map(|part| {
                let (name, args) = part.split_once('(')?;
                let args = args
                    .split([',', ' '])
                    .filter(|a| !a.trim().is_empty())
                    .filter_map(|a| {
                        let a = a.trim();
                        let a = a.strip_suffix("deg").or(a.strip_suffix("px")).unwrap_or(a);
                        a.parse::<f64>().ok()
                    })
                    .collect();
                Some((name.trim().to_string(), args))
            })
            .collect(),
        _ => return None,
    };
    let (mut angle, mut t) = (0.0f64, (0.0f64, 0.0f64));
    let fin = |x: f64, lim: f64| {
        if x.is_finite() {
            x.clamp(-lim, lim)
        } else {
            0.0
        }
    };
    for (name, args) in ops {
        let arg = |i: usize| args.get(i).copied().map_or(0.0, |x| fin(x, 1.0e4));
        match name.as_str() {
            "rotate" => angle += fin(args.first().copied().unwrap_or(0.0), 3600.0).to_radians(),
            "translate" | "translateX" | "translateY" => {
                let (dx, dy) = match name.as_str() {
                    "translateX" => (arg(0), 0.0),
                    "translateY" => (0.0, arg(0)),
                    _ => (arg(0), arg(1)),
                };
                let (s, c) = angle.sin_cos();
                t = (t.0 + dx * c - dy * s, t.1 + dx * s + dy * c);
            }
            _ => {}
        }
    }
    Some((angle, t))
}

/// 填充与描边（`lineWidth` 0 时不描边）。示例：`{fill: red, lineWidth: 2, stroke: blue}` -> 红底蓝边 2px。
pub fn paint(ctx: &Ctx, m: &Map<String, Value>) -> Paint {
    let fill = ctx.color(m, "fill", "fillOpacity");
    let width = m
        .get("lineWidth")
        .and_then(num)
        .unwrap_or(0.0)
        .clamp(0.0, 100.0);
    Paint {
        fill,
        no_fill: fill.is_none(),
        stroke: ctx.color(m, "stroke", "strokeOpacity"),
        stroke_width: Some(width as f32),
        dashed: m.get("lineDash").is_some_and(dashed),
        text: None,
    }
}

/// 虚线：非零数字或含非零项的数组。示例：`[4, 2]` -> true；`0` -> false。
pub fn dashed(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.iter().filter_map(num).any(|x| x > 0.0),
        _ => num(v).is_some_and(|x| x > 0.0),
    }
}

/// 样式键 `k` 写在哪里（JSON 指针）：选项的 `node.style.k`，否则第一个写了它的数据元素的 `style.k`。
///
/// 示例：`{"node": {"style": {"fooo": 1}}}` -> `/node/style/fooo`；只在第 3 个节点里 -> `/data/nodes/2/style/fooo`。
pub(crate) fn style_pointer(ctx: &Ctx, kind: Kind, k: &str) -> Option<String> {
    let key = crate::parse::pointer_key(k);
    if ctx
        .section(kind)
        .and_then(|s| s.get("style"))
        .and_then(|s| s.get(k))
        .is_some()
    {
        return Some(format!("/{}/style/{key}", kind.key()));
    }
    let list = match kind {
        Kind::Node => "nodes",
        Kind::Edge => "edges",
        Kind::Combo => "combos",
    };
    let items = ctx.options.get("data")?.get(list)?.as_array()?;
    let i = items
        .iter()
        .position(|d| d.get("style").and_then(|s| s.get(k)).is_some())?;
    Some(format!("/data/{list}/{i}/style/{key}"))
}

/// 样式键 `k` 的值写错了：给一条 `Unknown` 警告，能找到位置时带上（[`style_pointer`]）。
///
/// 示例：`warn_style(ctx, Kind::Edge, "flow", "…")` -> 警告指向 `/edge/style/flow` 或第一个写了它的数据元素。
pub(crate) fn warn_style(ctx: &mut Ctx, kind: Kind, k: &str, message: String) {
    match style_pointer(ctx, kind, k) {
        Some(p) => ctx.eval.warnings.push_at(WarningKind::Unknown, p, message),
        None => ctx.eval.warnings.push(WarningKind::Unknown, message),
    }
}

/// 不认识的样式键给一条警告（每个键一次）。示例：`foo` -> "node style `foo` is not supported"。
pub fn warn_unknown(
    ctx: &mut Ctx,
    kind: Kind,
    m: &Map<String, Value>,
    used: &[&str],
    silent: &[&str],
) {
    for (k, v) in m {
        if used.contains(&k.as_str()) || silent.contains(&k.as_str()) {
            continue;
        }
        if k.starts_with("badge") || k.starts_with("port") || k.starts_with("halo") {
            continue;
        }
        if v.is_null() || v == &Value::Bool(false) {
            continue;
        }
        let message = format!("{} style `{k}` is not supported; ignored", kind.key());
        match style_pointer(ctx, kind, k) {
            Some(p) => ctx.eval.warnings.push_at(WarningKind::Ignored, p, message),
            None => ctx.eval.warnings.push(WarningKind::Ignored, message),
        }
    }
}

/// 解析一个节点。`palette` 是色板颜色。示例：`{id: "a", style: {x: 10, y: 20}}` -> 圆、32px、坐标 (10,20)。
pub fn node(ctx: &mut Ctx, datum: &Datum, palette: Option<&str>, max_chars: usize) -> NetNode {
    let ty = ctx.element_type(Kind::Node, datum);
    let m = ctx.style(Kind::Node, datum, palette);
    let (w, h) = m.get("size").and_then(size).unwrap_or((32.0, 32.0));
    // 节点尺寸限在 1..=1000px：更大的值来自病态输入，会让终端排版铺满几百万格。
    let (w, h) = (w.clamp(1.0, 1_000.0), h.clamp(1.0, 1_000.0));
    let radius = m.get("radius").and_then(num).unwrap_or(0.0);
    let shape = match ty.as_str() {
        // `breathing-circle` / `ripple-circle`（G6 官方示例的动效节点）：圆，动效见 [`crate::pulse`]。
        "circle" | crate::pulse::BREATHING_CIRCLE | crate::pulse::RIPPLE_CIRCLE => Symbol::Circle,
        "rect" if radius > 0.0 => Symbol::Round,
        "rect" => Symbol::Rect,
        "ellipse" => Symbol::Ellipse,
        "diamond" => Symbol::Diamond,
        "star" => Symbol::Star,
        "hexagon" => Symbol::PointyHexagon,
        "donut" => Symbol::Donut,
        "triangle" => match m.get("direction").and_then(text).as_deref() {
            Some("down") => Symbol::FlippedTriangle,
            Some("left") => Symbol::TriangleLeft,
            Some("right") => Symbol::TriangleRight,
            _ => Symbol::Triangle,
        },
        "image" => {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                "image nodes are drawn as rounded boxes (images are not loaded)",
            );
            Symbol::Round
        }
        "html" => {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                "html nodes are drawn as boxes (no HTML rendering)",
            );
            Symbol::Rect
        }
        other => {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                format!("node type `{other}` is not supported; drawn as a circle"),
            );
            Symbol::Circle
        }
    };
    let pulses = crate::pulse::pulses(ctx, &ty, &m);
    // 呼吸的光晕取代静态光晕（G6 示例里 halo 的线宽由动画驱动）。
    let halo = halo(ctx, &m, "fill")
        .filter(|_| !pulses.iter().any(|p| matches!(p, Pulse::Breathe { .. })));
    if m.get("badges")
        .is_some_and(|b| b.as_array().is_some_and(|a| !a.is_empty()))
    {
        ctx.eval
            .warnings
            .push(WarningKind::Ignored, "node badges are not drawn");
    }
    let ports = ports(ctx, &m);
    warn_unknown(ctx, Kind::Node, &m, USED, SILENT);
    let mut p = paint(ctx, &m);
    if matches!(ty.as_str(), "image" | "html") && p.stroke_width.is_some_and(|w| w <= 0.0) {
        // 图片 / HTML 节点没有填色时画个浅框，免得整个节点不可见。
        p.stroke_width = Some(1.0);
    }
    let position = match (m.get("x").and_then(num), m.get("y").and_then(num)) {
        (Some(x), Some(y)) => Some((x, y)),
        (Some(x), None) => Some((x, 0.0)),
        (None, Some(y)) => Some((0.0, y)),
        _ => None,
    };
    let mut label = label(ctx, &m, Kind::Node, w, max_chars);
    // 节点 `transform: rotate` 只转标签：圆不受影响，其他形状画成不转的。
    if let Some(LabelTurn::Element(a)) = label.as_ref().map(|l| l.turn)
        && !matches!(shape, Symbol::Circle | Symbol::Donut)
        && (a / std::f64::consts::TAU).fract().abs() > 1e-9
    {
        ctx.eval.warnings.push(
            WarningKind::Degraded,
            "node `transform: rotate` turns the label only; the shape is drawn unrotated",
        );
    }
    let icon_text = m
        .get("iconText")
        .and_then(text)
        .filter(|t| !t.trim().is_empty());
    let icon = icon_text.map(|t| NetLabel {
        text: t.chars().take(max_chars).collect(),
        placement: Placement::Center,
        offset: (0.0, 0.0),
        font_size: m
            .get("iconFontSize")
            .and_then(num)
            .unwrap_or(w.min(h) * 0.5),
        bold: false,
        color: ctx.color(&m, "iconFill", "iconOpacity"),
        background: false,
        wrap: None,
        turn: LabelTurn::None,
    });
    if ty == "html"
        && label.is_none()
        && let Some(html) = m.get("innerHTML").and_then(text)
    {
        // HTML 节点只留文字（去掉标签），放在框里。
        let plain = strip_tags(&html);
        if !plain.trim().is_empty() {
            label = Some(NetLabel {
                text: plain.chars().take(max_chars).collect(),
                placement: Placement::Center,
                offset: (0.0, 0.0),
                font_size: 12.0,
                bold: false,
                color: ctx.color(&m, "labelFill", "labelFillOpacity"),
                background: false,
                wrap: Some(w),
                turn: LabelTurn::None,
            });
        }
    }
    let donut = if shape == Symbol::Donut {
        donuts(ctx, &m)
    } else {
        Vec::new()
    };
    NetNode {
        id: String::new(),
        shape,
        size: (w, h),
        position,
        combo: None,
        paint: p,
        label,
        icon,
        donut,
        halo,
        ports,
        pulses,
    }
}

/// 桩的位置名 → 比例（G6 `PORT_MAP`）；数组 `[x, y]` 原样；没给是左边。示例：`"left"` -> `(0, 0.5)`；`[1, 0]` -> `(1, 0)`。
fn port_at(v: Option<&Value>) -> (f64, f64) {
    match v {
        Some(Value::Array(a)) => (
            a.first().and_then(num).unwrap_or(0.5).clamp(-10.0, 10.0),
            a.get(1).and_then(num).unwrap_or(0.5).clamp(-10.0, 10.0),
        ),
        Some(Value::String(s)) => match s.to_ascii_lowercase().as_str() {
            "left" => (0.0, 0.5),
            "right" => (1.0, 0.5),
            "top" => (0.5, 0.0),
            "bottom" => (0.5, 1.0),
            "left-top" | "top-left" => (0.0, 0.0),
            "right-top" | "top-right" => (1.0, 0.0),
            "left-bottom" | "bottom-left" => (0.0, 1.0),
            "right-bottom" | "bottom-right" => (1.0, 1.0),
            _ => (0.5, 0.5),
        },
        // 没给位置时在左边（G6 `getPortXY` 的默认 `left`）。
        _ => (0.0, 0.5),
    }
}

/// 连接桩（`ports` 数组）：每项 `key`、`placement`、`r`（0 或没有是简单桩）、`linkToCenter` 与样式
/// （`fill` / `stroke` / `lineWidth`，缺省取节点的 `portFill` / `portStroke` / `portLineWidth`，再缺省同 G6 主题）。
/// `port: false` 时只留简单桩（G6 不画也不连非简单桩）。最多 64 个。
///
/// 示例：`[{key: "left", placement: "left", r: 4}]` -> 一个在左边中点、半径 4 的桩。
fn ports(ctx: &Ctx, m: &Map<String, Value>) -> Vec<NetPort> {
    let Some(Value::Array(list)) = m.get("ports") else {
        return Vec::new();
    };
    let shown = m.get("port").is_none_or(truthy);
    list.iter()
        .take(64)
        .enumerate()
        .filter_map(|(i, p)| {
            let p = p.as_object()?;
            // G6：显示桩时每项都画成小圆（半径 `r`，缺省 `portR`）；不显示时只留没给 `r` 的"简单桩"（一个连接点）。
            let own = p.get("r").and_then(num).filter(|r| *r > 0.0);
            let r = match (shown, own) {
                (true, Some(r)) => r,
                (true, None) => m.get("portR").and_then(num).unwrap_or(0.0),
                (false, None) => 0.0,
                (false, Some(_)) => return None,
            }
            .clamp(0.0, 100.0);
            // 桩的样式：节点的 port* 默认 < 桩自己的键。
            let mut s = Map::new();
            s.insert(
                "fill".into(),
                m.get("portFill")
                    .or(m.get("fill"))
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            s.insert(
                "stroke".into(),
                m.get("portStroke")
                    .cloned()
                    .unwrap_or_else(|| Value::String("#000000".into())),
            );
            s.insert(
                "strokeOpacity".into(),
                m.get("portStrokeOpacity")
                    .cloned()
                    .unwrap_or(serde_json::json!(0.65)),
            );
            s.insert(
                "lineWidth".into(),
                m.get("portLineWidth")
                    .cloned()
                    .unwrap_or(serde_json::json!(1)),
            );
            for (k, v) in p {
                s.insert(k.clone(), v.clone());
            }
            Some(NetPort {
                key: p.get("key").and_then(id).unwrap_or_else(|| i.to_string()),
                at: port_at(p.get("placement")),
                r,
                paint: paint(ctx, &s),
                link_to_center: p.get("linkToCenter").is_some_and(truthy),
            })
        })
        .collect()
}

/// 光晕（`halo: true` 时）：宽度 `haloLineWidth`（默认 12），颜色 `haloStroke`，没给时用元素的
/// `base` 键（节点是填充色、边是描边色），透明度 `haloStrokeOpacity`（默认 0.25）× `opacity`。
///
/// 示例：`{halo: true, fill: '#1783ff'}` -> `Some((12, 浅蓝))`；`{halo: false}` -> `None`。
pub fn halo(ctx: &Ctx, m: &Map<String, Value>, base: &str) -> Option<(f64, vizshape::style::Rgb)> {
    if !m.get("halo").is_some_and(truthy) {
        return None;
    }
    let c = m.get("haloStroke").or_else(|| m.get(base)).and_then(text)?;
    let (rgb, a) = color::parse(&c)?;
    let k = m.get("haloStrokeOpacity").and_then(num).unwrap_or(0.25);
    let o = m.get("opacity").and_then(num).unwrap_or(1.0);
    let alpha = (f64::from(a) * k * o).clamp(0.0, 1.0) as f32;
    let width = m
        .get("haloLineWidth")
        .and_then(num)
        .unwrap_or(12.0)
        .clamp(0.0, 200.0);
    (alpha > 0.0 && width > 0.0).then(|| (width, color::over(rgb, alpha, ctx.bg)))
}

/// 圆环分段：`donuts` 是数字或 `{value, color}` 的数组，没给颜色的按 `donutPalette`（默认 tableau）取。
///
/// 示例：`[1, 2]` -> `[(1, 蓝), (2, 橙)]`。
fn donuts(ctx: &Ctx, m: &Map<String, Value>) -> Vec<(f64, vizshape::style::Rgb)> {
    let Some(Value::Array(items)) = m.get("donuts") else {
        return Vec::new();
    };
    let palette: Vec<String> = match m.get("donutPalette") {
        Some(Value::String(s)) => named(s).map(|v| v.into_iter().map(String::from).collect()),
        Some(Value::Array(a)) => Some(a.iter().filter_map(text).collect()),
        _ => None,
    }
    .filter(|v: &Vec<String>| !v.is_empty())
    .unwrap_or_else(|| TABLEAU.iter().map(|s| s.to_string()).collect());
    items
        .iter()
        .take(256)
        .enumerate()
        .filter_map(|(i, it)| {
            let (v, c) = match it {
                Value::Object(o) => (
                    o.get("value").and_then(num).unwrap_or(1.0),
                    o.get("color").and_then(text),
                ),
                other => (num(other)?, None),
            };
            let c = c.unwrap_or_else(|| palette[i % palette.len()].clone());
            let (rgb, a) = color::parse(&c)?;
            Some((v, color::over(rgb, a, ctx.bg)))
        })
        .collect()
}

/// 去掉 HTML 标签，`<br>` / 块级结束标签换行，合并空白。示例：`"<b>A</b><br>B"` -> `"A\nB"`。
fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut tag = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match (in_tag, ch) {
            (false, '<') => {
                in_tag = true;
                tag.clear();
            }
            (true, '>') => {
                in_tag = false;
                let t = tag.trim().to_ascii_lowercase();
                if t.starts_with("br")
                    || t.starts_with("/div")
                    || t.starts_with("/p")
                    || t.starts_with("/li")
                {
                    out.push('\n');
                }
            }
            (true, c) => tag.push(c),
            (false, c) => out.push(c),
        }
    }
    out.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
