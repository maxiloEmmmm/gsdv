//! 一帧的动画参数（[`Fx`]）与终端上的透明度规则（[`Look`]）。
//!
//! 终端没有 alpha，透明度这样表现（过渡里的淡入淡出、交叉淡化、涟漪淡出共用）：
//! - 颜色向背景色混合：`背景 + (原色 - 背景) × alpha`（[`Look::color`]）。背景取主题的 `background`，
//!   没给时按 [`FALLBACK_BG`]（深色终端；浅色终端里淡出的东西会先变深再消失，仍读得出"在淡出"）。
//! - 框线、线、底色在 `alpha <` [`ALPHA_MIN`] 时不画（混到几乎是背景色的字形只会留下噪点）。
//! - 文字在 `alpha <` [`TEXT_MIN_ALPHA`] 时不画：半透明的字盖在别的内容上读不清，交叉淡化的新旧文字
//!   （两边 alpha 互补）因此同一时刻只显示一份；文字用终端默认前景色（没有颜色可混）时，
//!   `alpha <` [`TEXT_DIM_ALPHA`] 加弱化属性（SGR 2）。
//!
//! 示例：背景黑、原色白、`alpha 0.5` -> 灰 `Rgb(128, 128, 128)`；`alpha 0.1` 的框不画；`alpha 0.4` 的文字不画。

use crate::render::Theme;
use std::ops::Range;
use vizshape::geom::Geometry;
use vizshape::motion::{Flow, Pulse};
use vizshape::style::Rgb;

/// 主题没给背景色时，透明度混合用的背景（深色终端的常见底色）。
pub const FALLBACK_BG: Rgb = Rgb(0x1e, 0x1e, 0x1e);
/// 框线、线、底色的最低可见透明度：低于它不画。
pub const ALPHA_MIN: f32 = 0.15;
/// 文字的最低可见透明度：低于它不画。
pub const TEXT_MIN_ALPHA: f32 = 0.5;
/// 默认前景色的文字低于这个透明度时加弱化属性（没有颜色可混）。
pub const TEXT_DIM_ALPHA: f32 = 0.85;

/// 一个图元的画法参数：透明度与混合用的背景色。
///
/// 示例：`Look { alpha: 1.0, bg }.color(c) == c`；`Look { alpha: 0.0, bg }.color(c) == bg`。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// 透明度（1 = 不透明）。
    pub alpha: f32,
    /// 混合用的背景色。
    pub bg: Rgb,
}

impl Look {
    /// 不透明（静态画法）。示例：`Look::solid(&Theme::default()).alpha` -> `1.0`。
    pub fn solid(theme: &Theme) -> Look {
        Look::new(1.0, theme)
    }

    /// 按主题的背景色建一个画法（背景未知时用 [`FALLBACK_BG`]）。
    ///
    /// 示例：`Look::new(0.5, &Theme { background: Some(黑), .. })` -> `bg == 黑`。
    pub fn new(alpha: f32, theme: &Theme) -> Look {
        Look {
            alpha,
            bg: theme.background.unwrap_or(FALLBACK_BG),
        }
    }

    /// 颜色按透明度向背景混合（不透明时原样返回，静态画法逐位不变）。
    ///
    /// 示例：背景 `Rgb(0,0,0)`、`alpha 0.5`：`color(Rgb(200, 100, 0))` -> `Rgb(100, 50, 0)`。
    pub fn color(&self, c: Rgb) -> Rgb {
        if self.alpha >= 1.0 {
            c
        } else {
            self.bg.mix(c, self.alpha)
        }
    }

    /// 可选颜色的混合（`None` 是终端默认色，原样返回）。示例：`fg(None)` -> `None`。
    pub fn fg(&self, c: Option<Rgb>) -> Option<Rgb> {
        c.map(|c| self.color(c))
    }

    /// 框线、线、底色是否画。示例：`alpha 0.1` -> `false`；`alpha 0.2` -> `true`。
    pub fn visible(&self) -> bool {
        self.alpha >= ALPHA_MIN
    }

    /// 文字是否画。示例：`alpha 0.49` -> `false`；`alpha 0.5` -> `true`。
    pub fn text_visible(&self) -> bool {
        self.alpha >= TEXT_MIN_ALPHA
    }

    /// 默认前景色的文字是否加弱化属性。示例：`alpha 0.6` -> `true`；`alpha 1.0` -> `false`。
    pub fn text_dim(&self) -> bool {
        self.alpha < TEXT_DIM_ALPHA
    }
}

