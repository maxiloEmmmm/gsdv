//! 边：类型 → 路径种类，合并后的样式 → 描边、箭头、标签、控制点。

use crate::node::{dashed, halo, label, warn_unknown};
use crate::style::Ctx;
use crate::theme::Kind;
use crate::value::{Datum, id, num, text, truthy};
use diagram::diag::WarningKind;
use diagram::network::{EdgeKind, End, NetEdge};
use serde_json::{Map, Value};
use vizshape::geom::{LineKind, Marker, Stroke};

/// 可以安全忽略的边样式。
const SILENT: &[&str] = &[
    "cursor",
    "zIndex",
    "pointerEvents",
    "isBillboard",
    "labelIsBillboard",
    "labelAutoRotate",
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
    "labelMaxLines",
    "labelTextOverflow",
    "labelCursor",
    "labelZIndex",
    "increasedLineWidthForHitTesting",
    "strokeOpacity",
    "opacity",
    "lineJoin",
    "lineCap",
    "startArrowOffset",
    "endArrowOffset",
    "endArrowFill",
    "startArrowFill",
    "endArrowStroke",
    "startArrowStroke",
    "endArrowLineWidth",
    "startArrowLineWidth",
    "endArrowOpacity",
    "startArrowOpacity",
    "endArrowLineDash",
    "startArrowLineDash",
    "endArrowLineJoin",
    "startArrowLineJoin",
    "endArrowTransformOrigin",
    "startArrowTransformOrigin",
    "shadowColor",
    "shadowBlur",
    "shadowOffsetX",
    "shadowOffsetY",
    "lineDashOffset",
    "label",
    "halo",
    "badge",
    "loop",
    "loopPlacement",
    "loopDist",
    "loopClockwise",
    "loopLineWidth",
    "sourcePort",
    "targetPort",
    "sourceNode",
    "targetNode",
    "visibility",
    "states",
    "fill",
    "fillOpacity",
    "transform",
    "class",
    "endArrowSize",
    "startArrowSize",
    "labelFillOpacity",
];

/// 用到的样式键。
const USED: &[&str] = &[
    "stroke",
    "lineWidth",
    "lineDash",
    "endArrow",
    "startArrow",
    "endArrowType",
    "startArrowType",
    "labelText",
    "labelPlacement",
    "labelOffsetX",
    "labelOffsetY",
    "labelFontSize",
    "labelFontWeight",
    "labelFill",
    "labelBackground",
    "curveOffset",
    "curvePosition",
    "controlPoints",
    "controlPoint",
    "radius",
    "router",
    "flow",
];

/// 箭头类型 → 线端标记。示例：`"vee"` -> `Arrow`；`"simple"` -> `OpenArrow`；`"rect"` -> `Square`。
fn marker(ctx: &mut Ctx, on: bool, ty: Option<String>) -> Marker {
    if !on {
        return Marker::None;
    }
    match ty.as_deref() {
        None | Some("triangle" | "vee" | "triangleRect") => Marker::Arrow,
        Some("simple") => Marker::OpenArrow,
        Some("circle") => Marker::Circle,
        Some("diamond") => Marker::Diamond,
        Some("rect") => Marker::Square,
        Some(other) => {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                format!("arrow type `{other}` is not supported; drawn as a triangle"),
            );
            Marker::Arrow
        }
    }
}

/// 一对数（`curvePosition` / `curveOffset`）：数字 `v` 按 G6 展开（位置 → `[v, 1-v]`，偏移 → `[v, -v]`）。
///
/// 示例：位置 `0.3` -> `(0.3, 0.7)`；偏移 `20` -> `(20, -20)`；`[1, 2]` -> `(1, 2)`。
fn pair(v: Option<&Value>, default: (f64, f64), offset: bool) -> (f64, f64) {
    match v {
        Some(Value::Array(a)) => (
            a.first().and_then(num).unwrap_or(default.0),
            a.get(1).and_then(num).unwrap_or(default.1),
        ),
        Some(v) => match num(v) {
            Some(x) if offset => (x, -x),
            Some(x) => (x, 1.0 - x),
            None => default,
        },
        None => default,
    }
}

/// 点：`[x, y]` 或 `{x, y}`。示例：`[1, 2]` -> `(1, 2)`。
fn point(v: &Value) -> Option<(f64, f64)> {
    match v {
        Value::Array(a) => Some((a.first().and_then(num)?, a.get(1).and_then(num)?)),
        Value::Object(o) => Some((o.get("x").and_then(num)?, o.get("y").and_then(num)?)),
        _ => None,
    }
}

