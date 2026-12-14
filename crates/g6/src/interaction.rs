//! G6 的 `behaviors` / `plugins` → 交互配置（`vizcomp::graph::Behaviors` 与插件开关）。静态渲染（[`crate::parse`]）
//! 不看它们；交互式的宿主（eguidiagram / termdiagram 的浏览）用这里的结果决定开哪些行为。

use serde_json::Value;
use vizcomp::graph::{
    Behaviors, BrushSelect, ClickSelect, DragElement, HoverActivate, LegendTrigger, Modifier,
};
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
    /// `minimap`：常显的整图缩略图与可拖动的可见区域遮罩（选项见 [`crate::minimap`]）。
    pub minimap: Option<vizcomp::minimap_plugin::Plugin>,
    /// `tooltip`：悬停元素时显示 id 与数据字段。
    pub tooltip: bool,
    /// `legend`：按数据字段分组的图例（静态部分由 [`crate::parse`] 画进几何），值是交互的触发方式
    /// （`trigger`：`hover` 默认、`click`）。
    pub legend: Option<LegendTrigger>,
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
    /// 不支持的行为 / 插件（"behavior `名字`" / "plugin `名字`"）。
    pub unsupported: Vec<String>,
}

impl Interaction {
    /// 宿主实际用的行为：写了 `behaviors` 用它们，没写用 [`Behaviors::browse`]；图例的交互总是跟着 `legend` 插件
    /// （插件不属于 behaviors，不因没写 behaviors 而丢）。
    ///
    /// 示例：`{"plugins": [{"type": "legend", "trigger": "click"}]}` -> `browse()` 加 `legend: Some(Click)`。
    pub fn effective(&self) -> Behaviors {
        let mut b = if self.has_behaviors {
            self.behaviors
        } else {
            Behaviors::browse()
        };
        b.legend = self.plugins.legend;
        b
    }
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
    match serde_json::from_str::<Value>(src) {
        Ok(Value::Object(top)) => of(&top),
        _ => Interaction::default(),
    }
}

/// 同 [`interaction`]，输入是已解析的顶层对象（[`crate::parse`] 用它报不支持的项）。
///
/// 示例：`{"plugins": ["fisheye"]}` -> `unsupported == ["plugin `fisheye`"]`。
pub(crate) fn of(top: &serde_json::Map<String, Value>) -> Interaction {
    let mut out = Interaction::default();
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
                other => out.unsupported.push(format!("behavior `{other}`")),
            }
        }
    }
    if let Some(Value::Array(list)) = top.get("plugins") {
        for (ty, m) in list.iter().filter_map(entry) {
            let get = |k: &str| m.and_then(|m| m.get(k));
            match ty.as_str() {
                // 静态插件（标题、轮廓）由 [`crate::parse`] 画进几何（`crate::plugins`）。
                "title" | "hull" => {}
                "minimap" if get("enable").and_then(Value::as_bool) != Some(false) => {
                    out.plugins.minimap = Some(crate::minimap::plugin(m));
                }
                "minimap" => {}
                "tooltip" => out.plugins.tooltip = true,
                // `enable: false` 的图例不画（[`crate::plugins`]），也不交互。
                "legend" if get("enable").and_then(Value::as_bool) != Some(false) => {
                    out.plugins.legend = Some(match get("trigger").and_then(Value::as_str) {
                        Some("click") => LegendTrigger::Click,
                        _ => LegendTrigger::Hover,
                    });
                }
                "legend" => {}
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
                other => out.unsupported.push(format!("plugin `{other}`")),
            }
        }
    }
    out
}

/// 宿主处理 `collapse-expand`（`vizcomp::graph::Action::ToggleCollapse`）：按元素在当前模型里的 id 记下折叠覆盖，
/// 宿主随后用 [`crate::parse_state`] 重新解析、布局。返回是否改了覆盖（边没有折叠）。
///
/// 规则：展开着的 combo → 折叠；画成节点的折叠 combo 与收起的树节点（`Network::folded`）→ 展开；
/// 其余节点（树图里）→ 收起子树。
///
/// 示例：`ToggleCollapse(Combo(0))` -> 覆盖 `{combo0: true}`；再对画成节点的它 -> `{combo0: false}`。
pub fn toggle_collapse(
    net: &diagram::network::Network,
    e: vizcomp::graph::Elem,
    ov: &mut crate::Overrides,
) -> bool {
    use vizcomp::graph::Elem;
    let (id, next) = match e {
        Elem::Combo(c) => match net.combos.get(c) {
            Some(c) => (c.id.clone(), true),
            None => return false,
        },
        Elem::Node(i) => match net.nodes.get(i) {
            Some(n) => (n.id.clone(), !net.folded.contains(&i)),
            None => return false,
        },
        Elem::Edge(_) | Elem::Legend(_) => return false,
    };
    ov.collapsed.insert(id, next);
    true
}

/// 树节点可以折叠（树布局族：节点的出边是父子关系）。示例：`compact-box` -> `true`；`force` -> `false`。
pub fn collapsible_trees(net: &diagram::network::Network) -> bool {
    net.layout.is_tree()
}

/// 重新解析（折叠 / 展开）后把交互状态里的元素按 id 换到新模型的下标：节点按节点 id（折叠成节点的 combo
/// 也按 id 找），combo 按 combo id；边与找不到的丢掉。
///
/// 示例：旧模型选中 `Node(3)`（id `b`），折叠后 `b` 是新模型的第 1 个节点 -> `Some(Node(1))`。
pub fn migrate(
    old: &diagram::network::Network,
    new: &diagram::network::Network,
    e: vizcomp::graph::Elem,
) -> Option<vizcomp::graph::Elem> {
    use vizcomp::graph::Elem;
    let id = match e {
        Elem::Node(i) => &old.nodes.get(i)?.id,
        Elem::Combo(c) => &old.combos.get(c)?.id,
        Elem::Edge(_) => return None,
        Elem::Legend(k) => return migrate_legend(old, new, k).map(Elem::Legend),
    };
    if let Some(i) = new.nodes.iter().position(|n| &n.id == id) {
        return Some(Elem::Node(i));
    }
    new.combos.iter().position(|c| &c.id == id).map(Elem::Combo)
}

/// 重新解析后把图例项按（分类名, 元素类）换到新图例的下标（折叠可能让某个分类消失、下标前移）。
///
/// 示例：旧图例 `[edge, core]`，折叠后新图例 `[core]` -> `migrate_legend(old, new, 1) == Some(0)`；`0` -> `None`。
pub fn migrate_legend(
    old: &diagram::network::Network,
    new: &diagram::network::Network,
    item: usize,
) -> Option<usize> {
    let kind = |it: &diagram::network::LegendItem| it.members.first().map(std::mem::discriminant);
    let from = old.plugins.legend.as_ref()?.items.get(item)?;
    new.plugins
        .legend
        .as_ref()?
        .items
        .iter()
        .position(|it| it.label == from.label && kind(it) == kind(from))
}
