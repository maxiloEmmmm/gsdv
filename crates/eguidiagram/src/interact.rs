//! 图交互的画家一侧（`docs/g6-design.md` §9.7）：命中索引与拓扑在 `vizcomp::graph_index`（[`GraphIndex`]，与终端
//! 共用）；这里是交互状态的外观（[`Look`]、[`looks`]，GPU 状态样式与 CPU 降级路径共用一份）与 CPU 路径按状态改
//! egui 形状（[`restyle`]）。

use egui::epaint::{ColorMode, Mesh};
use egui::{Color32, Shape};
use vizcomp::graph::Elem;
pub use vizcomp::graph_index::GraphIndex;

/// 一种交互状态的外观：填充 / 描边透明度倍数、描边覆盖色、线宽覆盖（内容单位）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// 填充（与文字）透明度倍数。
    pub fill_k: f32,
    /// 描边透明度倍数。
    pub stroke_k: f32,
    /// 描边覆盖色。
    pub stroke: Option<Color32>,
    /// 线宽覆盖（内容单位）。
    pub width: Option<f32>,
}

impl Look {
    /// 不改变。
    pub const IDENTITY: Look = Look {
        fill_k: 1.0,
        stroke_k: 1.0,
        stroke: None,
        width: None,
    };
}

/// 图例项变淡的外观（G6 legend `itemMarkerOpacity` / `itemLabelOpacity` 0.5）：有被点 / 悬停的图例项时其余项用它。
pub const LEGEND_DIM: Look = Look {
    fill_k: 0.5,
    stroke_k: 0.5,
    stroke: None,
    width: None,
};

/// 状态外观表：`[元素类][状态]`，元素类 = 节点、边、combo、其他；状态 = active、inactive、selected、unselected。
/// 取自 G6 主题的状态样式（`themes/base.ts`）；光晕画不出来，active 用强调色描边表示。
///
/// - 节点：selected 线宽 4、描边 = 墨色；active 墨色、线宽 2（强调色在蓝色节点上看不出来）；inactive × 0.25。
/// - 边：selected 线宽 3；active 强调色、线宽 2.5；inactive 描边 × 0.08、标签 × 0.25。
/// - combo：selected 线宽 4；active 强调色、线宽 2；inactive × 0.65。其他同节点。
///
/// `dim_unselected`（click-select 的 `unselectedState`）：unselected 用 inactive 的外观。
///
/// 示例：`looks(false, false)[0][2].width` -> `Some(4.0)`。
pub fn looks(dark: bool, dim_unselected: bool) -> [[Look; 4]; 4] {
    let ink = if dark { Color32::WHITE } else { Color32::BLACK };
    let accent = Color32::from_rgb(0x17, 0x83, 0xFF);
    let l = |fill_k, stroke_k, stroke, width| Look {
        fill_k,
        stroke_k,
        stroke,
        width,
    };
    let id = Look::IDENTITY;
    let node = [
        l(1.0, 1.0, Some(ink), Some(2.0)),
        l(0.25, 0.25, None, None),
        l(1.0, 1.0, Some(ink), Some(4.0)),
        id,
    ];
    let edge = [
        l(1.0, 1.0, Some(accent), Some(2.5)),
        l(0.25, 0.08, None, None),
        l(1.0, 1.0, None, Some(3.0)),
        id,
    ];
    let combo = [
        l(1.0, 1.0, Some(accent), Some(2.0)),
        l(0.65, 0.65, None, None),
        l(1.0, 1.0, None, Some(4.0)),
        id,
    ];
    let mut t = [node, edge, combo, node];
    if dim_unselected {
        for row in &mut t {
            row[3] = row[1];
        }
    }
    t
}

/// 元素类下标（[`looks`] 的第一维；图例项归"其他"，它的外观不查表，见 [`look_of`]）。示例：`Edge(_)` -> `1`。
pub fn class_of(e: Elem) -> usize {
    match e {
        Elem::Node(_) => 0,
        Elem::Edge(_) => 1,
        Elem::Combo(_) => 2,
        Elem::Legend(_) => 3,
    }
}

