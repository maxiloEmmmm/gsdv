//! 交互的公共部分：与后端无关的抽象输入（[`Input`] / [`Key`]），以及宿主状态里集合类状态的迁移
//! （图例过滤、选中都是"开关一个值"，[`toggle`]）。
//!
//! 模型（见 `docs/vizcomp-design.md`）：状态归宿主所有；组件的迁移是纯函数（事件 + 当前状态 -> 新状态 /
//! 动作）：轨道 [`crate::track::on`]、框选 [`crate::brush`]、视口 [`crate::viewport`]。图表层的分派器
//! （先控件、再图例、再绘图区的图元）留在 termchart / eguichart，因为它要访问布局与图元。

use std::collections::HashSet;
use std::hash::Hash;

/// 抽象输入（与终端库、egui 无关）。坐标是后端单位：终端是格，egui 是图表局部逻辑像素。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// 指针移动。
    Move(u16, u16),
    /// 指针离开。
    Leave,
    /// 左键单击。
    Click(u16, u16),
    /// 开始拖动。
    DragStart(u16, u16),
    /// 拖动中。
    Drag(u16, u16),
    /// 结束拖动。
    DragEnd(u16, u16),
    /// 滚轮：正数向上（放大）。
    Wheel(u16, u16, i8),
    /// 按键。
    Key(Key),
}

/// 交互用到的按键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// ←
    Left,
    /// →
    Right,
    /// ↑
    Up,
    /// ↓
    Down,
    /// 回车（选中焦点图元）。
    Enter,
    /// Esc（清除焦点、选中、视口）。
    Escape,
    /// +（放大）。
    ZoomIn,
    /// -（缩小）。
    ZoomOut,
}

/// 开关集合里的一个值：在就移除，不在就加入（图例过滤的隐藏值、选中的图元）。返回之后是否在集合里。
///
/// 例：`{a}` 开关 `a` -> `{}`，返回 `false`；`{}` 开关 `b` -> `{b}`，返回 `true`
pub fn toggle<K: Eq + Hash>(set: &mut HashSet<K>, value: K) -> bool {
    if set.remove(&value) {
        false
    } else {
        set.insert(value);
        true
    }
}
