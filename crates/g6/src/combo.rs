//! combo：类型（`circle` / `rect`）、内边距、配色、标签；折叠（`collapsed`）与空 combo 画成节点时的样子。

use crate::node::{label, paint, warn_unknown};
use crate::style::Ctx;
use crate::theme::Kind;
use crate::value::{Datum, num, sides, size, text, truthy};
use diagram::diag::WarningKind;
use diagram::network::{ComboShape, NetCombo, NetNode};
use serde_json::Value;
use vizshape::geom::Symbol;
use vizshape::style::Rgb;

/// 可以安全忽略的 combo 样式。
const SILENT: &[&str] = &[
    "cursor",
    "zIndex",
    "draggable",
    "droppable",
    "pointerEvents",
    "labelIsBillboard",
    "labelTextBaseline",
    "labelTextAlign",
    "labelFontFamily",
    "labelLineHeight",
    "labelPadding",
    "labelOpacity",
    "labelBackgroundFill",
    "labelBackgroundOpacity",
    "labelBackgroundRadius",
    "labelBackgroundPadding",
    "labelBackgroundStroke",
    "labelBackgroundLineWidth",
    "labelMaxWidth",
    "labelWordWrap",
    "fillOpacity",
    "strokeOpacity",
    "opacity",
    "collapsedSize",
    "collapsedMarker",
    "collapsedMarkerType",
    "collapsedMarkerFill",
    "collapsedMarkerFontSize",
    "collapsedFill",
    "collapsedStroke",
    "collapsedLineWidth",
    "collapsedFillOpacity",
    "collapsedMarkerFillOpacity",
    "collapsedMarkerTextAlign",
    "collapsedMarkerTextBaseline",
    "collapsedMarkerZIndex",
    "radius",
    "label",
    "halo",
    "shadowColor",
    "shadowBlur",
    "shadowOffsetX",
    "shadowOffsetY",
    "x",
    "y",
    "size",
    "visibility",
    "states",
    "transform",
    "class",
    "labelFillOpacity",
    "childrenNode",
];

/// 用到的样式键。
const USED: &[&str] = &[
    "fill",
    "stroke",
    "lineWidth",
    "lineDash",
    "padding",
    "collapsed",
    "labelText",
    "labelPlacement",
    "labelOffsetX",
    "labelOffsetY",
    "labelFontSize",
    "labelFontWeight",
    "labelFill",
    "labelBackground",
];

/// 解析结果：combo 本身，以及它"画成一个节点"时的样子（折叠，或没有成员的空 combo）。
pub struct ComboParts {
    /// combo（父 combo 由调用方填）。
    pub combo: NetCombo,
    /// 折叠（`collapsed: true`）：成员不画，整个 combo 画成一个节点。
    pub collapsed: bool,
    /// 折叠时的节点：`collapsedSize`（默认 32）、`collapsed*` 样式（填充不透明度默认 1）、标签同 combo；
    /// 图标文字（数量标记）由调用方按 `marker` 填。
    pub folded: NetNode,
    /// 空 combo 的节点：`collapsedSize` 加内边距，样式同展开的 combo（G6 `getEmptyKeySize`）。
    pub empty: NetNode,
    /// 折叠时的数量标记（`collapsedMarkerType`：`child-count` 默认 / `descendant-count` / `node-count`）；
    /// `collapsedMarker: false` 时 `None`。
    pub marker: Option<String>,
    /// 数量标记的颜色与字号（`collapsedMarkerFill`，默认画布色；`collapsedMarkerFontSize`，默认 12）。
    pub marker_style: (Option<Rgb>, f64),
}

/// 解析一个 combo。示例：`{type: 'rect', style: {padding: 20}}` -> 矩形、四边 20、未折叠。
pub fn combo(ctx: &mut Ctx, datum: &Datum, max_chars: usize) -> ComboParts {
    let ty = ctx.element_type(Kind::Combo, datum);
    let m = ctx.style(Kind::Combo, datum, None);
    let shape = match ty.as_str() {
        "circle" => ComboShape::Circle,
        "rect" => ComboShape::Rect,
        other => {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                format!("combo type `{other}` is not supported; drawn as a rect"),
            );
            ComboShape::Rect
        }
    };
    warn_unknown(ctx, Kind::Combo, &m, USED, SILENT);
    let padding = m.get("padding").and_then(sides).unwrap_or([10.0; 4]);
    let paint_open = paint(ctx, &m);
    let label = label(ctx, &m, Kind::Combo, 100.0, max_chars);
    let (cw, ch) = m
        .get("collapsedSize")
        .and_then(size)
        .unwrap_or((32.0, 32.0));
    let (cw, ch) = (cw.clamp(1.0, 1_000.0), ch.clamp(1.0, 1_000.0));
    // 折叠后的样式：collapsed* 覆盖对应的键，填充不透明度默认 1（G6 主题 `collapsedFillOpacity: 1`）。
    let mut folded_style = m.clone();
    for (from, to) in [
        ("collapsedFill", "fill"),
        ("collapsedStroke", "stroke"),
        ("collapsedLineWidth", "lineWidth"),
    ] {
        if let Some(v) = m.get(from) {
            folded_style.insert(to.into(), v.clone());
        }
    }
    folded_style.insert(
        "fillOpacity".into(),
        m.get("collapsedFillOpacity")
            .cloned()
            .unwrap_or(Value::from(1.0)),
    );
    let symbol = match shape {
        ComboShape::Circle => Symbol::Circle,
        ComboShape::Rect => Symbol::Rect,
    };
    let position = match (m.get("x").and_then(num), m.get("y").and_then(num)) {
        (Some(x), Some(y)) => Some((x, y)),
        _ => None,
    };
    let as_node = |paint, size| NetNode {
        id: String::new(),
        shape: symbol,
        size,
        position,
        combo: None,
        paint,
        label: label.clone(),
        icon: None,
        donut: Vec::new(),
        halo: None,
        ports: Vec::new(),
        pulses: Vec::new(),
    };
    let [pt, pr, pb, pl] = padding.map(|v| {
        if v.is_finite() {
            v.clamp(0.0, 1_000.0)
        } else {
            0.0
        }
    });
    let marker = if m.get("collapsedMarker").is_none_or(truthy) {
        Some(
            m.get("collapsedMarkerType")
                .and_then(text)
                .unwrap_or_else(|| "child-count".into()),
        )
    } else {
        None
    };
    let empty_size = ((cw + pl + pr).min(1_000.0), (ch + pt + pb).min(1_000.0));
    ComboParts {
        folded: as_node(paint(ctx, &folded_style), (cw, ch)),
        empty: as_node(paint_open, empty_size),
        combo: NetCombo {
            id: String::new(),
            parent: None,
            shape,
            padding,
            paint: paint_open,
            label: label.clone(),
        },
        collapsed: m.get("collapsed").is_some_and(truthy),
        marker,
        marker_style: (
            ctx.color(&m, "collapsedMarkerFill", "collapsedMarkerFillOpacity")
                .or(Some(ctx.bg)),
            m.get("collapsedMarkerFontSize")
                .and_then(num)
                .unwrap_or(12.0)
                .clamp(4.0, 96.0),
        ),
    }
}
