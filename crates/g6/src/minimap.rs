//! `minimap` 插件的选项（G6 v5 `plugins/minimap`）→ [`vizcomp::minimap_plugin::Plugin`]。布局、绘制与拖动在
//! vizcomp / eguidiagram / termdiagram；这里只读 JSON。
//!
//! | 选项 | 处理 |
//! |---|---|
//! | `size` | `[宽, 高]`（px，默认 `[240, 160]`） |
//! | `padding` | 数或数组（G6 `parsePadding`：`[上, 右 = 上, 下 = 上, 左 = 右]`），默认 10 |
//! | `position` | `right-bottom`（默认）、`left-top`、`top`、`center`…，或 `[x, y]` 比例（G6 `parsePlacement`） |
//! | `containerStyle` / `maskStyle` | CSS 里的 `background` / `backgroundColor`、`border`（`1px solid #ddd`、`none`）、`borderWidth`、`borderColor`；其余 CSS 不画 |
//! | `delay` | 接受、不起作用（G6 用它节流缩略图重绘；这里缩略图每帧取同一份场景，没有延迟） |
//! | `shape` | 只有 `key`（元素的主图形，不画标签）；别的值与 `filter`（JS 回调）由 [`crate::parse`] 警告 |

use serde_json::{Map, Value};
use vizcomp::minimap_plugin::{BoxStyle, Color, Plugin};

/// 读 `minimap` 插件对象（字符串项 `"minimap"` 没有选项：全用默认）。
///
/// 示例：`{type: "minimap", size: [200, 120], position: "left-top"}` -> `size (200, 120)`、`placement (0, 0)`。
pub fn plugin(m: Option<&Map<String, Value>>) -> Plugin {
    let mut out = Plugin::default();
    let Some(m) = m else {
        return out;
    };
    if let Some(Value::Array(a)) = m.get("size")
        && let [w, h] = a.as_slice()
        && let (Some(w), Some(h)) = (positive(w), positive(h))
    {
        out.size = (w.min(4096.0), h.min(4096.0));
    }
    if let Some(p) = m.get("padding").and_then(padding) {
        out.padding = p;
    }
    if let Some(p) = m.get("position").and_then(placement) {
        out.placement = p;
    }
    if let Some(Value::Object(s)) = m.get("containerStyle") {
        out.container = Some(box_style(s));
    }
    if let Some(Value::Object(s)) = m.get("maskStyle") {
        out.mask = Some(box_style(s));
    }
    out
}

/// 有限的正数。示例：`240` -> `Some(240.0)`；`-1` -> `None`。
fn positive(v: &Value) -> Option<f64> {
    v.as_f64().filter(|v| v.is_finite() && *v > 0.0)
}

/// G6 `parsePadding`：数 -> 四边相同；数组 `[上, 右 = 上, 下 = 上, 左 = 右]`。负数与非数返回 `None`（用默认）。
///
/// 示例：`10` -> `[10, 10, 10, 10]`；`[4, 8]` -> `[4, 8, 4, 8]`；`[1, 2, 3]` -> `[1, 2, 3, 2]`。
fn padding(v: &Value) -> Option<[f64; 4]> {
    let n = |v: &Value| v.as_f64().filter(|v| v.is_finite() && *v >= 0.0);
    match v {
        Value::Array(a) if !a.is_empty() && a.len() <= 4 => {
            let p: Vec<f64> = a.iter().map(n).collect::<Option<_>>()?;
            let top = p[0];
            let right = p.get(1).copied().unwrap_or(top);
            let bottom = p.get(2).copied().unwrap_or(top);
            let left = p.get(3).copied().unwrap_or(right);
            Some([top, right, bottom, left])
        }
        v => n(v).map(|p| [p; 4]),
    }
}

/// G6 `parsePlacement`：`[x, y]` 两个都在 0..=1 时原样，否则居中；字符串按含 `left` / `right`、`top` / `bottom`
/// 取 0 / 1，其余 0.5。
///
/// 示例：`"right-bottom"` -> `(1, 1)`；`"top"` -> `(0.5, 0)`；`[0.2, 2]` -> `(0.5, 0.5)`。
fn placement(v: &Value) -> Option<(f64, f64)> {
    match v {
        Value::Array(a) => {
            let x = a.first()?.as_f64()?;
            let y = a.get(1)?.as_f64()?;
            let ok = |v: f64| (0.0..=1.0).contains(&v);
            Some(if ok(x) && ok(y) { (x, y) } else { (0.5, 0.5) })
        }
        Value::String(s) => {
            let parts: Vec<&str> = s.split('-').collect();
            let pick = |a: &str, b: &str| {
                if parts.contains(&a) {
                    0.0
                } else if parts.contains(&b) {
                    1.0
                } else {
                    0.5
                }
            };
            Some((pick("left", "right"), pick("top", "bottom")))
        }
        _ => None,
    }
}

/// CSS 子集 -> 盒子样式：`background` / `backgroundColor`（颜色；`none`、`transparent` 不画），`border`
/// （简写：宽度、线型、颜色任意顺序；`none` / `0` 不画）、`borderWidth`、`borderColor`（覆盖简写里的同项）。
/// 边框写了颜色没写宽度时按 CSS 默认的 `medium`（3px）；`borderStyle: none` 不画。
///
/// 示例：`{border: "1px solid #ddd", background: "rgba(0,0,0,0.1)"}` -> 底 `(#000, 0.1)`、边 `(1, #ddd)`。
fn box_style(s: &Map<String, Value>) -> BoxStyle {
    let text = |k: &str| s.get(k).and_then(Value::as_str).map(str::trim);
    let background = text("backgroundColor")
        .or_else(|| text("background"))
        .and_then(crate::color::parse);
    // 简写：逐个词认宽度（`2px` / 数）、线型（`none` 等）、颜色。
    let mut width: Option<f64> = None;
    let mut color: Option<Color> = None;
    let mut none = false;
    if let Some(b) = text("border") {
        for w in b.split_whitespace() {
            if let Some(v) = length(w) {
                width = Some(v);
            } else if w == "none" || w == "hidden" {
                none = true;
            } else if let Some(c) = crate::color::parse(w) {
                color = Some(c);
            }
        }
    }
    if let Some(v) = s.get("borderWidth").and_then(|v| match v {
        Value::Number(n) => n.as_f64(),
        Value::String(t) => length(t.trim()),
        _ => None,
    }) {
        width = Some(v);
    }
    if let Some(c) = text("borderColor").and_then(crate::color::parse) {
        color = Some(c);
    }
    if matches!(text("borderStyle"), Some("none" | "hidden")) {
        none = true;
    }
    let border = match (none, width, color) {
        (true, ..) | (false, None, None) => None,
        (false, w, c) => {
            let w = w.unwrap_or(3.0);
            // CSS 边框默认颜色是文字色（`currentColor`，默认黑）。
            (w > 0.0).then(|| {
                (
                    w.min(32.0),
                    c.unwrap_or((vizshape::style::Rgb(0, 0, 0), 1.0)),
                )
            })
        }
    };
    BoxStyle { background, border }
}

/// CSS 长度（px 或不带单位的数）。示例：`"2px"` -> `Some(2.0)`；`"solid"` -> `None`。
fn length(w: &str) -> Option<f64> {
    w.strip_suffix("px")
        .unwrap_or(w)
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
}
