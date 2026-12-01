//! 元素的交互状态（GPU 侧，`docs/g6-design.md` §9.3）：宿主给出每个元素的状态字节、热集合、被拖的元素与
//! 平移（[`ElemState`]）；场景只写变了的部分。状态样式按元素类（节点 / 边 / combo / 其他）各一份
//! （[`slot_styles`]），取自 G6 主题的状态样式。

use super::compile::{SLOT_COMBO, SLOT_DRAG, SLOT_EDGE, SLOT_NODE, SLOT_OTHER, SLOTS};
use egui::Color32;
use vizgpu::instance::pack;
use vizgpu::state::{self, SlotStyle, StateGlobal, StateStyle};

/// 宿主这一帧的元素状态（元素号见 [`super::compile::Elements`]）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ElemState {
    /// 每个元素一个字节：bit0 active、bit1 选中、bit2 隐藏（[`vizgpu::state::E_ACTIVE`] 等）；短于元素数的部分按 0。
    pub bytes: Vec<u8>,
    /// 悬停的元素（热集合，≤ 8 个；多出的部分应写进字节）。
    pub hot: Vec<u32>,
    /// 有选中的元素（其余元素是 unselected）。
    pub any_selected: bool,
    /// 有激活的元素（其余元素是 inactive）。
    pub any_active: bool,
    /// 被拖的元素（整体平移 `drag_offset`）。
    pub drag_elems: Vec<u32>,
    /// 拖动平移（内容单位）。
    pub drag_offset: [f32; 2],
}

impl ElemState {
    /// 元素 `id` 的字节（越界为 0）。示例：`bytes [0, 2]` -> `get(1) == 2`、`get(9) == 0`。
    pub fn get(&self, id: u32) -> u8 {
        self.bytes.get(id as usize).copied().unwrap_or(0)
    }

    /// 给元素 `id` 置上 `bits`（自动加长）。示例：空状态 `set(2, E_SELECTED)` -> `bytes == [0, 0, 2]`。
    pub fn set(&mut self, id: u32, bits: u8) {
        let i = id as usize;
        if self.bytes.len() <= i {
            self.bytes.resize(i + 1, 0);
        }
        self.bytes[i] |= bits;
    }
}

/// 场景里最后写进 buffer 的状态（相同的不再写）。
#[derive(Debug, Clone)]
pub(crate) struct Written {
    /// 元素字节（按 4 字节对齐的长度）。
    pub bytes: Vec<u8>,
    /// 全局。
    pub global: Option<StateGlobal>,
    /// 被拖的元素。
    pub drag_elems: Vec<u32>,
    /// 拖动平移（档位空间）。
    pub drag_offset: [f32; 2],
}

impl Written {
    /// `n` 个元素、全 0。示例：`Written::new(5).bytes.len() == 8`。
    pub fn new(n: usize) -> Written {
        Written {
            bytes: vec![0; n.div_ceil(4) * 4],
            global: None,
            drag_elems: Vec::new(),
            drag_offset: [0.0; 2],
        }
    }
}

/// 状态样式：填充 / 描边透明度倍数，可选的描边覆盖色与线宽覆盖（内容单位）。
///
/// 示例：`style(0.25, 0.25, None, None)` -> 透明度 × 0.25、颜色线宽不变。
fn style(fill_k: f32, stroke_k: f32, stroke: Option<Color32>, width: Option<f32>) -> StateStyle {
    let mut s = StateStyle {
        fill_k,
        stroke_k,
        ..StateStyle::IDENTITY
    };
    if let Some(c) = stroke {
        s.stroke = pack(c);
        s.flags |= state::STROKE_OV;
    }
    if let Some(w) = width {
        s.width = w;
        s.flags |= state::WIDTH_OV;
    }
    s
}

/// 一个槽：active、inactive、selected、unselected 四种样式，不缩放。
///
/// 示例：`slot([a, b, c, d])` -> `st == [a, b, c, d]`、`zoom == 0`。
fn slot(st: [StateStyle; 4]) -> SlotStyle {
    SlotStyle {
        st,
        window: [1.0, 1.0, 0.0, 0.0],
        plot: [-1e9, -1e9, 1e9, 1e9],
        view: 0,
        zoom: 0,
        _pad: [0; 2],
    }
}

/// G6 主题的状态样式（`themes/base.ts` 的 node / edge / combo `state`），换成 GPU 状态样式；`scale` 是场景档位
/// （线宽覆盖按档位空间写，着色器再随视图缩放）。光晕（`halo`）画不出来，active 改用强调色描边表示。
///
/// - 节点：selected 线宽 4、描边 = 节点描边色；active 强调色描边、线宽 3；inactive 填充 / 描边 / 文字 × 0.25。
/// - 边：selected 线宽 3；active 线宽 2.5、强调色；inactive 描边 × 0.08、标签 × 0.25。
/// - combo：selected 线宽 4；active 强调色描边；inactive × 0.65。
/// - 其他（时序图元素）：与节点相同。拖动槽：不改样式，`zoom = 2`（平移整个元素），样式同节点。
///
/// 示例：`slot_styles(false, 1.0)[SLOT_NODE].st[2].width` -> `4.0`。
pub fn slot_styles(dark: bool, scale: f32) -> [SlotStyle; SLOTS] {
    let ink = if dark { Color32::WHITE } else { Color32::BLACK };
    let accent = Color32::from_rgb(0x17, 0x83, 0xFF);
    let w = |v: f32| Some(v * scale);
    let id = StateStyle::IDENTITY;
    let node = slot([
        style(1.0, 1.0, Some(accent), w(3.0)),
        style(0.25, 0.25, None, None),
        style(1.0, 1.0, Some(ink), w(4.0)),
        id,
    ]);
    let edge = slot([
        style(1.0, 1.0, Some(accent), w(2.5)),
        style(0.25, 0.08, None, None),
        style(1.0, 1.0, None, w(3.0)),
        id,
    ]);
    let combo = slot([
        style(1.0, 1.0, Some(accent), w(2.0)),
        style(0.65, 0.65, None, None),
        style(1.0, 1.0, None, w(4.0)),
        id,
    ]);
    let mut drag = node;
    drag.zoom = state::ZOOM_MOVE_ALL;
    let mut out = [slot([id; 4]); SLOTS];
    out[SLOT_NODE as usize] = node;
    out[SLOT_EDGE as usize] = edge;
    out[SLOT_COMBO as usize] = combo;
    out[SLOT_OTHER as usize] = node;
    out[SLOT_DRAG as usize] = drag;
    out
}