/// 一帧的动画参数。静态画法用 [`Fx::NONE`]。
///
/// 示例：过渡中 `Fx { alpha: Some(&alpha), loops: None }`；有边流动时
/// `Fx { alpha: None, loops: Some(Loops { t_ms: 1200.0, index: &ix }) }`。
#[derive(Debug, Clone, Copy, Default)]
pub struct Fx<'a> {
    /// 每个图元的透明度（与 `geom.prims` 下标对应，[`vizshape::tween::Tween::frame_into`] 的输出）；
    /// `None` 全部不透明。
    pub alpha: Option<&'a [f32]>,
    /// 循环动效（边流动、呼吸、涟漪）；`None` 不画（边按原线型、节点不动）。
    pub loops: Option<Loops<'a>>,
}

impl Fx<'_> {
    /// 静态画法：不透明、没有循环动效。
    pub const NONE: Fx<'static> = Fx {
        alpha: None,
        loops: None,
    };

    /// 第 `i` 个图元的透明度（没给时 1）。示例：`alpha [0.3]`：`alpha_of(0) -> 0.3`、`alpha_of(5) -> 1.0`。
    pub fn alpha_of(&self, i: usize) -> f32 {
        self.alpha.and_then(|a| a.get(i).copied()).unwrap_or(1.0)
    }
}

/// 循环动效的时刻与查找表。
#[derive(Debug, Clone, Copy)]
pub struct Loops<'a> {
    /// 循环时间（毫秒，`vizcomp::anim_clock::loop_ms`）：所有图共用原点，相位一致。
    pub t_ms: f32,
    /// 按边 / 节点下标查流动与循环动效。
    pub index: &'a LoopIndex,
}

/// 按 Role 下标查边流动与节点循环动效（由几何的 `flows` / `pulses` 建一次，几何不变时复用）。
///
/// 示例：`flows [(2, f)]`、`pulses [(0, p)]` -> `flow(2) == Some(f)`、`pulses(0) == [p]`、`flow(0) == None`。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoopIndex {
    /// 按边下标的流动。
    flows: Vec<Option<Flow>>,
    /// 按节点下标在 `list` 里的区间。
    ranges: Vec<Range<u32>>,
    /// 按节点下标排好的循环动效。
    list: Vec<Pulse>,
    /// 涟漪外扩 / 光晕的最大格数（裁剪视口外的节点时留的余量）。
    reach: f32,
}

impl LoopIndex {
    /// 从几何建表（字符格几何：长度、速度已是格）。
    ///
    /// 示例：`LoopIndex::of(&geom).is_empty()` -> 几何没有 flows / pulses 时 `true`。
    pub fn of(geom: &Geometry) -> LoopIndex {
        let mut flows = Vec::new();
        for &(i, f) in &geom.flows {
            if flows.len() <= i {
                flows.resize(i + 1, None);
            }
            flows[i] = Some(f);
        }
        let mut sorted: Vec<(usize, Pulse)> = geom.pulses.clone();
        sorted.sort_by_key(|(i, _)| *i);
        let n = sorted.last().map_or(0, |(i, _)| i + 1);
        let mut ranges = vec![0..0; n];
        let mut reach: f32 = 0.0;
        for (k, (i, p)) in sorted.iter().enumerate() {
            let k = k as u32;
            let r = &mut ranges[*i];
            if r.start == r.end {
                *r = k..k + 1;
            } else {
                r.end = k + 1;
            }
            reach = reach.max(match *p {
                Pulse::Breathe { .. } => 0.0,
                // 环外扩 `round(spread)` 列（至少 1）。
                Pulse::Ripple { spread, .. } => spread.ceil().max(1.0),
            });
        }
        LoopIndex {
            flows,
            ranges,
            list: sorted.into_iter().map(|(_, p)| p).collect(),
            reach,
        }
    }

    /// 第 `edge` 条边的流动。示例：没有 -> `None`。
    pub fn flow(&self, edge: usize) -> Option<Flow> {
        self.flows.get(edge).copied().flatten()
    }

    /// 第 `node` 个节点的循环动效。示例：没有 -> 空切片。
    pub fn pulses(&self, node: usize) -> &[Pulse] {
        match self.ranges.get(node) {
            Some(r) => &self.list[r.start as usize..r.end as usize],
            None => &[],
        }
    }

    /// 是否既没有流动也没有循环动效（没有就不必按循环出帧）。
    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && self.flows.iter().all(Option::is_none)
    }

    /// 节点外最远画到几格（涟漪的外扩距离；裁剪视口外节点时的余量）。示例：涟漪 `spread 3` -> `3.0`。
    pub fn reach(&self) -> f32 {
        self.reach
    }
}

#[cfg(test)]
#[path = "fx_test.rs"]
mod tests;
