//! 节点循环动效在字符格上的画法（终端粗，按读得清简化）。
//!
//! - **呼吸**（G6 `breathing-circle`：光晕宽度 0 ↔ `width`，单程 `period`）：终端画不了光晕，改成节点边框本身
//!   "呼吸"——边框颜色在原色与光晕色之间往返（[`breathe`] 的相位 0 → 1 → 0），相位过半（[`SWELL_AT`]）时
//!   边框换成粗线字形（`┏━┓`），对应光晕变宽；纯文本里也看得出在动。光晕宽度不影响画法（终端里一格就很宽）。
//! - **涟漪**（G6 `ripple-circle`：`rings` 个圆环依次错开 `period / rings`，各自从节点边缘外扩 `spread` 并淡出）：
//!   每个环是节点外一圈虚线框（`╭┄╮ ┆ ╰┄╯`），外扩距离按相位取整到 `1..=round(spread)` 列、行数减半（一行约
//!   两列高），颜色按 `1 - 相位` 向背景混合（G6 从 0.5 淡到 0，终端从 1 开始，否则一出来就很暗）；环只画在
//!   空着的格子上，不盖边、节点与文字。
//!   环数有意少于 G6：一个环在终端里占满一整格，环数不少于外扩格数时每一格任何时刻都有环、字形一帧不变
//!   （只剩颜色在变）；终端只画 `min(rings, max(1, round(spread) - 1))` 个环、在周期里等距错开，总有一格空着，
//!   空格随时间向外走，纯文本里也看得出在扩散。
//!
//! 示例：`Breathe { period: 1000 }`、`t = 500` -> 相位 0.5（粗线、颜色在两色中间）；`Ripple { period: 5000,
//! rings: 5, spread: 3 }`、`t = 0` -> 2 个环，外扩 1、2 列；`t = 2000` -> 外扩 2、3 列。

use crate::grid::{Grid, LineStyle, Pen, dir, glyph};
use vizshape::style::Rgb;

/// 呼吸相位过这个值时边框换成粗线。
pub const SWELL_AT: f32 = 0.5;

/// 呼吸相位：单程 `period` 毫秒从 0 到 1 再回到 0（三角波，两端 smoothstep 放缓，像 G6 的缓动往返）。
///
/// 示例：`breathe(1000, 0) -> 0`、`breathe(1000, 500) -> 0.5`、`breathe(1000, 1000) -> 1`、`breathe(1000, 2000) -> 0`。
pub fn breathe(period: f32, t_ms: f32) -> f32 {
    if period <= 0.0 {
        return 0.0;
    }
    let x = f64::from(t_ms / period).rem_euclid(2.0) as f32;
    let tri = if x <= 1.0 { x } else { 2.0 - x };
    tri * tri * (3.0 - 2.0 * tri)
}

/// 光晕色：配置色，否则节点填充色；与边框原色相同（看不出变化）时用原色提亮。
///
/// 示例：`glow(None, Some(红), 蓝)` -> 红；`glow(None, None, 蓝)` -> 蓝与白混合。
pub fn glow(color: Option<Rgb>, fill: Option<Rgb>, stroke: Rgb) -> Rgb {
    color
        .or(fill)
        .filter(|&c| c != stroke)
        .unwrap_or_else(|| stroke.mix(Rgb(0xff, 0xff, 0xff), 0.6))
}

/// 涟漪的一个环。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ring {
    /// 向左右外扩的列数（≥ 1）。
    pub dx: i64,
    /// 向上下外扩的行数（≥ 1）。
    pub dy: i64,
    /// 透明度（`1 - 相位`）。
    pub alpha: f32,
}

/// 时刻 `t_ms` 的各个环（终端环数见模块文档），按外扩距离从内到外（内环先画，叠在同一格时内环优先）。
///
/// 示例：`ripple(5000, 5, 3, 0)` -> 相位 0、0.5 的 2 个环，`dx` 1、2；`ripple(5000, 5, 3, 2000)` -> 相位 0.4、0.9，
/// `dx` 2、3。
pub fn ripple(period: f32, rings: u8, spread: f32, t_ms: f32) -> Vec<Ring> {
    if period <= 0.0 || rings == 0 {
        return Vec::new();
    }
    let n = spread.round().max(1.0);
    // 终端环数：少于外扩格数，空格才会移动。
    let k = f32::from(rings).min((n - 1.0).max(1.0)) as u8;
    let base = f64::from(t_ms / period);
    let mut out: Vec<(f32, Ring)> = (0..k)
        .map(|i| {
            let q = (base - f64::from(i) / f64::from(k)).rem_euclid(1.0) as f32;
            let d = (1.0 + (q * n).floor()).min(n) as i64;
            (
                q,
                Ring {
                    dx: d,
                    dy: (d + 1) / 2,
                    alpha: 1.0 - q,
                },
            )
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|(_, r)| r).collect()
}

/// 一个待画的环：外框（内容坐标）与颜色。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RingDraw {
    /// 左。
    pub x: i64,
    /// 上。
    pub y: i64,
    /// 宽。
    pub w: i64,
    /// 高。
    pub h: i64,
    /// 颜色（已向背景混合）。
    pub fg: Rgb,
}

/// 画一个环：圆角虚线框，只画在空格上。宽或高不足 2 时不画。
///
/// 示例：`RingDraw { x: 0, y: 0, w: 4, h: 3, .. }` 画在空画布上 -> `╭┄┄╮` / `┆  ┆` / `╰┄┄╯`。
pub fn draw_ring(g: &mut Grid, r: &RingDraw) {
    if r.w < 2 || r.h < 2 {
        return;
    }
    let pen = Pen {
        fg: Some(r.fg),
        ..Pen::default()
    };
    let (x1, y1) = (r.x + r.w - 1, r.y + r.h - 1);
    let mut put = |x: i64, y: i64, ch: char| {
        if g.at(x, y).ch == ' ' {
            g.put(x, y, ch, pen);
        }
    };
    let h = glyph(dir::E | dir::W, LineStyle::Dashed);
    let v = glyph(dir::N | dir::S, LineStyle::Dashed);
    for x in r.x + 1..x1 {
        put(x, r.y, h);
        put(x, y1, h);
    }
    for y in r.y + 1..y1 {
        put(r.x, y, v);
        put(x1, y, v);
    }
    put(r.x, r.y, '╭');
    put(x1, r.y, '╮');
    put(r.x, y1, '╰');
    put(x1, y1, '╯');
}

#[cfg(test)]
#[path = "pulse_test.rs"]
mod tests;
