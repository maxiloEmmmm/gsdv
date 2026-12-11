//! 静态可画的插件（G6 `plugins` 里的 `title` / `legend` / `hull`）→ [`NetPlugins`]。
//!
//! 为什么在前端算：图例按元素的**数据字段**分组、颜色取元素合并后的样式，轮廓按成员 **id** 圈节点——这些只有
//! 前端知道；几何 IR 只认识外观。这里把它们算成纯外观数据（分类名 + 颜色 + 标记、成员下标、预混后的颜色），
//! 摆放交给 `diagram::network`（标题在上、图例在四周、轮廓在所有元素下面），所以 GUI、GPU、终端都画得出来。

use crate::color;
use crate::style::Ctx;
use crate::value::{Datum, num, object_key_order, path, text};
use diagram::diag::WarningKind;
use diagram::network::{
    HAlign, HullCorner, LabelTurn, LegendItem, LegendMarker, LegendSide, NetCombo, NetEdge,
    NetHull, NetLabel, NetLegend, NetNode, NetPlugins, NetTitle, Placement,
};
use serde_json::{Map, Value};
use std::collections::HashMap;
use vizshape::geom::{Role, Symbol};
use vizshape::style::Rgb;

/// 静态插件的输入：解析好的元素与它们的原始数据（下标对齐）。
pub struct Elements<'a> {
    /// 节点。
    pub nodes: &'a [NetNode],
    /// 节点数据（与 `nodes` 对齐）。
    pub node_json: &'a [&'a Value],
    /// 节点 id → 下标。
    pub node_index: &'a HashMap<String, usize>,
    /// 边。
    pub edges: &'a [NetEdge],
    /// 边数据（与 `edges` 对齐）。
    pub edge_json: &'a [&'a Value],
    /// combo。
    pub combos: &'a [NetCombo],
    /// combo 数据（与 `combos` 对齐）。
    pub combo_json: &'a [&'a Value],
}

/// 一项插件的类型名与选项对象（字符串项没有选项）。示例：`{type: "hull", members: [..]}` -> `("hull", Some(对象))`。
fn entry(v: &Value) -> Option<(&str, Option<&Map<String, Value>>)> {
    match v {
        Value::String(s) => Some((s.as_str(), None)),
        Value::Object(m) => Some((m.get("type")?.as_str()?, Some(m))),
        _ => None,
    }
}

/// 颜色选项按不透明度预混到背景上；没写或不认识时用 `default`。
///
/// 示例：`fill: "#1783FF"`、`fillOpacity` 缺省 0.2、白底 -> 很浅的蓝。
fn premixed(
    m: &Map<String, Value>,
    key: &str,
    opacity_key: &str,
    default: (&str, f64),
    bg: Rgb,
) -> Option<Rgb> {
    let src = m
        .get(key)
        .and_then(text)
        .unwrap_or_else(|| default.0.to_string());
    let (c, a) = color::parse(&src)?;
    let opacity = m
        .get(opacity_key)
        .and_then(num)
        .unwrap_or(default.1)
        .clamp(0.0, 1.0);
    Some(color::over(c, a * opacity as f32, bg))
}

/// 解析 `plugins` 里静态可画的项。不支持的项不在这里报（见 [`crate::interaction`]）。
///
/// 示例：`[{type: "legend", nodeField: "cluster"}]` -> 图例，节点按 `data.cluster` 分组、颜色取各组第一个节点的填充。
pub fn plugins(ctx: &mut Ctx, list: Option<&Value>, el: &Elements) -> NetPlugins {
    let mut out = NetPlugins::default();
    let Some(Value::Array(list)) = list else {
        return out;
    };
    for (ty, m) in list.iter().filter_map(entry) {
        let empty = Map::new();
        let m = m.unwrap_or(&empty);
        if m.get("enable").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        match ty {
            "title" => out.title = title(ctx, m),
            "legend" => out.legend = Some(legend(ctx, m, el)),
            "hull" => {
                if let Some(h) = hull(ctx, m, el) {
                    out.hulls.push(h);
                }
            }
            _ => {}
        }
    }
    out
}