/// 一个元素在交互状态里的外观（逐元素规则，与 GPU 的逐元素模式相同）：选中 > active > inactive（有激活
/// 且 `dim_others`）> unselected（有选中）；都不是返回 `None`。
///
/// 图例项只看图例状态：有被点 / 悬停的项时其余项是 [`LEGEND_DIM`]。
///
/// 示例：选中了节点 1 -> `look_of(state, Node(1), ..)` 是 selected 外观，`Node(2)` 是 unselected（恒等）；
/// 图例状态 `{0}` -> `Legend(1)` 是 `LEGEND_DIM`、`Legend(0)` 是 `None`。
pub fn look_of(state: &vizcomp::graph::State, e: Elem, table: &[[Look; 4]; 4]) -> Option<Look> {
    if let Elem::Legend(k) = e {
        return vizcomp::graph::legend_dimmed(&state.legend, k).then_some(LEGEND_DIM);
    }
    let row = &table[class_of(e)];
    if state.selected.contains(&e) {
        Some(row[2])
    } else if state.active.contains(&e) {
        Some(row[0])
    } else if state.dim_others && !state.active.is_empty() {
        Some(row[1])
    } else if !state.selected.is_empty() {
        Some(row[3])
    } else {
        None
    }
}

/// 颜色乘透明度。示例：`k(WHITE, 0.5)` -> 半透明白。
fn k(c: Color32, k: f32) -> Color32 {
    if k == 1.0 { c } else { c.gamma_multiply(k) }
}

/// CPU 路径：按外观改一个 egui 形状（`scale` 是当前缩放，线宽覆盖乘它）。
///
/// 示例：inactive（× 0.25）的节点填充多边形 -> 填充色透明度 × 0.25；selected 的描边 -> 线宽 4 × scale。
pub fn restyle(s: &mut Shape, look: &Look, scale: f32) {
    let width = |w: f32| look.width.map_or(w, |v| v * scale.max(0.6));
    match s {
        Shape::Vec(v) => {
            for s in v {
                restyle(s, look, scale);
            }
        }
        Shape::Path(p) => {
            p.fill = k(p.fill, look.fill_k);
            // 没有描边的节点轮廓（G6 默认 lineWidth 0）：线宽覆盖时也要画出描边。
            if p.stroke.width > 0.0 || (p.closed && look.width.is_some() && look.stroke.is_some()) {
                p.stroke.width = width(p.stroke.width);
                if let ColorMode::Solid(c) = p.stroke.color {
                    p.stroke.color = ColorMode::Solid(look.stroke.unwrap_or(k(c, look.stroke_k)));
                }
            }
        }
        Shape::LineSegment { stroke, .. } => {
            stroke.width = width(stroke.width);
            stroke.color = look.stroke.unwrap_or(k(stroke.color, look.stroke_k));
        }
        Shape::Rect(r) => {
            r.fill = k(r.fill, look.fill_k);
            if r.stroke.width > 0.0 {
                r.stroke.width = width(r.stroke.width);
                r.stroke.color = look.stroke.unwrap_or(k(r.stroke.color, look.stroke_k));
            }
        }
        Shape::Circle(c) => {
            c.fill = k(c.fill, look.fill_k);
            if c.stroke.width > 0.0 {
                c.stroke.width = width(c.stroke.width);
                c.stroke.color = look.stroke.unwrap_or(k(c.stroke.color, look.stroke_k));
            }
        }
        Shape::Text(t) => t.opacity_factor *= look.fill_k,
        Shape::Mesh(m) if look.fill_k != 1.0 => {
            let mut mm: Mesh = (**m).clone();
            for v in &mut mm.vertices {
                v.color = k(v.color, look.fill_k);
            }
            *m = std::sync::Arc::new(mm);
        }
        _ => {}
    }
}
