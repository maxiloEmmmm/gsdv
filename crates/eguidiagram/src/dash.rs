//! 虚线：规格（实长、空长、速度）与 CPU 按相位切段。
//!
//! 规则（CPU 与 GPU 着色器虚线 `segments.wgsl` 的 `seg_dash` 相同）：路径长度 `s` 处可见 ⇔
//! `(s − 速度 × 时间) mod (实长 + 空长) < 实长`。相位为 0 时与 egui `Shape::dashed_line` 逐段相同（从路径起点
//! 开始一段实线，每段折线各出一条平头线段）。

use egui::{Pos2, Shape, Stroke};

/// 一种虚线（屏幕 / 局部单位，已乘缩放）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dash {
    /// 实线段长。
    pub on: f32,
    /// 空白段长。
    pub off: f32,
    /// 流动速度（每秒；正数从路径起点流向终点，0 = 静止虚线）。
    pub speed: f32,
}

impl Dash {
    /// 静止虚线。示例：`Dash::fixed(3.0, 3.0).speed -> 0.0`。
    pub fn fixed(on: f32, off: f32) -> Dash {
        Dash {
            on,
            off,
            speed: 0.0,
        }
    }

    /// 时刻 `time`（秒）的相位：路径坐标平移多少。示例：速度 45、`time 2` -> `90`。
    pub fn phase(&self, time: f32) -> f32 {
        self.speed * time
    }
}

/// 按相位把折线切成实线段追加到 `out`（每段折线各出平头线段，同 egui `dashed_line`）。`phase` 是
/// [`Dash::phase`]；周期不正或空长 ≤ 0 时画整条实线。
///
/// 示例：`[(0,0), (10,0)]`、实 3 空 2、相位 0 -> `[0,3]`、`[5,8]` 两段；相位 1 -> `[0,0]`…`[1,4]`、`[6,9]`。
pub fn cut(path: &[Pos2], dash: Dash, phase: f32, stroke: Stroke, out: &mut Vec<Shape>) {
    let period = dash.on + dash.off;
    if !(dash.off > 0.0 && period > 0.0 && period.is_finite() && phase.is_finite()) {
        if path.len() >= 2 {
            out.push(Shape::line(path.to_vec(), stroke));
        }
        return;
    }
    let mut s = 0.0f32;
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b - a).length();
        if len <= 0.0 {
            continue;
        }
        let (s0, s1) = (s, s + len);
        // 第一个与 [s0, s1) 相交的实段的起点：phase + k·period。
        let mut start = phase + ((s0 - phase) / period).floor() * period;
        while start < s1 {
            let (lo, hi) = (start.max(s0), (start + dash.on).min(s1));
            if hi > lo {
                let at = |x: f32| a + (b - a) * ((x - s0) / len);
                out.push(Shape::line_segment([at(lo), at(hi)], stroke));
            }
            start += period;
        }
        s = s1;
    }
}

#[cfg(test)]
#[path = "dash_test.rs"]
mod tests;
