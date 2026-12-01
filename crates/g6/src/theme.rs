//! G6 内置主题（`light` / `dark`）的颜色、默认样式与色板（G6 5.1 `themes/` 与 `palettes/`）。

use serde_json::{Map, Value, json};

/// 主题。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// 暗色。
    pub dark: bool,
    /// 背景色。
    pub bg: &'static str,
    /// 文字色。
    pub text: &'static str,
    /// 节点填充。
    pub node: &'static str,
    /// 节点描边。
    pub node_stroke: &'static str,
    /// 边。
    pub edge: &'static str,
    /// combo 填充。
    pub combo: &'static str,
    /// combo 描边。
    pub combo_stroke: &'static str,
}

/// 亮色主题（G6 `light`）。
pub const LIGHT: Theme = Theme {
    dark: false,
    bg: "#ffffff",
    text: "#000000",
    node: "#1783ff",
    node_stroke: "#000000",
    edge: "#99add1",
    combo: "#99ADD1",
    combo_stroke: "#99add1",
};

/// 暗色主题（G6 `dark`）。
pub const DARK: Theme = Theme {
    dark: true,
    bg: "#000000",
    text: "#ffffff",
    node: "#1783ff",
    node_stroke: "#d0e4ff",
    edge: "#637088",
    combo: "#fdfdfd",
    combo_stroke: "#99add1",
};

/// 节点默认色板（主题的 `palette.color`，没有 `field` 时不分配）。
pub const NODE_PALETTE: [&str; 10] = [
    "#1783FF", "#00C9C9", "#F08F56", "#D580FF", "#7863FF", "#DB9D0D", "#60C42D", "#FF80CA",
    "#2491B3", "#17C76F",
];

/// 边默认色板。
pub const EDGE_PALETTE: [&str; 11] = [
    "#99ADD1", "#1783FF", "#00C9C9", "#F08F56", "#D580FF", "#7863FF", "#DB9D0D", "#60C42D",
    "#FF80CA", "#2491B3", "#17C76F",
];

/// 圆环分段默认色板（tableau）。
pub const TABLEAU: [&str; 10] = [
    "rgb(78, 121, 167)",
    "rgb(242, 142, 44)",
    "rgb(225, 87, 89)",
    "rgb(118, 183, 178)",
    "rgb(89, 161, 79)",
    "rgb(237, 201, 73)",
    "rgb(175, 122, 161)",
    "rgb(255, 157, 167)",
    "rgb(156, 117, 95)",
    "rgb(186, 176, 171)",
];

/// 内置命名色板（`spectral` / `tableau` / `oranges` / `greens` / `blues`）。
///
/// 示例：`named("blues")` -> 9 个由浅到深的蓝；`named("x")` -> `None`。
pub fn named(name: &str) -> Option<Vec<&'static str>> {
    Some(match name {
        "spectral" => vec![
            "rgb(158, 1, 66)",
            "rgb(213, 62, 79)",
            "rgb(244, 109, 67)",
            "rgb(253, 174, 97)",
            "rgb(254, 224, 139)",
            "rgb(255, 255, 191)",
            "rgb(230, 245, 152)",
            "rgb(171, 221, 164)",
            "rgb(102, 194, 165)",
            "rgb(50, 136, 189)",
            "rgb(94, 79, 162)",
        ],
        "tableau" => TABLEAU.to_vec(),
        "oranges" => vec![
            "rgb(255, 245, 235)",
            "rgb(254, 230, 206)",
            "rgb(253, 208, 162)",
            "rgb(253, 174, 107)",
            "rgb(253, 141, 60)",
            "rgb(241, 105, 19)",
            "rgb(217, 72, 1)",
            "rgb(166, 54, 3)",
            "rgb(127, 39, 4)",
        ],
        "greens" => vec![
            "rgb(247, 252, 245)",
            "rgb(229, 245, 224)",
            "rgb(199, 233, 192)",
            "rgb(161, 217, 155)",
            "rgb(116, 196, 118)",
            "rgb(65, 171, 93)",
            "rgb(35, 139, 69)",
            "rgb(0, 109, 44)",
            "rgb(0, 68, 27)",
        ],
        "blues" => vec![
            "rgb(247, 251, 255)",
            "rgb(222, 235, 247)",
            "rgb(198, 219, 239)",
            "rgb(158, 202, 225)",
            "rgb(107, 174, 214)",
            "rgb(66, 146, 198)",
            "rgb(33, 113, 181)",
            "rgb(8, 81, 156)",
            "rgb(8, 48, 107)",
        ],
        _ => return None,
    })
}

/// 元素类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 节点。
    Node,
    /// 边。
    Edge,
    /// combo。
    Combo,
}