/// 一个文字标签（横排、正中）。示例：`label("A", 16, true, 黑)` -> 粗体 16px。
fn label(text: String, font_size: f64, bold: bool, color: Option<Rgb>) -> NetLabel {
    NetLabel {
        text,
        placement: Placement::Center,
        offset: (0.0, 0.0),
        font_size: font_size.clamp(4.0, 96.0),
        bold,
        color,
        background: false,
        wrap: None,
        turn: LabelTurn::None,
    }
}

/// `title` 插件（G6 `plugins/title`）：`title`、`subtitle`、`align`、`spacing`、`titleFill` / `titleFontSize` /
/// `titleFontWeight`、`subtitleFill` / `subtitleFontSize`。没有 `title` 时不画。
///
/// 示例：`{type: "title", title: "Org chart", align: "center"}` -> 居中的粗体 16px 标题。
fn title(ctx: &mut Ctx, m: &Map<String, Value>) -> Option<NetTitle> {
    let main = m
        .get("title")
        .and_then(text)
        .filter(|t| !t.trim().is_empty())?;
    let bg = ctx.bg;
    // G6 的标题色固定是 #1D2129（不透明度 0.9 / 0.65）；暗色主题上读不出来，改用主题文字色。
    let base = if ctx.theme.dark {
        ctx.theme.text
    } else {
        "#1D2129"
    };
    let title_color = premixed(m, "titleFill", "titleFillOpacity", (base, 0.9), bg);
    let sub_color = premixed(m, "subtitleFill", "subtitleFillOpacity", (base, 0.65), bg);
    let weight_bold = |k: &str, default: bool| match m.get(k) {
        Some(Value::String(s)) => s == "bold" || s.parse::<f64>().is_ok_and(|w| w >= 600.0),
        Some(v) => num(v).map_or(default, |w| w >= 600.0),
        None => default,
    };
    let align = match m.get("align").and_then(Value::as_str) {
        Some("center") => HAlign::Center,
        Some("right") => HAlign::Right,
        _ => HAlign::Left,
    };
    Some(NetTitle {
        title: label(
            main,
            m.get("titleFontSize").and_then(num).unwrap_or(16.0),
            weight_bold("titleFontWeight", true),
            title_color,
        ),
        subtitle: m
            .get("subtitle")
            .and_then(text)
            .filter(|t| !t.trim().is_empty())
            .map(|t| {
                label(
                    t,
                    m.get("subtitleFontSize").and_then(num).unwrap_or(12.0),
                    weight_bold("subtitleFontWeight", false),
                    sub_color,
                )
            }),
        align,
        spacing: m.get("spacing").and_then(num).unwrap_or(8.0),
        gap: 8.0,
    })
}

/// 节点 / combo 的形状 → 图例标记（G6 `markerMapping`：矩形是方块、椭圆是圆，认不出的是圆）。
///
/// 示例：`Symbol::Round` -> `Shape(Rect)`；`Symbol::Ellipse` -> `Shape(Circle)`。
fn marker_of(shape: Symbol) -> LegendMarker {
    LegendMarker::Shape(match shape {
        Symbol::Rect | Symbol::Round => Symbol::Rect,
        Symbol::Triangle
        | Symbol::FlippedTriangle
        | Symbol::TriangleLeft
        | Symbol::TriangleRight => Symbol::Triangle,
        Symbol::Diamond => Symbol::Diamond,
        Symbol::Star => Symbol::Star,
        _ => Symbol::Circle,
    })
}