/// 折线的 `router`：`{type: 'orth', padding}` → 节点框四周的留白（上右下左，默认 10，与 G6 `parsePadding`
/// 一样接受数或 1–4 个数的数组）；其他路由（`shortest-path` 等）警告后不路由。
///
/// 示例：`{type: orth}` -> `Some([10; 4])`；`{type: orth, padding: [4, 8]}` -> `Some([4, 8, 4, 8])`；
/// `false` -> `None`。
fn router(ctx: &mut Ctx, v: Option<&Value>) -> Option<[f64; 4]> {
    let v = v.filter(|v| truthy(v))?;
    let ty = v.get("type").and_then(text);
    if ty.as_deref() != Some("orth") {
        ctx.eval.warnings.push(
            WarningKind::Degraded,
            format!(
                "polyline router `{}` is not supported; edges go through the control points",
                ty.as_deref().unwrap_or("?")
            ),
        );
        return None;
    }
    // 不可信输入：留白限在 0..=1000。
    let fin = |x: Option<f64>| x.filter(|x| x.is_finite()).map(|x| x.clamp(0.0, 1_000.0));
    Some(match v.get("padding") {
        Some(Value::Array(a)) => {
            let at = |i: usize| fin(a.get(i).and_then(num));
            let top = at(0).unwrap_or(0.0);
            let right = at(1).unwrap_or(top);
            let bottom = at(2).unwrap_or(top);
            let left = at(3).unwrap_or(right);
            [top, right, bottom, left]
        }
        Some(p) => [fin(num(p)).unwrap_or(10.0); 4],
        None => [10.0; 4],
    })
}

/// 解析一条边（端点与连接桩下标由调用方填），连同样式里的 `sourcePort` / `targetPort` 名字。
///
/// 示例：`{type: cubic}` -> `(Cubic { (0.5,0.5), (20,-20) }, [None, None])`。
pub fn edge(
    ctx: &mut Ctx,
    datum: &Datum,
    palette: Option<&str>,
    max_chars: usize,
) -> (NetEdge, [Option<String>; 2]) {
    let ty = ctx.element_type(Kind::Edge, datum);
    let m: Map<String, Value> = ctx.style(Kind::Edge, datum, palette);
    let kind = match ty.as_str() {
        // `ant-line`（G6 官方示例的流动边）：直线，流动见 [`crate::flow`]。
        "line" | crate::flow::ANT_LINE => EdgeKind::Line,
        "polyline" => EdgeKind::Polyline {
            radius: m.get("radius").and_then(num).unwrap_or(0.0).max(0.0),
            orth: router(ctx, m.get("router")),
        },
        "cubic" => EdgeKind::Cubic {
            position: pair(m.get("curvePosition"), (0.5, 0.5), false),
            offset: pair(m.get("curveOffset"), (20.0, -20.0), true),
        },
        "cubic-radial" => EdgeKind::CubicRadial {
            position: pair(m.get("curvePosition"), (0.5, 0.5), false),
            offset: pair(m.get("curveOffset"), (20.0, 20.0), false),
        },
        "cubic-horizontal" => EdgeKind::CubicHorizontal {
            position: pair(m.get("curvePosition"), (0.5, 0.5), false),
            offset: pair(m.get("curveOffset"), (0.0, 0.0), true),
        },
        "cubic-vertical" => EdgeKind::CubicVertical {
            position: pair(m.get("curvePosition"), (0.5, 0.5), false),
            offset: pair(m.get("curveOffset"), (0.0, 0.0), true),
        },
        "quadratic" => EdgeKind::Quadratic {
            position: m.get("curvePosition").and_then(num).unwrap_or(0.5),
            offset: m.get("curveOffset").and_then(num).unwrap_or(30.0),
        },
        other => {
            ctx.eval.warnings.push(
                WarningKind::Degraded,
                format!("edge type `{other}` is not supported; drawn as a line"),
            );
            EdgeKind::Line
        }
    };
    let ports = [
        m.get("sourcePort").and_then(id),
        m.get("targetPort").and_then(id),
    ];
    warn_unknown(ctx, Kind::Edge, &m, USED, SILENT);
    let flow = crate::flow::flow(ctx, &ty, &m);
    let width = m
        .get("lineWidth")
        .and_then(num)
        .unwrap_or(1.0)
        .clamp(0.0, 100.0);
    let stroke = Stroke {
        kind: if width <= 0.0 {
            LineKind::Invisible
        } else if m.get("lineDash").is_some_and(dashed) || ty == crate::flow::ANT_LINE {
            LineKind::Dotted
        } else {
            LineKind::Solid
        },
        color: ctx.color(&m, "stroke", "strokeOpacity"),
        width: Some(width as f32),
    };
    let end_ty = m.get("endArrowType").and_then(text);
    let start_ty = m.get("startArrowType").and_then(text);
    let end = marker(ctx, m.get("endArrow").is_some_and(truthy), end_ty);
    let start = marker(ctx, m.get("startArrow").is_some_and(truthy), start_ty);
    let control_points = match (m.get("controlPoints"), m.get("controlPoint")) {
        (Some(Value::Array(a)), _) => a.iter().take(1000).filter_map(point).collect(),
        (_, Some(p)) => point(p).into_iter().collect(),
        _ => Vec::new(),
    };
    let e = NetEdge {
        id: String::new(),
        source: End::Node(0),
        target: End::Node(0),
        source_port: None,
        target_port: None,
        kind,
        stroke,
        start,
        end,
        label: label(ctx, &m, Kind::Edge, 200.0, max_chars),
        control_points,
        halo: halo(ctx, &m, "stroke"),
        flow,
    };
    (e, ports)
}
