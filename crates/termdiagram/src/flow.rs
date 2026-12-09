//! 边流动在字符格上的画法：沿路径的弧长相位决定哪些格子画线。
//!
//! 规则（[`Dash::lit`]）：路径上每个格子有一个弧长序号 `s`（框线折线按经过的格子数，盲文斜线按格坐标的
//! 欧氏长度，一行与一列都算 1，与 `diagram::motion` 的换算一致），`(s - speed·t) mod (on + off) < on` 的格子
//! 画线字符，其余格子是"空段"：
//! - 框线折线：空段画暗色的 [`GAP_GLYPH`]（`·`，颜色向背景混到 [`GAP_ALPHA`]），只画在还空着的格子上——
//!   别的线经过这一格时让给那条线，交叉处不断；
//! - 盲文斜线：空段不点点（点变稀疏）。
//!
//! 箭头等端点标记总是画；与节点边框相接的 `┬` 也总是画（边从哪里出发始终看得出）。速度为正时虚线从起点
//! 流向终点。
//!
//! 示例：`Flow { dash: [1, 1], speed: 5 }`、`t = 0` -> 序号 0、2、4…的格子画线；`t = 200 ms` 时相位走了 1 格，
//! 换成 1、3、5…。

use crate::grid::{Grid, Pen};
use vizshape::motion::Flow;
use vizshape::style::Rgb;

/// 空段的字形。
pub const GAP_GLYPH: char = '·';
/// 空段的颜色透明度（相对边的颜色，向背景混合）。
pub const GAP_ALPHA: f32 = 0.45;

/// 一条边在某一时刻的虚线相位。
///
/// 示例：`Dash::new(Flow { dash: [2, 1], speed: 1 }, 1000.0)` -> 周期 3、偏移 1：`lit(1.0) -> true`、`lit(0.5) -> false`。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dash {
    /// 实段长度（格）。
    on: f32,
    /// 周期（实 + 空，格）。
    period: f32,
    /// 相位偏移（格，已对周期取模）。
    shift: f32,
}

impl Dash {
    /// 时刻 `t_ms`（循环时间，毫秒）的相位；实段至少 1 格（字符格画不出更短的段），空段为 0 时总是实线。
    ///
    /// 示例：`Dash::new(Flow { dash: [1, 1], speed: 5 }, 200.0)` -> 偏移 1 格。
    pub fn new(flow: Flow, t_ms: f32) -> Dash {
        let on = flow.dash[0].max(1.0);
        let period = on + flow.dash[1].max(0.0);
        // 先用 f64 算总位移再取模：循环时间到几十分钟时 `speed·t` 很大，f32 直接相减会丢相位精度。
        let shift =
            (f64::from(flow.speed) * f64::from(t_ms) / 1000.0).rem_euclid(f64::from(period));
        Dash {
            on,
            period,
            shift: shift as f32,
        }
    }

    /// 弧长 `s`（格）处是否在实段上。
    ///
    /// 示例：`dash [1, 1]`、偏移 0：`lit(0.0) -> true`、`lit(1.0) -> false`、`lit(2.0) -> true`。
    pub fn lit(&self, s: f32) -> bool {
        (s - self.shift).rem_euclid(self.period) < self.on
    }
}

/// 框线折线的一个空段格：等所有线画完后，在还空着时画 [`GAP_GLYPH`]。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    /// 内容坐标的列。
    pub x: i64,
    /// 内容坐标的行。
    pub y: i64,
    /// 颜色（已向背景混合）。
    pub fg: Rgb,
}

/// 画空段：只画在空格上（别的线、标记、节点占着的格子不动）。
///
/// 示例：`(3, 0)` 是空格 -> 写 `·`；是 `│`（另一条边经过）-> 不变。
pub fn draw_gaps(g: &mut Grid, gaps: &[Gap]) {
    for gap in gaps {
        if g.at(gap.x, gap.y).ch == ' ' {
            g.put(
                gap.x,
                gap.y,
                GAP_GLYPH,
                Pen {
                    fg: Some(gap.fg),
                    ..Pen::default()
                },
            );
        }
    }
}

#[cfg(test)]
#[path = "flow_test.rs"]
mod tests;