impl Kind {
    /// 选项里的键名。示例：`Kind::Edge.key()` -> `"edge"`。
    pub fn key(self) -> &'static str {
        match self {
            Kind::Node => "node",
            Kind::Edge => "edge",
            Kind::Combo => "combo",
        }
    }
}

impl Theme {
    /// 这一类元素的主题默认样式（G6 `themes/base.ts` 里与绘制有关的部分）。
    ///
    /// 示例：`LIGHT.defaults(Kind::Node)["size"]` -> `32`。
    pub fn defaults(&self, kind: Kind) -> Map<String, Value> {
        let v = match kind {
            Kind::Node => json!({
                "size": 32, "fill": self.node, "fillOpacity": 1, "lineWidth": 0,
                "stroke": self.node_stroke, "strokeOpacity": 1,
                "labelFill": self.text, "labelFillOpacity": 0.85, "labelFontSize": 12,
                "labelFontWeight": 400, "labelOffsetY": 2, "labelPlacement": "bottom",
                "labelBackground": false, "iconFill": "#fff", "iconFontSize": 16,
            }),
            Kind::Edge => json!({
                "stroke": self.edge, "lineWidth": 1, "strokeOpacity": 1,
                "labelFill": self.text, "labelFontSize": 12, "labelFontWeight": 400,
                "labelPlacement": "center", "labelBackground": false,
                "endArrow": false, "startArrow": false,
            }),
            Kind::Combo => json!({
                "fill": self.combo, "fillOpacity": 0.04, "stroke": self.combo_stroke,
                "lineWidth": 1, "strokeOpacity": 1, "padding": 10,
                "labelFill": self.text, "labelFontSize": 12, "labelFontWeight": 400,
                "labelPlacement": "bottom", "labelBackground": false,
            }),
        };
        match v {
            Value::Object(m) => m,
            _ => Map::new(),
        }
    }

    /// 主题的状态样式（`selected` / `active` / `highlight` / `inactive` / `disabled` 的绘制相关部分）。
    ///
    /// 示例：`LIGHT.state(Kind::Node, "selected")["lineWidth"]` -> `4`；未知状态 -> 空。
    pub fn state(&self, kind: Kind, state: &str) -> Map<String, Value> {
        // G6 `themes/base.ts` 的 state 段（与绘制有关的键）；不透明度按亮 / 暗主题的 token。
        let (sel_halo, act_halo, inactive, disabled_opacity) = if self.dark {
            (0.45, 0.25, 0.45, 0.25)
        } else {
            (0.25, 0.15, 0.25, 0.06)
        };
        let disabled = if self.dark { "#D0E4FF" } else { "#1B324F" };
        let v = match (kind, state) {
            (Kind::Node, "selected") => json!({
                "halo": true, "haloLineWidth": 24, "haloStrokeOpacity": sel_halo,
                "labelFontWeight": "bold", "lineWidth": 4, "stroke": self.node_stroke
            }),
            (Kind::Node, "active") => {
                json!({"halo": true, "haloLineWidth": 12, "haloStrokeOpacity": act_halo})
            }
            (Kind::Node, "highlight") => json!({
                "labelFontWeight": "bold", "lineWidth": 4, "stroke": self.node_stroke,
                "strokeOpacity": 0.85
            }),
            (Kind::Node, "inactive") => json!({
                "fillOpacity": inactive, "labelFillOpacity": inactive, "strokeOpacity": inactive
            }),
            (Kind::Node, "disabled") => json!({
                "fill": disabled, "fillOpacity": disabled_opacity, "iconFill": disabled,
                "labelFillOpacity": 0.25, "strokeOpacity": disabled_opacity
            }),
            (Kind::Edge, "selected") => json!({
                "halo": true, "haloStrokeOpacity": 0.25, "labelFontSize": 14,
                "labelFontWeight": "bold", "lineWidth": 3
            }),
            (Kind::Edge, "active") => json!({"halo": true, "haloStrokeOpacity": 0.15}),
            (Kind::Edge, "highlight") => json!({"labelFontWeight": "bold", "lineWidth": 3}),
            (Kind::Edge, "inactive") => json!({
                "stroke": disabled, "strokeOpacity": 0.08, "labelOpacity": 0.25
            }),
            (Kind::Edge, "disabled") => json!({
                "stroke": if self.dark { "#637088" } else { "#d9d9d9" }, "strokeOpacity": 0.45,
                "labelOpacity": 0.25
            }),
            (Kind::Combo, "selected") => json!({
                "halo": true, "labelFontSize": 14, "labelFontWeight": "bold", "lineWidth": 4
            }),
            (Kind::Combo, "active") => json!({"halo": true}),
            (Kind::Combo, "inactive") => json!({"fillOpacity": 0.65, "labelOpacity": 0.25}),
            _ => json!({}),
        };
        match v {
            Value::Object(m) => m,
            _ => Map::new(),
        }
    }
}
