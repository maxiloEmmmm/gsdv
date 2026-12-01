//! G6 的 `behaviors` / `plugins` → 交互配置（`vizcomp::graph::Behaviors` 与插件开关）。静态渲染（[`crate::parse`]）
//! 不看它们；交互式的宿主（eguidiagram / termdiagram 的浏览）用这里的结果决定开哪些行为。

use serde_json::Value;
use vizcomp::graph::{Behaviors, BrushSelect, ClickSelect, DragElement, HoverActivate, Modifier};
use vizshape::style::Rgb;

/// 网格线插件（`grid-line`）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridLine {
    /// 格子边长（内容单位，`size`，默认 20）。
    pub size: f64,
    /// 线色（`stroke`，默认 `#0001`，按白底预混）。
    pub stroke: Rgb,
    /// 跟着画布平移 / 缩放（`follow`，默认否：G6 默认网格固定在屏幕上）。
    pub follow: bool,
}

/// 支持的插件。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plugins {
    /// `minimap`（eguidiagram 浏览自带小地图；写了这个插件时总是显示）。
    pub minimap: bool,
    /// `tooltip`：悬停元素时显示 id 与数据字段。
    pub tooltip: bool,
    /// `legend`：按节点颜色分组的图例。
    pub legend: bool,
    /// `grid-line`。
    pub grid_line: Option<GridLine>,
    /// `watermark` 的文字。
    pub watermark: Option<String>,
}

/// 交互配置与不支持的项。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Interaction {
    /// 行为（没写 `behaviors` 时全关，与 G6 一致）。
    pub behaviors: Behaviors,
    /// 写了 `behaviors`（宿主没写时可以用 [`Behaviors::browse`] 作为默认浏览）。
    pub has_behaviors: bool,
    /// 插件。
    pub plugins: Plugins,
    /// 不支持的行为 / 插件（名字）。
    pub unsupported: Vec<String>,
}

/// 一项的类型名与选项对象：字符串项 `"drag-canvas"`，或对象项 `{type: "click-select", …}`。
///
/// 示例：`"zoom-canvas"` -> `("zoom-canvas", None)`；`{"type":"click-select","multiple":true}` -> `("click-select", Some(对象))`。
fn entry(v: &Value) -> Option<(String, Option<&serde_json::Map<String, Value>>)> {
    match v {
        Value::String(s) => Some((s.clone(), None)),
        Value::Object(m) => Some((m.get("type")?.as_str()?.to_string(), Some(m))),
        _ => None,
    }
}

/// 修饰键选项（字符串或数组，取第一个认识的）。示例：`["shift"]` -> `Some(Shift)`；`[]` -> `Some(None)`。
fn modifier(v: Option<&Value>) -> Option<Modifier> {
    match v? {
        Value::String(s) => Modifier::parse(s),
        Value::Array(a) if a.is_empty() => Some(Modifier::None),
        Value::Array(a) => a.iter().filter_map(Value::as_str).find_map(Modifier::parse),
        _ => None,
    }
}

/// 解析 `behaviors` / `plugins`；JSON 不合法时返回默认（全关）。
///
/// 示例：`{"behaviors": ["drag-canvas", {"type": "click-select", "multiple": true}]}`
/// -> `drag_canvas: true`、`click_select: Some(multiple)`、其余关。
pub fn interaction(src: &str) -> Interaction {
    let mut out = Interaction::default();
    let Ok(Value::Object(top)) = serde_json::from_str::<Value>(src) else {
        return out;
    };
    let b = &mut out.behaviors;
    if let Some(Value::Array(list)) = top.get("behaviors") {
        out.has_behaviors = true;
        for (ty, m) in list.iter().filter_map(entry) {
            let num = |k: &str| m.and_then(|m| m.get(k)).and_then(Value::as_f64);
            let flag = |k: &str| m.and_then(|m| m.get(k)).and_then(Value::as_bool);
            let has = |k: &str| m.is_some_and(|m| m.contains_key(k));
            // `enable: false` 的行为当作没写。
            if flag("enable") == Some(false) {
                continue;
            }
            match ty.as_str() {
                "drag-canvas" => b.drag_canvas = true,
                "zoom-canvas" => b.zoom_canvas = true,
                "scroll-canvas" => b.scroll_canvas = true,
                "drag-element" | "drag-element-force" => {
                    b.drag_element = Some(DragElement {
                        force: ty == "drag-element-force",
                        combos: true,
                    });
                }
                "click-select" => {
                    b.click_select = Some(ClickSelect {
                        multiple: flag("multiple").unwrap_or(false),
                        trigger: modifier(m.and_then(|m| m.get("trigger")))
                            .unwrap_or(Modifier::Shift),
                        degree: num("degree").unwrap_or(0.0).clamp(0.0, 8.0) as u32,
                        unselected: has("unselectedState"),
                    });
                }
                "hover-activate" => {
                    b.hover_activate = Some(HoverActivate {
                        degree: num("degree").unwrap_or(0.0).clamp(0.0, 8.0) as u32,
                        inactive: has("inactiveState"),
                    });
                }
                "collapse-expand" => {
                    let click = m
                        .and_then(|m| m.get("trigger"))
                        .and_then(Value::as_str)
                        .is_some_and(|t| t == "click");
                    b.collapse_expand = Some(!click);
                }
                "focus-element" => b.focus_element = true,
                "brush-select" | "lasso-select" => {
                    let s = BrushSelect {
                        trigger: modifier(m.and_then(|m| m.get("trigger")))
                            .unwrap_or(Modifier::Shift),
                        union: m
                            .and_then(|m| m.get("mode"))
                            .and_then(Value::as_str)
                            .is_some_and(|v| v == "union"),
                    };
                    if ty == "brush-select" {
                        b.brush_select = Some(s);
                    } else {
                        b.lasso_select = Some(s);
                    }
                }
                other => out.unsupported.push(other.to_string()),
            }
        }
    }
    if let Some(Value::Array(list)) = top.get("plugins") {
        for (ty, m) in list.iter().filter_map(entry) {
            let get = |k: &str| m.and_then(|m| m.get(k));
            match ty.as_str() {
                "minimap" => out.plugins.minimap = true,
                "tooltip" => out.plugins.tooltip = true,
                "legend" => out.plugins.legend = true,
                "grid-line" => {
                    out.plugins.grid_line = Some(GridLine {
                        size: get("size")
                            .and_then(Value::as_f64)
                            .filter(|v| v.is_finite() && *v >= 4.0)
                            .unwrap_or(20.0)
                            .min(1000.0),
                        stroke: get("stroke")
                            .and_then(Value::as_str)
                            .and_then(crate::color::parse)
                            .map(|(c, a)| crate::color::over(c, a, Rgb(255, 255, 255)))
                            .unwrap_or(Rgb(0xEE, 0xEE, 0xEE)),
                        follow: get("follow")
                            .is_some_and(|f| f.as_bool() == Some(true) || f.is_object()),
                    });
                }
                "watermark" => {
                    out.plugins.watermark = get("text")
                        .and_then(Value::as_str)
                        .map(|t| t.chars().take(200).collect());
                }
                other => out.unsupported.push(other.to_string()),
            }
        }
    }
    out
}
