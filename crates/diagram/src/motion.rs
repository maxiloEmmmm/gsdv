//! 动画几何的单位换算：前端给的边流动（[`Flow`]）与节点循环动效（[`Pulse`]）的长度、速度都是 GUI 像素，
//! 字符格几何（终端）里换算成格。
//!
//! 换算规则（终端画家之后可以调参，改这里的常量与函数即可）：
//! - 统一按"每列多少像素"换算：字符格折线的长度按格坐标量（一行与一列都算 1），所以长度、速度都除以
//!   `px_per_col`。竖直段因此比 GUI 里走得快一倍（一行约 2 列高），换来水平、竖直段的虚线节奏一致。
//! - 虚线的实 / 空段四舍五入到整格，至少 1 格（不足一格的虚线在字符格里画不出来）。
//! - 速度不取整（画家按时间累计偏移），保留正负号（正数从路径起点流向终点）。
//! - 光晕宽度、涟漪外扩距离至少 1 格；周期、环数、颜色不变。
//! - 节点-边图（G6）用各换算档自己的 `px_per_col`（[`crate::network::CellScale`]，8 → 16px）；mermaid 图的
//!   字符格排版不是按像素缩放来的，按 [`MERMAID_PX_PER_COL`] 换算。
//!
//! 示例：mermaid `animation: fast` 的 `Flow { dash: [9, 5], speed: 45 }`、每列 8px ->
//! `Flow { dash: [1, 1], speed: 5.625 }`。

use vizshape::motion::{Flow, Pulse};

/// mermaid 图在字符格里"每列相当于多少像素"：mermaid 默认字号 16px，等宽字符的格宽约半个字号。
pub const MERMAID_PX_PER_COL: f64 = 8.0;

/// 字符格里最短的虚线段 / 光晕宽度（格）。
const MIN_CELLS: f32 = 1.0;

/// 像素 → 格的比例；非正、非有限时按 [`MERMAID_PX_PER_COL`]。
///
/// 示例：`per_px(16.0) -> 1/16`；`per_px(0.0) -> 1/8`。
fn per_px(px_per_col: f64) -> f32 {
    let p = if px_per_col.is_finite() && px_per_col > 0.0 {
        px_per_col
    } else {
        MERMAID_PX_PER_COL
    };
    (1.0 / p) as f32
}

/// 边流动换算到格：虚线段四舍五入、至少 1 格，速度按比例。
///
/// 示例：G6 `ant-line` 的 `Flow { dash: [10, 10], speed: 40 }`、每列 8px -> `Flow { dash: [1, 1], speed: 5 }`；
/// 每列 4px -> `dash [3, 3]`（2.5 四舍五入）、`speed 10`。
pub fn flow_cells(flow: Flow, px_per_col: f64) -> Flow {
    let k = per_px(px_per_col);
    let seg = |v: f32| (v * k).round().max(MIN_CELLS);
    Flow {
        dash: [seg(flow.dash[0]), seg(flow.dash[1])],
        speed: flow.speed * k,
    }
}

/// 节点循环动效换算到格：光晕宽度、涟漪外扩距离按比例且至少 1 格，周期与环数不变。
///
/// 示例：`Breathe { width: 20, .. }`、每列 8px -> `width 2.5`；`Ripple { spread: 4, .. }`、每列 8px -> `spread 1`。
pub fn pulse_cells(pulse: Pulse, px_per_col: f64) -> Pulse {
    let k = per_px(px_per_col);
    let len = |v: f32| (v * k).max(MIN_CELLS);
    match pulse {
        Pulse::Breathe {
            period,
            width,
            color,
        } => Pulse::Breathe {
            period,
            width: len(width),
            color,
        },
        Pulse::Ripple {
            period,
            rings,
            spread,
            color,
        } => Pulse::Ripple {
            period,
            rings,
            spread: len(spread),
            color,
        },
    }
}

#[cfg(test)]
#[path = "motion_test.rs"]
mod tests;
