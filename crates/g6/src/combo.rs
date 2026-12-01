//! combo：类型（`circle` / `rect`）、内边距、配色、标签。

use crate::node::{label, paint, warn_unknown};
use crate::style::Ctx;
use crate::theme::Kind;
use crate::value::{Datum, sides, truthy};
use diagram::diag::WarningKind;
use diagram::network::{ComboShape, NetCombo};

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

/// 解析一个 combo（父 combo 由调用方填）。示例：`{type: 'rect', style: {padding: 20}}` -> 矩形、四边 20。
pub fn combo(ctx: &mut Ctx, datum: &Datum, max_chars: usize) -> NetCombo {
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
    if m.get("collapsed").is_some_and(truthy) {
        ctx.eval.warnings.push(
            WarningKind::Ignored,
            "collapsed combos are drawn expanded (collapsing is an interaction)",
        );
    }
    warn_unknown(ctx, Kind::Combo, &m, USED, SILENT);
    NetCombo {
        id: String::new(),
        parent: None,
        shape,
        padding: m.get("padding").and_then(sides).unwrap_or([10.0; 4]),
        paint: paint(ctx, &m),
        label: label(ctx, &m, Kind::Combo, 100.0, max_chars),
    }
}