/// 一类元素的分组：`field` 是字段名（字符串）或返回字段名的表达式（G6 的 `nodeField` 回调返回的也是字段名），
/// 分类值是 `data[字段]`；空白的值跳过。顺序按 JS `Object.values`（整数样的值在前）。每组记下全部成员
/// （G6 `fieldMap`：点 / 悬停图例项时改它们的状态），`role` 把元素下标换成几何里的 Role。
///
/// 示例：三个节点 `cluster` 为 `a`、`b`、`a` -> `[(a, 第一个 a 的颜色, [Node(0), Node(2)]), (b, …, [Node(1)])]`。
fn groups(
    ctx: &mut Ctx,
    field: &Value,
    what: &str,
    role: fn(usize) -> Role,
    elems: Vec<(Datum<'_>, Rgb, LegendMarker)>,
) -> Vec<LegendItem> {
    let mut first: HashMap<String, (Rgb, LegendMarker, Vec<Role>)> = HashMap::new();
    let mut keys: Vec<String> = Vec::new();
    for (d, color, marker) in elems {
        let name = match ctx.eval.value(field, &d, what) {
            Some(Value::String(s)) => s,
            Some(v) => match text(&v) {
                Some(s) => s,
                None => continue,
            },
            None => continue,
        };
        let Some(value) = path(d.json, "data")
            .and_then(|data| data.get(&name))
            .and_then(text)
        else {
            continue;
        };
        if value.trim().is_empty() {
            continue;
        }
        first
            .entry(value.clone())
            .or_insert((color, marker, Vec::new()))
            .2
            .push(role(d.index));
        keys.push(value);
    }
    object_key_order(&keys)
        .into_iter()
        .filter_map(|k| {
            let (color, marker, members) = first.remove(&k)?;
            Some(LegendItem {
                label: k,
                color,
                marker,
                members,
            })
        })
        .collect()
}

/// 某类元素的分组字段：插件选项里的 `nodeField` / `edgeField` / `comboField`；没写时用这类元素色板的 `field`
/// （有意偏离：G6 不写字段时图例是空的，色板按字段分了颜色时图例就是这些颜色的说明）。
///
/// 示例：`legend: {}`、`node.palette: {field: "cluster"}` -> `"cluster"`。
fn field_of(ctx: &Ctx, m: &Map<String, Value>, key: &str, section: &str) -> Option<Value> {
    m.get(key).cloned().or_else(|| {
        ctx.options
            .get(section)
            .and_then(|s| s.get("palette"))
            .and_then(|p| p.get("field"))
            .filter(|f| f.is_string())
            .cloned()
    })
}

/// `legend` 插件（G6 `plugins/legend`）：`nodeField` / `edgeField` / `comboField`、`position`、`titleText`、
/// `itemLabelFontSize`、`itemMarkerSize`、`itemLabelFill`、`colPadding`。
///
/// 项的顺序与 G6 相同：节点、combo、边。点 / 悬停的交互（`trigger`）由 [`crate::interaction`] 解析。
///
/// 示例：`{type: "legend", nodeField: "cluster"}` -> 节点每个 `cluster` 值一项，在图的下方。
fn legend(ctx: &mut Ctx, m: &Map<String, Value>, el: &Elements) -> NetLegend {
    let default_fill = color::parse("#1783ff").map_or(Rgb(23, 131, 255), |c| c.0);
    let mut items = Vec::new();
    if let Some(f) = field_of(ctx, m, "nodeField", "node") {
        let elems: Vec<_> = el
            .nodes
            .iter()
            .zip(el.node_json)
            .enumerate()
            .map(|(i, (n, d))| {
                (
                    Datum { json: d, index: i },
                    n.paint.fill.unwrap_or(default_fill),
                    marker_of(n.shape),
                )
            })
            .collect();
        items.extend(groups(ctx, &f, "legend.nodeField", Role::Node, elems));
    }
    if let Some(f) = m.get("comboField").cloned() {
        let elems: Vec<_> = el
            .combos
            .iter()
            .zip(el.combo_json)
            .enumerate()
            .map(|(i, (c, d))| {
                (
                    Datum { json: d, index: i },
                    c.paint.fill.unwrap_or(default_fill),
                    LegendMarker::Shape(Symbol::Rect),
                )
            })
            .collect();
        items.extend(groups(ctx, &f, "legend.comboField", Role::Cluster, elems));
    }
    if let Some(f) = field_of(ctx, m, "edgeField", "edge") {
        let elems: Vec<_> = el
            .edges
            .iter()
            .zip(el.edge_json)
            .enumerate()
            .map(|(i, (e, d))| {
                (
                    Datum { json: d, index: i },
                    e.stroke.color.unwrap_or(default_fill),
                    LegendMarker::Line,
                )
            })
            .collect();
        items.extend(groups(ctx, &f, "legend.edgeField", Role::Edge, elems));
    }
    // G6 的 CardinalPlacement：`top` / `bottom` / `left` / `right` 与 `top-left` 等，按第一个方向放。
    let side = match m.get("position").and_then(Value::as_str) {
        Some(p) if p.starts_with("top") => LegendSide::Top,
        Some(p) if p.starts_with("left") => LegendSide::Left,
        Some(p) if p.starts_with("right") => LegendSide::Right,
        _ => LegendSide::Bottom,
    };
    let text_color = premixed(
        m,
        "itemLabelFill",
        "itemLabelFillOpacity",
        (ctx.theme.text, 0.85),
        ctx.bg,
    )
    .unwrap_or(Rgb(0, 0, 0));
    let font_size = m
        .get("itemLabelFontSize")
        .and_then(num)
        .unwrap_or(16.0)
        .clamp(4.0, 96.0);
    NetLegend {
        title: m
            .get("titleText")
            .and_then(text)
            .filter(|t| !t.trim().is_empty())
            .map(|t| label(t, font_size, true, Some(text_color))),
        items,
        side,
        text: text_color,
        font_size,
        marker_size: m.get("itemMarkerSize").and_then(num).unwrap_or(16.0),
        spacing: m.get("colPadding").and_then(num).unwrap_or(10.0),
    }
}

/// `hull` 插件（G6 `plugins/hull`）：`members`（节点 id）、`padding`（10）、`corner`（`rounded` / `sharp`；
/// `smooth` 按圆角画）、`fill` / `fillOpacity`（lightblue / 0.2）、`stroke` / `strokeOpacity`（blue / 0.2）、`lineWidth`、
/// `labelText` / `labelFill` / `labelFontSize` / `labelBackgroundFill`。`concavity` 有限时仍画凸包（警告）。
///
/// 示例：`{type: "hull", members: ["a", "b"], fill: "#1783FF"}` -> 圈住 a、b 的浅蓝色胶囊。
fn hull(ctx: &mut Ctx, m: &Map<String, Value>, el: &Elements) -> Option<NetHull> {
    let members: Vec<usize> = match m.get("members") {
        Some(Value::Array(ids)) => ids
            .iter()
            .filter_map(crate::value::id)
            .filter_map(|id| el.node_index.get(&id).copied())
            .collect(),
        _ => Vec::new(),
    };
    if members.is_empty() {
        ctx.eval.warnings.push(
            WarningKind::Unknown,
            "hull without members that are drawn nodes; skipped",
        );
        return None;
    }
    let corner = match m.get("corner").and_then(Value::as_str) {
        Some("sharp") => HullCorner::Sharp,
        Some("smooth") => {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                "hull `corner: smooth` is drawn with rounded corners",
            );
            HullCorner::Rounded
        }
        _ => HullCorner::Rounded,
    };
    if m.get("concavity").and_then(num).is_some_and(f64::is_finite) {
        ctx.eval.warnings.push(
            WarningKind::Degraded,
            "hull `concavity` is not supported; drawn as the convex hull",
        );
    }
    let bg = ctx.bg;
    let label_bg = m
        .get("labelBackgroundFill")
        .and_then(text)
        .and_then(|s| color::parse(&s))
        .map(|(c, a)| color::over(c, a, bg));
    let label_color = premixed(
        m,
        "labelFill",
        "labelFillOpacity",
        (ctx.theme.text, 1.0),
        bg,
    );
    Some(NetHull {
        members,
        fill: premixed(m, "fill", "fillOpacity", ("lightblue", 0.2), bg),
        stroke: premixed(m, "stroke", "strokeOpacity", ("blue", 0.2), bg),
        stroke_width: m
            .get("lineWidth")
            .and_then(num)
            .unwrap_or(1.0)
            .clamp(0.0, 20.0) as f32,
        padding: m.get("padding").and_then(num).unwrap_or(10.0),
        corner,
        label: m
            .get("labelText")
            .and_then(text)
            .filter(|t| !t.trim().is_empty())
            .map(|t| {
                label(
                    t,
                    m.get("labelFontSize").and_then(num).unwrap_or(12.0),
                    false,
                    label_color,
                )
            }),
        label_bg,
    })
}
