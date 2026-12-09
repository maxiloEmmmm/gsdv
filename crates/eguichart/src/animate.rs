//! G2 动画（`src/animation`）的像素版：enter（fadeIn / scaleInX / scaleInY / growInX / growInY / zoomIn /
//! waveIn / pathIn）、update（morphing：同 key 图元从画面上此刻的样子过渡到新几何；形状或点数不同时
//! 两边轮廓按周长重采样后插值；一对多 / 多对一按 key / groupKey 配对）、exit（fadeOut / scaleOutX /
//! scaleOutY / zoomOut，或任何 enter 类型倒放）。
//!
//! 做法（`docs/eguichart-gpu-design.md` §3.5、§2.16）：动画开始时在后台把一段动画编译成 [`AnimIr`]——
//! 每个图元（`SceneIr` 里按动画标签分组的图元）一对"起点 / 终点"图元 + 一个槽（延迟、时长、缓动、
//! 透明度区间、裁剪类效果）。之后每一帧只按时间插值：
//!
//! - GPU 路径：from / to 实例 buffer + 缓动 LUT 常驻显存，UI 线程每帧只写时间（`gpu::anim`）；
//! - CPU 路径（没有 GPU 时的后备，也是 GPU 对照的参照）：[`AnimIr::frame`] 逐图元插值后细分，不重新布局、
//!   不克隆图元列表。
//!
//! 时间参数与 termchart 相同（[`termchart::animate::timing`]：图元通道 > mark 的 `animate.<阶段>` >
//! `animate`，默认缓动 `cubicInOut`）；离散轴的刻度标签跟着类别移动、连续轴不动（`interpolate_axes`）；
//! 打断（新数据在过渡中到达）时从画面上此刻的样子出发（`snapshot` / `rebase`：直角坐标在屏幕空间插值）。

use crate::canvas::LineStyle;
use crate::plan::Plan;
use crate::scene::{Marker, Prim, SceneIr, Sector};
use egui::{Color32, Pos2, Rect, Shape, Vec2, pos2};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use termchart::animate::{Phase, timing};
use termchart::model::{Element, Prepared};
use termchart::opts::Opt;

/// 动画标签（[`crate::scene::Sink::set_tag`]）：图元属于哪个图元 / 列式项 / 坐标轴。
pub mod tag {
    /// 列式项（高位）。
    pub const COLUMN: u32 = 0x8000_0000;
    /// 列式 mark 的像素场（低 24 位）。
    pub const COLUMN_FIELD: u32 = 0x00FF_FFFF;
    /// 离散坐标轴（高位 + 视图下标）。
    pub const AXIS: u32 = 0xF000_0000;

    /// 第 `i` 个图元。
    pub fn element(i: usize) -> u32 {
        (i as u32).saturating_add(1).min(COLUMN - 1)
    }

    /// 第 `ci` 个列式 mark（项下标放在低 24 位）。
    pub fn column(ci: usize) -> u32 {
        COLUMN | (((ci as u32).min(0x2F)) << 24)
    }

    /// 第 `vi` 个视图的第 `ci` 个组件（离散坐标轴）。
    pub fn axis(vi: usize, ci: usize) -> u32 {
        AXIS | ((ci as u32 & 0xFFFF) << 12) | (vi as u32 & 0xFFF)
    }

    /// 坐标轴标签所在的视图。
    pub fn axis_view(t: u32) -> usize {
        (t & 0xFFF) as usize
    }
}

/// CSS `cubic-bezier` 缓动。
fn cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64, t: f64) -> f64 {
    let bx = |s: f64| 3.0 * (1.0 - s).powi(2) * s * x1 + 3.0 * (1.0 - s) * s * s * x2 + s.powi(3);
    let by = |s: f64| 3.0 * (1.0 - s).powi(2) * s * y1 + 3.0 * (1.0 - s) * s * s * y2 + s.powi(3);
    let (mut lo, mut hi) = (0.0, 1.0);
    let mut s = t;
    for _ in 0..30 {
        let x = bx(s);
        if (x - t).abs() < 1e-6 {
            break;
        }
        if x < t {
            lo = s;
        } else {
            hi = s;
        }
        s = (lo + hi) / 2.0;
    }
    by(s)
}

/// 缓动函数（G2 / CSS 名字与 d3 名字）。
pub fn ease(name: &str, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match name {
        "ease" => cubic_bezier(0.25, 0.1, 0.25, 1.0, t),
        "ease-in" | "easeIn" => cubic_bezier(0.42, 0.0, 1.0, 1.0, t),
        "ease-out" | "easeOut" => cubic_bezier(0.0, 0.0, 0.58, 1.0, t),
        "ease-in-out" | "easeInOut" => cubic_bezier(0.42, 0.0, 0.58, 1.0, t),
        "linear" => t,
        other => termchart::animate::ease(other, t),
    }
}

/// 缓动 LUT 的采样数（GPU 与 CPU 路径都查同一张表，两边进度逐位相同）。
pub const LUT_SIZE: usize = 256;

/// 一条缓动曲线采样成 [`LUT_SIZE`] 项。
pub fn lut(name: &str) -> Vec<f32> {
    (0..LUT_SIZE)
        .map(|i| ease(name, i as f64 / (LUT_SIZE - 1) as f64) as f32)
        .collect()
}

/// 查表（线性插值；与 `anim_mix.wgsl` 的 `ease_at` 相同）。
pub fn lut_at(table: &[f32], raw: f32) -> f32 {
    let x = raw.clamp(0.0, 1.0) * (LUT_SIZE - 1) as f32;
    let i = (x.floor() as usize).min(LUT_SIZE - 2);
    let f = x - i as f32;
    table[i] + (table[i + 1] - table[i]) * f
}

/// 裁剪类效果。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum FxKind {
    /// 无。
    #[default]
    None = 0,
    /// 从左向右露出（growInX）：保留 `x ≤ lo + (hi - lo) · frac`。
    RevealX = 1,
    /// 从下向上露出（growInY）：保留 `y ≥ hi - (hi - lo) · frac`。
    RevealY = 2,
    /// 沿路径画出（pathIn）：保留路径长度 `s ≤ frac · total`。
    Path = 3,
}

/// 一个动画槽：一个图元（或交叉淡化的一半）的时间与效果参数。
#[derive(Clone, Debug)]
pub struct Slot {
    /// 延迟（毫秒）。
    pub delay: f32,
    /// 时长（毫秒）。
    pub duration: f32,
    /// 缓动（[`AnimIr::easings`] 的下标）。
    pub easing: u32,
    /// 裁剪类效果。
    pub fx: FxKind,
    /// 透明度乘数：起点、终点。
    pub alpha: [f32; 2],
    /// 裁剪效果的进度：起点、终点（enter 0 → 1，exit 1 → 0；打断时从此刻的进度接着走）。
    pub frac: [f32; 2],
    /// 露出：包围盒在该方向上的范围；路径：`lo` 不用、`hi` 是路径总长。
    pub lo: f32,
    /// 见 `lo`。
    pub hi: f32,
    /// 面积的 pathIn：上边线的（x，累计长度）表（x 递增），网格顶点 / 裁剪按它把 x 换成长度。
    pub path_x: Option<Arc<[[f32; 2]]>>,
}

impl Slot {
    fn new(delay: f32, duration: f32, easing: u32) -> Slot {
        Slot {
            delay,
            duration,
            easing,
            fx: FxKind::None,
            alpha: [1.0; 2],
            frac: [1.0; 2],
            lo: 0.0,
            hi: 0.0,
            path_x: None,
        }
    }

    /// 动画开始后 `ms` 毫秒时的原始进度（0..=1，缓动之前）。
    pub fn raw(&self, ms: f32) -> f32 {
        if self.duration <= 0.0 {
            return if ms >= self.delay { 1.0 } else { 0.0 };
        }
        ((ms - self.delay) / self.duration).clamp(0.0, 1.0)
    }

    /// 面积 pathIn：x 处的累计长度。
    pub fn s_at_x(&self, x: f32) -> f32 {
        let Some(t) = &self.path_x else { return 0.0 };
        interp_table(t, x, 0, 1)
    }

    /// 面积 pathIn：累计长度 `s` 处的 x。
    pub fn x_at_s(&self, s: f32) -> f32 {
        let Some(t) = &self.path_x else { return 0.0 };
        interp_table(t, s, 1, 0)
    }
}

fn interp_table(t: &[[f32; 2]], v: f32, a: usize, b: usize) -> f32 {
    if t.is_empty() {
        return 0.0;
    }
    let i = t.partition_point(|p| p[a] < v);
    if i == 0 {
        return t[0][b];
    }
    if i >= t.len() {
        return t[t.len() - 1][b];
    }
    let (p, q) = (t[i - 1], t[i]);
    let d = q[a] - p[a];
    let f = if d.abs() < 1e-9 { 1.0 } else { (v - p[a]) / d };
    p[b] + (q[b] - p[b]) * f
}

/// 第 `k` 个图元（文字）记录时的水平锚点比例（没有记录时按左对齐）。
fn text_anchor(ir: &SceneIr, k: usize) -> f32 {
    ir.text_anchors
        .binary_search_by_key(&(k as u32), |a| a.0)
        .map_or(0.0, |i| ir.text_anchors[i].1)
}

/// 不动画的槽号。
pub const STATIC: u32 = u32::MAX;

/// 动画中的一个图元：终点（`to`）与可选的起点（`from`，与 `to` 同类、同点数；没有时只有效果在变）。
#[derive(Clone, Debug)]
pub struct AnimItem {
    /// 裁剪区域。
    pub clip: Rect,
    /// 记录时的整体不透明度。
    pub alpha: f32,
    /// 终点。
    pub to: Prim,
    /// 起点。
    pub from: Option<Prim>,
    /// 槽号（[`STATIC`] = 不动画）。
    pub slot: u32,
    /// pathIn：这个图元在所属图元路径上的起始长度。
    pub s0: f32,
    /// 终点图元的标签（[`tag`]；交互状态按它找图元，P7）。退场的图元为 0（没有状态）。
    pub tag: u32,
    /// 数值标签的过渡文字（后台预排好的各步 galley；没有时文字直接是新值）。
    pub tween: Option<Arc<Tween>>,
}

/// 数值标签的过渡文字（termchart `tween_text`）：后台预排好全部要显示的文字的 galley，
/// 每帧按进度取一个（UI 线程只换 `Arc<Galley>`、按锚点修正位置）。
#[derive(Clone, Debug)]
pub struct Tween {
    /// 起点 / 终点的数值。
    pub values: [f64; 2],
    /// 按数值取：`10^小数位`（`steps[k]` 是数值 `(lo + k) / scale` 的文字）；`None` = 按进度取
    /// （`steps[k]` 是进度 `k / steps.len()` 的文字，数值跨度太大时）。
    pub scale: Option<f64>,
    /// 按数值取时第一个 galley 的数值 × `scale`。
    pub lo: i64,
    /// 预排好的 galley。
    pub steps: Vec<Arc<egui::Galley>>,
    /// 水平锚点比例（文字宽度变化时保持锚点）。
    pub anchor_x: f32,
    /// 起点 / 终点 galley 的宽度。
    pub widths: [f32; 2],
}

/// 按数值预排的上限（超过时按进度预排 [`TWEEN_TIME_STEPS`] 步）。
const TWEEN_MAX_VALUES: i64 = 256;
/// 按进度预排的步数。
const TWEEN_TIME_STEPS: usize = 64;
/// 一段动画预排 galley 的总数上限（后台排版时间约 1～2 µs / 个）。
const TWEEN_BUDGET: usize = 50_000;

impl Tween {
    /// 预排：两段文字只差一个数字时返回各步的 galley（字号、字族取终点 galley 的格式）。
    pub fn build(
        from: &egui::epaint::TextShape,
        to: &egui::epaint::TextShape,
        anchor_x: f32,
        fonts: &dyn crate::text::Fonts,
        budget: &mut usize,
    ) -> Option<Tween> {
        let (ta, tb) = (from.galley.text(), to.galley.text());
        termchart::animate::tween_text(ta, tb, 0.5)?;
        let (prefix, a, suffix, d0) = termchart::animate::split_number(ta)?;
        let (_, b, _, d1) = termchart::animate::split_number(tb)?;
        let digits = d0.max(d1);
        let fmt = &to.galley.job.sections.first()?.format;
        let size = fmt.font_id.size;
        let bold = fmt.font_id.family == egui::FontFamily::Name(crate::text::BOLD_FAMILY.into());
        let lay = |v: f64| {
            let text = format!("{prefix}{v:.digits$}{suffix}");
            fonts.galley(&text, size, bold, Color32::PLACEHOLDER)
        };
        let scale = 10f64.powi(digits as i32);
        let (lo, hi) = (
            (a.min(b) * scale).round() as i64,
            (a.max(b) * scale).round() as i64,
        );
        let need = if hi - lo < TWEEN_MAX_VALUES {
            (hi - lo + 1) as usize
        } else {
            TWEEN_TIME_STEPS
        };
        // 整段动画预排的 galley 总数有上限（上万个标签的大图：超出的标签直接显示新值）。
        *budget = budget.checked_sub(need)?;
        let (scale, lo, steps) = if hi - lo < TWEEN_MAX_VALUES {
            (
                Some(scale),
                lo,
                (lo..=hi).map(|k| lay(k as f64 / scale)).collect(),
            )
        } else {
            let n = TWEEN_TIME_STEPS;
            let steps = (0..n)
                .map(|i| lay(a + (b - a) * (i as f64 / n as f64)))
                .collect();
            (None, 0, steps)
        };
        Some(Tween {
            values: [a, b],
            scale,
            lo,
            steps,
            anchor_x,
            widths: [from.galley.rect.width(), to.galley.rect.width()],
        })
    }

    /// 第 `i` 个预排 galley 被 [`Self::apply`] 选中的缓动进度区间 [lo, hi)（GPU 字形段的可见窗口，§2.25）；
    /// 不会被选中时 `None`。区间之外用 ±1e9 表示无界，上界不超过 1（进度 ≥ 1 显示终点文字）。
    /// 选取是进度的单调函数：按数值取时边界在数值 × `scale` 跨过 `lo + k − 0.5` 处，按进度取时在 `k / n` 处。
    /// 例：数值 0 → 2（`scale` 1、`lo` 0，三个 galley）、线性进度：`window(0)` → [−1e9, 0.25)，
    /// `window(1)` → [0.25, 0.75)，`window(2)` → [0.75, 1)。
    pub fn window(&self, i: usize) -> Option<[f32; 2]> {
        const INF: f64 = 1e9;
        let n = self.steps.len();
        if i >= n {
            return None;
        }
        let [a, b] = self.values;
        let (lo, hi) = match self.scale {
            Some(scale) => {
                if b == a {
                    let k = ((a * scale).round() as i64 - self.lo).clamp(0, n as i64 - 1);
                    if k as usize != i {
                        return None;
                    }
                    (-INF, INF)
                } else {
                    // 第 k 个边界（galley k − 1 与 k 之间）处的进度。
                    let edge = |k: usize| ((self.lo as f64 + k as f64 - 0.5) / scale - a) / (b - a);
                    let below = if i == 0 { None } else { Some(edge(i)) };
                    let above = if i + 1 >= n { None } else { Some(edge(i + 1)) };
                    if b > a {
                        (below.unwrap_or(-INF), above.unwrap_or(INF))
                    } else {
                        (above.unwrap_or(-INF), below.unwrap_or(INF))
                    }
                }
            }
            None => {
                let lo = if i == 0 { -INF } else { i as f64 / n as f64 };
                (lo, (i + 1) as f64 / n as f64)
            }
        };
        let hi = hi.min(1.0);
        (lo < hi).then_some([lo as f32, hi as f32])
    }

    /// 进度 `t`（缓动后）时的文字：换 galley，按锚点修正 `ts.pos`（`ts.pos` 已是插值后的左上角）。
    pub fn apply(&self, t: f32, ts: &mut egui::epaint::TextShape) {
        if t >= 1.0 {
            return;
        }
        let t = t.max(0.0);
        let i = match self.scale {
            Some(scale) => {
                let v = self.values[0] + (self.values[1] - self.values[0]) * f64::from(t);
                ((v * scale).round() as i64 - self.lo).max(0) as usize
            }
            None => (t * self.steps.len() as f32) as usize,
        };
        let Some(g) = self.steps.get(i.min(self.steps.len().saturating_sub(1))) else {
            return;
        };
        // 插值后的左上角对应宽度 lerp(w0, w1)；换成这一步的宽度后锚点不变。
        let dw = g.rect.width() - lerp(self.widths[0], self.widths[1], t);
        let (sin, cos) = ts.angle.sin_cos();
        let d = -self.anchor_x * dw;
        ts.pos += Vec2::new(d * cos, d * sin);
        ts.galley = g.clone();
    }
}

/// 配对用的 key。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum AnimKey {
    /// 图元（`Element::key`）。
    El(Arc<str>),
    /// 列式项（视图、mark、数据行）。
    Row(u32, u32, u32),
    /// 离散坐标轴（视图）。
    Axis(u32),
}

/// key 表用的快速哈希（FNV-1a 的 64 位版；key 是图元 key 字符串或几个整数，不需要抗碰撞攻击）。
#[derive(Default, Clone, Copy)]
pub struct KeyHasher(u64);

impl std::hash::Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 {
            0xcbf2_9ce4_8422_2325
        } else {
            self.0
        };
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        self.0 = h;
    }
    fn write_u32(&mut self, v: u32) {
        self.0 = (self.0 ^ u64::from(v))
            .wrapping_add(0x9e37_79b9_7f4a_7c15)
            .wrapping_mul(0xbf58_476d_1ce4_e5b9);
        self.0 ^= self.0 >> 31;
    }
    fn write_usize(&mut self, v: usize) {
        self.write_u32(v as u32);
        self.write_u32((v as u64 >> 32) as u32);
    }
}

type KeyBuild = std::hash::BuildHasherDefault<KeyHasher>;
/// AnimKey → 值。
pub type KeyMap<V> = HashMap<AnimKey, V, KeyBuild>;
/// AnimKey 集合。
pub type KeySet = std::collections::HashSet<AnimKey, KeyBuild>;

/// 一张静止场景的动画来源：带标签的 IR、布局与 prepare 结果（下一段动画的起点从这里取）。
pub struct AnimSource {
    /// 布局。
    pub plan: Arc<Plan>,
    /// prepare 结果（split / merge 按 key / groupKey 配对）。
    pub prepared: Option<Arc<Prepared>>,
    /// 带标签的图元。
    pub ir: Arc<SceneIr>,
    /// 每个图元记录时的（裁剪，不透明度）。
    ctx: Vec<(Rect, f32)>,
    /// 非零标签的（标签，图元下标），按标签排序。
    order: Vec<(u32, u32)>,
}

impl std::fmt::Debug for AnimSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnimSource")
            .field("prims", &self.ir.prims.len())
            .finish()
    }
}

impl AnimSource {
    /// 由带标签的 IR 建（后台）。
    pub fn new(plan: Arc<Plan>, prepared: Option<Arc<Prepared>>, ir: Arc<SceneIr>) -> AnimSource {
        let mut ctx = Vec::with_capacity(ir.prims.len());
        let (mut clip, mut alpha) = (ir.base_clip, 1.0);
        let mut order = Vec::new();
        for (i, p) in ir.prims.iter().enumerate() {
            match p {
                Prim::Clip(r) => clip = *r,
                Prim::Alpha(a) => alpha = *a,
                _ => {}
            }
            ctx.push((clip, alpha));
            let t = ir.tags.get(i).copied().unwrap_or(0);
            if t != 0 && !matches!(p, Prim::Clip(_) | Prim::Alpha(_) | Prim::EndEffect) {
                order.push((t, i as u32));
            }
        }
        order.sort_unstable();
        AnimSource {
            plan,
            prepared,
            ir,
            ctx,
            order,
        }
    }

    /// 某个标签的图元下标（绘制顺序）。
    fn prims_of(&self, tag: u32) -> &[(u32, u32)] {
        let a = self.order.partition_point(|p| p.0 < tag);
        let b = self.order.partition_point(|p| p.0 <= tag);
        &self.order[a..b]
    }

    /// 标签 → key。
    fn key_of(&self, tag: u32) -> Option<AnimKey> {
        key_of(&self.plan, tag)
    }

    /// 全部 key → 标签。
    fn keys(&self) -> KeyMap<u32> {
        let mut m = KeyMap::default();
        for (i, e) in self.plan.elements.iter().enumerate() {
            m.insert(AnimKey::El(e.key.clone()), tag::element(i));
        }
        for (ci, cm) in self.plan.columns.iter().enumerate() {
            if ci > 0x2F {
                break;
            }
            // 像素场（密度）：整个 mark 一个 key（见 `key_of`）。
            m.insert(
                AnimKey::Row(cm.view as u32, cm.mark as u32, u32::MAX),
                tag::column(ci) | tag::COLUMN_FIELD,
            );
            for (i, &row) in cm.cols.rows.iter().enumerate() {
                m.insert(
                    AnimKey::Row(cm.view as u32, cm.mark as u32, row),
                    tag::column(ci) | i as u32,
                );
            }
        }
        for (vi, v) in self.plan.views.iter().enumerate() {
            for ci in 0..v.comps.len() {
                let t = tag::axis(vi, ci);
                m.insert(AnimKey::Axis(t & 0x0FFF_FFFF), t);
            }
        }
        m
    }

    /// 某个 key 此刻（静止）的样子。
    fn visual(&self, tag: u32) -> Vec<Vis> {
        self.prims_of(tag)
            .iter()
            .filter_map(|&(_, i)| {
                let p = &self.ir.prims[i as usize];
                if matches!(p, Prim::Effect(_)) {
                    return None;
                }
                let (clip, alpha) = self.ctx[i as usize];
                Some(Vis {
                    clip,
                    alpha,
                    prim: p.clone(),
                    fx: FxKind::None,
                    frac: 1.0,
                    slot: None,
                })
            })
            .collect()
    }
}

fn key_of(plan: &Plan, t: u32) -> Option<AnimKey> {
    if t == 0 {
        return None;
    }
    if t >= tag::AXIS {
        return Some(AnimKey::Axis(t & 0x0FFF_FFFF));
    }
    if t >= tag::COLUMN {
        let ci = ((t >> 24) & 0x3F) as usize;
        let i = (t & 0x00FF_FFFF) as usize;
        let cm = plan.columns.get(ci)?;
        if t & tag::COLUMN_FIELD == tag::COLUMN_FIELD {
            // 列式 mark 的像素场（密度）：换数据时新旧两个场交叉淡化。
            return Some(AnimKey::Row(cm.view as u32, cm.mark as u32, u32::MAX));
        }
        let row = *cm.cols.rows.get(i)?;
        return Some(AnimKey::Row(cm.view as u32, cm.mark as u32, row));
    }
    let e = plan.elements.get(t as usize - 1)?;
    Some(AnimKey::El(e.key.clone()))
}

/// 某个 key 在画面上此刻的样子（一个图元）。
#[derive(Clone, Debug)]
struct Vis {
    clip: Rect,
    alpha: f32,
    prim: Prim,
    fx: FxKind,
    frac: f32,
    /// 打断时原槽的裁剪参数（lo、hi、path_x）。
    slot: Option<Slot>,
}

/// 编译好的一段动画（后台建；CPU 路径每帧 [`AnimIr::frame`]，GPU 路径上传成 from / to 实例）。
#[derive(Clone, Debug)]
pub struct AnimIr {
    /// 记录开始时的裁剪区域。
    pub base_clip: Rect,
    /// 图元（绘制顺序）。
    pub items: Vec<AnimItem>,
    /// 槽。
    pub slots: Vec<Slot>,
    /// 缓动 LUT（每条 [`LUT_SIZE`] 项）。
    pub easings: Vec<Vec<f32>>,
    /// 整段时长（毫秒）。
    pub end_ms: f32,
    /// 终点场景的点标记相对颜料（[`SceneIr::marker_paints`]；插值后的标记取终点的编号）。
    pub marker_paints: Vec<Arc<crate::fill::GpuFill>>,
    /// key → 图元下标（下一次打断时取此刻的样子）。
    by_key: KeyMap<Vec<u32>>,
}

/// 开始一段动画所需的输入（UI 线程取，克隆便宜，交给后台构建）。
#[derive(Clone, Debug)]
pub struct AnimInput {
    /// 上一张静止场景（update 的起点、exit 的图元）；enter 时为 `None`。
    pub prev: Option<Arc<AnimSource>>,
    /// 正在播放、将被打断的动画与此刻（冻结时刻）的毫秒数。
    pub running: Option<(Arc<AnimIr>, f32)>,
    /// 播放 enter（第一次显示）。
    pub enter: bool,
    /// 没有指定时长的图元用的时长（毫秒，G2 主题 300）。
    pub base_ms: f32,
}

/// 一段正在播放的动画。
#[derive(Clone, Debug)]
pub struct Playing {
    /// 编译好的动画。
    pub ir: Arc<AnimIr>,
    /// 开始时刻。
    pub start: Instant,
}

impl Playing {
    /// 某一刻的毫秒数。
    pub fn ms(&self, now: Instant) -> f32 {
        (now.saturating_duration_since(self.start).as_secs_f64() * 1e3) as f32
    }

    /// 是否已经播完。
    pub fn done(&self, now: Instant) -> bool {
        self.ms(now) >= self.ir.end_ms
    }
}

/// 打断后等新动画的最长时间（之后旧动画照常走完）。
pub const FREEZE_LIMIT: Duration = Duration::from_secs(1);

/// 动画状态（`Chart` 持有）。
pub struct Anim {
    /// 默认时长（G2 主题 300ms）。
    pub default_duration: Duration,
    /// 正在播放的动画。
    pub playing: Option<Playing>,
    /// 打断：新动画在后台构建期间，旧动画停在这一刻（新动画从这一刻的样子出发，画面连续）。
    pub freeze: Option<Instant>,
    /// 测试 / 截图：把动画时钟钉在这个毫秒数（`None` 按真实时间）。
    pub pin: Option<f32>,
    /// 时钟放慢的倍数（截图看中间帧用：环境变量 `EGUICHART_ANIM_SLOW`，默认 1）。
    pub slow: f32,
}

/// `EGUICHART_ANIM_SLOW`（调试、截图：动画放慢的倍数）。
fn slow_from_env() -> f32 {
    static SLOW: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *SLOW.get_or_init(|| {
        std::env::var("EGUICHART_ANIM_SLOW")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| *v > 0.0)
            .unwrap_or(1.0)
    })
}

impl Default for Anim {
    fn default() -> Self {
        Anim {
            default_duration: Duration::from_millis(300),
            playing: None,
            freeze: None,
            pin: None,
            slow: slow_from_env(),
        }
    }
}

impl Anim {
    /// 下一帧时间：动画进行中时是"立即"（`now`）；实际节奏由宿主的帧上限决定。
    pub fn next_frame(&self, now: Instant) -> Option<Instant> {
        self.playing.as_ref()?;
        (self.ms(now).is_some() || self.frozen(now).is_some()).then_some(now)
    }

    /// 冻结时刻（超过 [`FREEZE_LIMIT`] 还没等到新动画就当作解冻：后台任务丢了也不会一直停着、一直重画）。
    fn frozen(&self, now: Instant) -> Option<Instant> {
        self.freeze
            .filter(|f| now.saturating_duration_since(*f) < FREEZE_LIMIT)
    }

    /// 此刻播放到的毫秒数（冻结时停在冻结时刻）；没有动画或已播完时为 `None`。钉住的顺序：本图的
    /// [`Anim::pin`]（毫秒）→ 进程级进度钉（`vizcomp::anim_clock::pin_progress`，按总时长换算）→ 真实时间。
    ///
    /// 示例：总时长 2500 ms、进程级钉在 0.5 -> `Some(1250.0)`；钉在 1.0 -> `None`（已播完）。
    pub fn ms(&self, now: Instant) -> Option<f32> {
        let p = self.playing.as_ref()?;
        let at = self.frozen(now).map_or(now, |f| f.min(now));
        let ms = self
            .pin
            .or_else(|| vizcomp::anim_clock::pinned_progress().map(|k| k * p.ir.end_ms))
            .unwrap_or_else(|| p.ms(at) / self.slow);
        (ms < p.ir.end_ms).then_some(ms)
    }

    /// 后台要构建下一段动画时取输入：`prev` 是当前静止场景的来源；正在播放的动画在此刻冻结。
    pub fn input(&mut self, prev: Option<Arc<AnimSource>>, enter: bool, now: Instant) -> AnimInput {
        let running = self.ms(now).and_then(|ms| {
            let p = self.playing.as_ref()?;
            self.freeze = Some(now.min(self.freeze.unwrap_or(now)));
            Some((p.ir.clone(), ms))
        });
        AnimInput {
            prev,
            running,
            enter,
            base_ms: self.default_duration.as_secs_f64() as f32 * 1e3,
        }
    }

    /// 开始播放（场景换入时；`ir` 为 `None` 时停止）。
    pub fn start(&mut self, ir: Option<Arc<AnimIr>>, now: Instant) {
        self.freeze = None;
        self.playing = ir
            .filter(|ir| ir.end_ms > 0.0)
            .map(|ir| Playing { ir, start: now });
    }

    /// 后台构建失败或被丢弃：解除冻结。
    pub fn thaw(&mut self) {
        self.freeze = None;
    }

    /// 停止。
    pub fn stop(&mut self) {
        self.playing = None;
        self.freeze = None;
    }
}

/// mark 的默认 enter 动画（G2 各 shape 的 `defaultEnterAnimation`）。
fn default_enter(kind: &str, plan: &Plan, view: usize) -> &'static str {
    let k = plan.views[view].kind;
    match kind {
        "interval" if k.theta || (k.polar && !k.radial) => "waveIn",
        "interval" | "rect" | "cell" | "box" | "boxplot" => {
            if k.transposed {
                "scaleInX"
            } else {
                "scaleInY"
            }
        }
        "line" | "link" | "lineX" | "lineY" | "trail" | "connector" | "area" => "pathIn",
        _ => "fadeIn",
    }
}

/// exit 类型对应的 enter 效果（倒着播放）。
fn exit_as_enter(kind: &str) -> &str {
    match kind {
        "fadeOut" => "fadeIn",
        "scaleOutX" => "scaleInX",
        "scaleOutY" => "scaleInY",
        "zoomOut" => "zoomIn",
        other => other,
    }
}

/// 按 G2 的 enter 效果，从终点图元算出起点（或效果）。
enum Effect {
    /// 透明度从 0 到 1。
    Fade,
    /// 屏幕空间的仿射压缩：`p' = origin + (p - origin) · scale`（标记半径乘 `radius`）。
    Affine {
        origin: Pos2,
        scale: Vec2,
        radius: f32,
    },
    /// 扇形按角度扫开（终止角从起始角出发）。
    Sweep,
    /// 扇形按半径长出（外半径从内半径出发）。
    Grow,
    /// 扇形在归一化空间绕中心缩放。
    SectorZoom,
    /// 裁剪式展开。
    Reveal(FxKind, f32, f32),
    /// 沿路径画出。
    Path,
}

fn bbox_of(points: &[(f64, f64)]) -> Option<Rect> {
    let mut r = Rect::NOTHING;
    for &(x, y) in points {
        if x.is_finite() && y.is_finite() {
            r.extend_with(pos2(x as f32, y as f32));
        }
    }
    (r.min.x <= r.max.x).then_some(r)
}

fn is_path(kind: &str, el: &Element) -> bool {
    matches!(
        kind,
        "line" | "link" | "lineX" | "lineY" | "trail" | "line3D" | "connector" | "vector"
    ) || (!el.series.is_empty() && kind != "area")
}

/// 一个图元的 enter 效果（`kind` 是 G2 类型名）。
fn effect_of(kind: &str, el: &Element, mark: &str, plan: &Plan) -> Option<Effect> {
    let view = plan.views.get(el.view)?;
    let ck = view.kind;
    let bar = el.points.len() >= 4 && mark != "area" && !is_path(mark, el);
    let bb = bbox_of(&el.points);
    let base = || {
        let a = el.points.get(2)?;
        let b = el.points.get(3)?;
        Some(pos2(((a.0 + b.0) / 2.0) as f32, ((a.1 + b.1) / 2.0) as f32))
    };
    let single = el.points.len() == 1;
    Some(match kind {
        "none" => return None,
        "fadeIn" => Effect::Fade,
        "scaleInY" | "scaleInX" | "growInY" | "growInX" | "waveIn" if bar && ck.polar => {
            // 极坐标的柱：theta（饼）与 waveIn 按角度扫开，其余按半径长出。
            if ck.theta || kind == "waveIn" || ck.transposed {
                Effect::Sweep
            } else {
                Effect::Grow
            }
        }
        "scaleInY" | "scaleInX" | "growInY" | "growInX" if bar => {
            // 柱：值端从基线（点 2、3）长出来。
            let b = base()?;
            if ck.transposed {
                Effect::Affine {
                    origin: b,
                    scale: Vec2::new(0.0, 1.0),
                    radius: 1.0,
                }
            } else {
                Effect::Affine {
                    origin: b,
                    scale: Vec2::new(1.0, 0.0),
                    radius: 1.0,
                }
            }
        }
        "growInX" | "growInY" if !ck.polar => {
            let bb = bb?;
            if single {
                Effect::Fade
            } else if kind == "growInX" {
                Effect::Reveal(FxKind::RevealX, bb.min.x, bb.max.x)
            } else {
                Effect::Reveal(FxKind::RevealY, bb.min.y, bb.max.y)
            }
        }
        "scaleInX" | "scaleInY" | "waveIn" if !ck.polar => {
            let bb = bb?;
            let horizontal = (kind != "scaleInY") != ck.transposed;
            if single {
                Effect::Affine {
                    origin: bb.min,
                    scale: Vec2::splat(1.0),
                    radius: 0.0,
                }
            } else if horizontal {
                Effect::Affine {
                    origin: pos2(bb.min.x, bb.max.y),
                    scale: Vec2::new(0.0, 1.0),
                    radius: 1.0,
                }
            } else {
                Effect::Affine {
                    origin: pos2(bb.min.x, bb.max.y),
                    scale: Vec2::new(1.0, 0.0),
                    radius: 1.0,
                }
            }
        }
        "zoomIn" | "scaleIn" if bar && ck.polar => Effect::SectorZoom,
        "zoomIn" | "scaleIn" => {
            let n = el.points.iter().filter(|p| p.0.is_finite()).count().max(1) as f64;
            let c = el
                .points
                .iter()
                .filter(|p| p.0.is_finite() && p.1.is_finite())
                .fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
            Effect::Affine {
                origin: pos2((c.0 / n) as f32, (c.1 / n) as f32),
                scale: Vec2::ZERO,
                radius: 0.0,
            }
        }
        "pathIn" if is_path(mark, el) || mark == "area" => Effect::Path,
        _ => Effect::Fade,
    })
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_pos(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    pos2(lerp(a.x, b.x, t), lerp(a.y, b.y, t))
}

/// 预乘颜色逐字节插值（GPU `anim_mix.wgsl` 相同）。
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let (a, b) = (a.to_array(), b.to_array());
    let c = |i: usize| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8;
    Color32::from_rgba_premultiplied(c(0), c(1), c(2), c(3))
}

fn lerp_opt_color(a: Option<Color32>, b: Option<Color32>, t: f32) -> Option<Color32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(lerp_color(a, b, t)),
        (None, Some(b)) => Some(lerp_color(Color32::TRANSPARENT, b, t)),
        (Some(a), None) => Some(lerp_color(a, Color32::TRANSPARENT, t)),
        (None, None) => None,
    }
}

fn lerp_stroke(
    a: Option<(f32, Color32)>,
    b: Option<(f32, Color32)>,
    t: f32,
) -> Option<(f32, Color32)> {
    match (a, b) {
        (Some(a), Some(b)) => Some((lerp(a.0, b.0, t), lerp_color(a.1, b.1, t))),
        (None, Some(b)) => Some((b.0, lerp_color(Color32::TRANSPARENT, b.1, t))),
        (Some(a), None) => Some((a.0, lerp_color(a.1, Color32::TRANSPARENT, t))),
        (None, None) => None,
    }
}

/// 扇形的 CPU 多边形（外弧 → 内弧；内半径为 0 时经过圆心）。
pub fn sector_polygon(s: &Sector) -> Vec<Pos2> {
    let span = (s.a1 - s.a0).clamp(0.0, std::f32::consts::TAU);
    let n = ((span * s.r1.max(1.0) / 3.0).ceil() as usize).clamp(2, 256);
    let at = |a: f32, r: f32| s.center + Vec2::angled(a) * r;
    let mut pts: Vec<Pos2> = (0..=n)
        .map(|i| at(s.a0 + span * i as f32 / n as f32, s.r1))
        .collect();
    if s.r0 > 0.0 {
        pts.extend(
            (0..=n)
                .rev()
                .map(|i| at(s.a0 + span * i as f32 / n as f32, s.r0)),
        );
    } else {
        pts.push(s.center);
    }
    pts
}

fn lerp_sector(a: &Sector, b: &Sector, t: f32) -> Sector {
    Sector {
        center: lerp_pos(a.center, b.center, t),
        r0: lerp(a.r0, b.r0, t),
        r1: lerp(a.r1, b.r1, t),
        a0: lerp(a.a0, b.a0, t),
        a1: lerp(a.a1, b.a1, t),
        corner: lerp(a.corner, b.corner, t),
        fill: lerp_opt_color(a.fill, b.fill, t),
        stroke: lerp_stroke(a.stroke, b.stroke, t),
    }
}

fn lerp_pts(a: &[Pos2], b: &[Pos2], t: f32) -> Vec<Pos2> {
    a.iter().zip(b).map(|(p, q)| lerp_pos(*p, *q, t)).collect()
}

fn lerp_marker(a: &Marker, b: &Marker, t: f32) -> Marker {
    Marker {
        shape: b.shape,
        center: lerp_pos(a.center, b.center, t),
        radius: lerp(a.radius, b.radius, t),
        fill: lerp_opt_color(a.fill, b.fill, t),
        stroke: lerp_stroke(a.stroke, b.stroke, t),
        // 颜料取终点的（与其他图元的颜料一致）。
        paint: b.paint,
    }
}

/// 两个同类图元在 `t` 处的插值（[`compatible`] 为真时才有意义；否则返回 `to`）。
pub fn lerp_prim(from: &Prim, to: &Prim, t: f32) -> Prim {
    match (from, to) {
        (Prim::Markers(a), Prim::Markers(b)) if a.len() == b.len() => {
            Prim::Markers(a.iter().zip(b).map(|(m, n)| lerp_marker(m, n, t)).collect())
        }
        (
            Prim::Circle {
                center: c0,
                radius: r0,
                fill: f0,
                stroke: s0,
            },
            Prim::Circle {
                center,
                radius,
                fill,
                stroke,
            },
        ) => Prim::Circle {
            center: lerp_pos(*c0, *center, t),
            radius: lerp(*r0, *radius, t),
            fill: lerp_opt_color(*f0, *fill, t),
            stroke: lerp_stroke(*s0, *stroke, t),
        },
        (
            Prim::Rect {
                rect: r0,
                radius: q0,
                fill: f0,
                stroke: s0,
            },
            Prim::Rect {
                rect,
                radius,
                fill,
                stroke,
            },
        ) => Prim::Rect {
            rect: Rect::from_min_max(lerp_pos(r0.min, rect.min, t), lerp_pos(r0.max, rect.max, t)),
            radius: std::array::from_fn(|i| lerp(q0[i], radius[i], t)),
            fill: lerp_opt_color(*f0, *fill, t),
            stroke: lerp_stroke(*s0, *stroke, t),
        },
        (Prim::Sector { sector: s0, .. }, Prim::Sector { sector, stroke, .. }) => {
            let s = lerp_sector(s0, sector, t);
            Prim::Sector {
                pts: sector_polygon(&s),
                sector: s,
                stroke: stroke.clone(),
            }
        }
        (
            Prim::Trail {
                pts: p0,
                half_widths: h0,
                color: c0,
            },
            Prim::Trail {
                pts,
                half_widths,
                color,
            },
        ) if p0.len() == pts.len() => Prim::Trail {
            pts: lerp_pts(p0, pts, t),
            half_widths: h0
                .iter()
                .zip(half_widths)
                .map(|(a, b)| lerp(*a, *b, t))
                .collect(),
            color: lerp_color(*c0, *color, t),
        },
        (
            Prim::Stroke {
                pts: p0, style: s0, ..
            },
            Prim::Stroke { pts, closed, style },
        ) if p0.len() == pts.len() => Prim::Stroke {
            pts: lerp_pts(p0, pts, t),
            closed: *closed,
            style: LineStyle {
                width: lerp(s0.width, style.width, t),
                color: lerp_color(s0.color, style.color, t),
                dash: style.dash.clone(),
                cap: style.cap,
            },
        },
        (Prim::Fill { pts: p0, color: c0 }, Prim::Fill { pts, color }) if p0.len() == pts.len() => {
            Prim::Fill {
                pts: lerp_pts(p0, pts, t),
                color: lerp_color(*c0, *color, t),
            }
        }
        (Prim::Mesh(a), Prim::Mesh(b)) if a.vertices.len() == b.vertices.len() => {
            let mut m = b.clone();
            for (v, (p, q)) in m
                .vertices
                .iter_mut()
                .zip(a.vertices.iter().zip(&b.vertices))
            {
                v.pos = lerp_pos(p.pos, q.pos, t);
                v.color = lerp_color(p.color, q.color, t);
            }
            Prim::Mesh(m)
        }
        (Prim::FillGradient { pts: a, .. }, Prim::FillGradient { pts, gradient }) => {
            Prim::FillGradient {
                pts: lerp_pts(a, pts, t),
                gradient: gradient.clone(),
            }
        }
        (
            Prim::FillRings {
                rings: a,
                color: ca,
            },
            Prim::FillRings { rings: b, color },
        ) => Prim::FillRings {
            rings: a.iter().zip(b).map(|(x, y)| lerp_pts(x, y, t)).collect(),
            color: lerp_color(*ca, *color, t),
        },
        (Prim::Painted { parts: pa, cpu: ca }, Prim::Painted { parts, cpu })
            if compatible(from, to) =>
        {
            map_painted(
                parts,
                cpu,
                |g, i| Some(lerp_prim(&geom_prim(&pa[i].geom), g, t)),
                |r, i| {
                    Rect::from_min_max(
                        lerp_pos(pa[i].bbox.min, r.min, t),
                        lerp_pos(pa[i].bbox.max, r.max, t),
                    )
                },
                |p, i| Some(ca.get(i).map_or_else(|| p.clone(), |c| lerp_prim(c, p, t))),
            )
            .unwrap_or_else(|| to.clone())
        }
        (Prim::Shape(Shape::Text(a)), Prim::Shape(Shape::Text(b))) => {
            let mut s = b.clone();
            s.pos = lerp_pos(a.pos, b.pos, t);
            Prim::Shape(Shape::Text(s))
        }
        _ => to.clone(),
    }
}

/// 两个图元能否逐属性插值（同类、同点数；虚线、网格、效果不插值）。
pub fn compatible(a: &Prim, b: &Prim) -> bool {
    match (a, b) {
        (Prim::Markers(x), Prim::Markers(y)) => x.len() == y.len(),
        (Prim::Circle { .. }, Prim::Circle { .. })
        | (Prim::Rect { .. }, Prim::Rect { .. })
        | (Prim::Sector { .. }, Prim::Sector { .. }) => true,
        (Prim::Trail { pts: x, .. }, Prim::Trail { pts: y, .. }) => x.len() == y.len(),
        (
            Prim::Stroke {
                pts: x,
                closed: c0,
                style: s0,
            },
            Prim::Stroke {
                pts: y,
                closed: c1,
                style: s1,
            },
        ) => x.len() == y.len() && c0 == c1 && s0.dash.is_empty() && s1.dash.is_empty(),
        (Prim::Fill { pts: x, .. }, Prim::Fill { pts: y, .. }) => x.len() == y.len(),
        (Prim::FillRings { rings: x, .. }, Prim::FillRings { rings: y, .. }) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| a.len() == b.len())
        }
        (Prim::Painted { parts: pa, .. }, Prim::Painted { parts: pb, .. }) => {
            pa.len() == pb.len()
                && pa
                    .iter()
                    .zip(pb)
                    .all(|(a, b)| compatible(&geom_prim(&a.geom), &geom_prim(&b.geom)))
        }
        (Prim::FillGradient { pts: x, .. }, Prim::FillGradient { pts: y, .. }) => {
            x.len() == y.len()
        }
        (Prim::Shape(Shape::Text(_)), Prim::Shape(Shape::Text(_))) => true,
        _ => false,
    }
}

/// 着色几何当作普通图元（插值、仿射复用图元的规则）。
fn geom_prim(g: &crate::fill::PaintGeom) -> Prim {
    use crate::fill::PaintGeom as G;
    match g {
        G::Polygon { pts, color } => Prim::Fill {
            pts: pts.clone(),
            color: *color,
        },
        G::Rings { rings, color } => Prim::FillRings {
            rings: rings.clone(),
            color: *color,
        },
        G::Rect {
            rect,
            radius,
            fill,
            stroke,
        } => Prim::Rect {
            rect: *rect,
            radius: *radius,
            fill: Some(*fill),
            stroke: *stroke,
        },
        G::Sector(sector) => Prim::Sector {
            sector: *sector,
            pts: Vec::new(),
            stroke: None,
        },
        G::Stroke { pts, closed, style } => Prim::Stroke {
            pts: pts.clone(),
            closed: *closed,
            style: style.clone(),
        },
        G::Trail {
            pts,
            half_widths,
            color,
        } => Prim::Trail {
            pts: pts.clone(),
            half_widths: half_widths.clone(),
            color: *color,
        },
        // 文字的几何在 CPU 图元里（随 `cpu` 插值）；这里给一个空填充，插值后 `prim_geom` 原样还回。
        G::Text { color } => Prim::Fill {
            pts: Vec::new(),
            color: *color,
        },
    }
}

/// [`geom_prim`] 的逆（`like` 给出种类；种类对不上时返回 `like`）。
fn prim_geom(p: Prim, like: &crate::fill::PaintGeom) -> crate::fill::PaintGeom {
    use crate::fill::PaintGeom as G;
    match (p, like) {
        (Prim::Fill { pts, color }, G::Polygon { .. }) => G::Polygon { pts, color },
        (Prim::FillRings { rings, color }, G::Rings { .. }) => G::Rings { rings, color },
        (
            Prim::Rect {
                rect,
                radius,
                fill,
                stroke,
            },
            G::Rect { fill: f0, .. },
        ) => G::Rect {
            rect,
            radius,
            fill: fill.unwrap_or(*f0),
            stroke,
        },
        (Prim::Sector { sector, .. }, G::Sector(_)) => G::Sector(sector),
        (Prim::Stroke { pts, closed, style }, G::Stroke { .. }) => G::Stroke { pts, closed, style },
        (
            Prim::Trail {
                pts,
                half_widths,
                color,
            },
            G::Trail { .. },
        ) => G::Trail {
            pts,
            half_widths,
            color,
        },
        _ => like.clone(),
    }
}

/// 着色图元的每块几何、参照包围盒与 CPU 图元都按 `f` 变换（颜料取终点的）。
fn map_painted(
    parts: &[crate::fill::PaintPart],
    cpu: &[Prim],
    mut geom: impl FnMut(&Prim, usize) -> Option<Prim>,
    mut bbox: impl FnMut(Rect, usize) -> Rect,
    mut cpu_f: impl FnMut(&Prim, usize) -> Option<Prim>,
) -> Option<Prim> {
    let parts = parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            Some(crate::fill::PaintPart {
                geom: prim_geom(geom(&geom_prim(&p.geom), i)?, &p.geom),
                fill: p.fill.clone(),
                bbox: bbox(p.bbox, i),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let cpu = cpu
        .iter()
        .enumerate()
        .map(|(i, p)| cpu_f(p, i))
        .collect::<Option<Vec<_>>>()?;
    Some(Prim::Painted { parts, cpu })
}

/// 图元的轮廓（像素多边形）与填充色：形状不同的 morph 两边按轮廓重采样。
fn outline(p: &Prim) -> Option<(Vec<Pos2>, Color32)> {
    match p {
        Prim::Fill { pts, color } if pts.len() >= 3 => Some((pts.clone(), *color)),
        Prim::Rect { rect, fill, .. } => {
            let r = *rect;
            Some((
                vec![
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                ],
                fill.unwrap_or(Color32::TRANSPARENT),
            ))
        }
        Prim::Sector { sector, .. } => Some((
            sector_polygon(sector),
            sector.fill.unwrap_or(Color32::TRANSPARENT),
        )),
        Prim::Circle {
            center,
            radius,
            fill,
            ..
        } => Some((
            circle(*center, *radius),
            fill.unwrap_or(Color32::TRANSPARENT),
        )),
        Prim::Markers(list) if list.len() == 1 => Some((
            circle(list[0].center, list[0].radius),
            list[0]
                .fill
                .or(list[0].stroke.map(|s| s.1))
                .unwrap_or(Color32::TRANSPARENT),
        )),
        _ => None,
    }
}

fn circle(c: Pos2, r: f32) -> Vec<Pos2> {
    (0..32)
        .map(|i| c + Vec2::angled(i as f32 / 32.0 * std::f32::consts::TAU) * r)
        .collect()
}

fn signed_area(p: &[Pos2]) -> f32 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f32>()
        / 2.0
}

/// 把两个轮廓重采样到同样的点数（按周长均匀），并对齐朝向与起点（G2 morphing 的路径插值）。
pub fn resample_pair(a: &[Pos2], b: &[Pos2]) -> (Vec<Pos2>, Vec<Pos2>) {
    let n = a.len().max(b.len()).clamp(48, 512);
    let rs = |p: &[Pos2]| -> Vec<Pos2> {
        let v: Vec<(f64, f64)> = p.iter().map(|q| (f64::from(q.x), f64::from(q.y))).collect();
        termchart::animate::resample(&v, n)
            .into_iter()
            .map(|(x, y)| pos2(x as f32, y as f32))
            .collect()
    };
    let ra = rs(a);
    let mut rb = rs(b);
    if (signed_area(&ra) < 0.0) != (signed_area(&rb) < 0.0) {
        rb.reverse();
    }
    // 起点：让对应点的距离平方和最小（逐个旋转试；n ≤ 512，后台）。
    let step = (n / 64).max(1);
    let best = (0..n)
        .step_by(step)
        .min_by(|&i, &j| {
            let cost = |k: usize| -> f32 {
                (0..n)
                    .step_by(step)
                    .map(|m| (ra[m] - rb[(m + k) % n]).length_sq())
                    .sum()
            };
            cost(i).total_cmp(&cost(j))
        })
        .unwrap_or(0);
    rb.rotate_left(best);
    (ra, rb)
}

fn xf_pos(p: Pos2, origin: Pos2, scale: Vec2) -> Pos2 {
    origin + (p - origin) * scale
}

/// 按效果变换一个图元（起点 = 变换后的终点）。返回 `None` 表示这个图元不跟着变（用透明度淡入）。
fn transform(p: &Prim, fx: &Effect) -> Option<Prim> {
    if let Prim::Painted { parts, cpu } = p {
        // 着色图元：每块几何与 CPU 图元各自变换，参照包围盒跟着仿射（扇形类效果不动包围盒）。
        let affine = match fx {
            Effect::Affine { origin, scale, .. } => Some((*origin, *scale)),
            _ => None,
        };
        return map_painted(
            parts,
            cpu,
            |g, _| transform(g, fx),
            |r, _| match affine {
                Some((o, sc)) => Rect::from_two_pos(xf_pos(r.min, o, sc), xf_pos(r.max, o, sc)),
                None => r,
            },
            |q, _| transform(q, fx),
        );
    }
    let (origin, scale, radius) = match fx {
        Effect::Affine {
            origin,
            scale,
            radius,
        } => (*origin, *scale, *radius),
        Effect::Sweep | Effect::Grow | Effect::SectorZoom => {
            let Prim::Sector { sector, stroke, .. } = p else {
                return None;
            };
            let mut s = *sector;
            match fx {
                Effect::Sweep => s.a1 = s.a0,
                Effect::Grow => s.r1 = s.r0,
                _ => {
                    let (r, a) = ((s.r0 + s.r1) / 2.0, (s.a0 + s.a1) / 2.0);
                    (s.r0, s.r1, s.a0, s.a1) = (r, r, a, a);
                }
            }
            return Some(Prim::Sector {
                pts: sector_polygon(&s),
                sector: s,
                stroke: stroke.clone(),
            });
        }
        _ => return None,
    };
    let f = |q: Pos2| xf_pos(q, origin, scale);
    Some(match p {
        Prim::Markers(list) => Prim::Markers(
            list.iter()
                .map(|m| Marker {
                    center: f(m.center),
                    radius: m.radius * radius,
                    ..*m
                })
                .collect(),
        ),
        Prim::Circle {
            center,
            radius: r,
            fill,
            stroke,
        } => Prim::Circle {
            center: f(*center),
            radius: r * radius,
            fill: *fill,
            stroke: *stroke,
        },
        Prim::Rect {
            rect,
            radius: q,
            fill,
            stroke,
        } => Prim::Rect {
            rect: Rect::from_two_pos(f(rect.min), f(rect.max)),
            radius: *q,
            fill: *fill,
            stroke: *stroke,
        },
        Prim::Sector { sector, stroke, .. } => {
            let mut s = *sector;
            s.center = f(s.center);
            s.r0 *= scale.min_elem();
            s.r1 *= scale.min_elem();
            Prim::Sector {
                pts: sector_polygon(&s),
                sector: s,
                stroke: stroke.clone(),
            }
        }
        Prim::Trail {
            pts,
            half_widths,
            color,
        } => Prim::Trail {
            pts: pts.iter().map(|q| f(*q)).collect(),
            half_widths: half_widths.clone(),
            color: *color,
        },
        Prim::Stroke { pts, closed, style } => Prim::Stroke {
            pts: pts.iter().map(|q| f(*q)).collect(),
            closed: *closed,
            style: style.clone(),
        },
        Prim::Fill { pts, color } => Prim::Fill {
            pts: pts.iter().map(|q| f(*q)).collect(),
            color: *color,
        },
        Prim::FillGradient { pts, gradient } => Prim::FillGradient {
            pts: pts.iter().map(|q| f(*q)).collect(),
            gradient: gradient.clone(),
        },
        Prim::FillRings { rings, color } => Prim::FillRings {
            rings: rings
                .iter()
                .map(|r| r.iter().map(|q| f(*q)).collect())
                .collect(),
            color: *color,
        },
        Prim::Shape(Shape::Text(t)) => {
            let mut t = t.clone();
            t.pos = f(t.pos);
            Prim::Shape(Shape::Text(t))
        }
        _ => return None,
    })
}

fn path_len(pts: &[Pos2]) -> f32 {
    pts.windows(2)
        .map(|w| (w[1] - w[0]).length())
        .filter(|d| d.is_finite())
        .sum()
}

/// 折线按长度截断到 `target`（最后一段画到中途）。
fn truncate(pts: &[Pos2], target: f32) -> Vec<Pos2> {
    if target <= 0.0 || pts.is_empty() {
        return Vec::new();
    }
    let mut out = vec![pts[0]];
    let mut acc = 0.0;
    for w in pts.windows(2) {
        let d = (w[1] - w[0]).length();
        if !d.is_finite() {
            out.push(w[1]);
            continue;
        }
        if acc + d <= target {
            acc += d;
            out.push(w[1]);
        } else {
            let f = ((target - acc) / d.max(1e-9)).clamp(0.0, 1.0);
            out.push(lerp_pos(w[0], w[1], f));
            break;
        }
    }
    out
}

/// 构建时的上下文。
struct Builder {
    base_ms: f32,
    easings: Vec<Arc<str>>,
    slots: Vec<Slot>,
    /// 没有逐图元覆盖时按（mark 选项地址，阶段）缓存时间参数（列式大图每项都一样）。
    timings: HashMap<(usize, u8), Option<(Slot, Option<Arc<str>>)>>,
}

impl Builder {
    fn easing(&mut self, name: &str) -> u32 {
        match self.easings.iter().position(|e| &**e == name) {
            Some(i) => i as u32,
            None => {
                self.easings.push(Arc::from(name));
                (self.easings.len() - 1) as u32
            }
        }
    }

    fn slot(&mut self, s: Slot) -> u32 {
        self.slots.push(s);
        (self.slots.len() - 1) as u32
    }

    fn timing_cached(
        &mut self,
        el: &Element,
        opts: &Opt,
        phase: Phase,
    ) -> Option<(Slot, Option<Arc<str>>)> {
        if el.anim.is_some() {
            return self.timing_slot(el, opts, phase);
        }
        let key = (opts as *const Opt as usize, phase as u8);
        if let Some(t) = self.timings.get(&key) {
            return t.clone();
        }
        let t = self.timing_slot(el, opts, phase);
        self.timings.insert(key, t.clone());
        t
    }

    fn timing_slot(
        &mut self,
        el: &Element,
        opts: &Opt,
        phase: Phase,
    ) -> Option<(Slot, Option<Arc<str>>)> {
        let tm = timing(el, opts, phase);
        if tm.off {
            return None;
        }
        let easing = self.easing(&tm.easing);
        let dur = tm.duration.map_or(self.base_ms, |d| d as f32);
        Some((Slot::new(tm.delay as f32, dur, easing), tm.kind))
    }
}

/// 一个标签对应的图元（列式项是类的代表图元）、mark 选项与种类。
fn element_of(plan: &Plan, t: u32) -> Option<(&Element, &Opt, &str)> {
    if t == 0 || t >= tag::AXIS {
        return None;
    }
    let el = if t >= tag::COLUMN {
        let ci = ((t >> 24) & 0x3F) as usize;
        let cm = plan.columns.get(ci)?;
        let i = (t & 0x00FF_FFFF) as usize;
        if t & tag::COLUMN_FIELD == tag::COLUMN_FIELD {
            // 像素场（密度）：时间参数取第一类的代表图元。
            cm.cols.classes.first()?
        } else if i >= cm.cols.len() {
            return None;
        } else {
            &cm.cols.classes[cm.cols.class_of(i)]
        }
    } else {
        plan.elements.get(t as usize - 1)?
    };
    let (opts, kind) = plan.mark_of(el)?;
    Some((el, opts, kind))
}

/// 把一个列式项的几何换成它自己的点（列式 mark 的类代表图元只有类的几何）。
fn item_element(plan: &Plan, t: u32, el: &Element) -> Element {
    if !(tag::COLUMN..tag::AXIS).contains(&t) {
        return el.clone();
    }
    let ci = ((t >> 24) & 0x3F) as usize;
    let i = (t & 0x00FF_FFFF) as usize;
    let mut e = el.clone();
    if let Some(cm) = plan.columns.get(ci)
        && i < cm.cols.len()
    {
        e.points = cm
            .cols
            .item_points(i)
            .iter()
            .map(|&(x, y)| (f64::from(x), f64::from(y)))
            .collect();
        e.size = f64::from(cm.cols.sizes.get(i).copied().unwrap_or(0.0));
    }
    e
}

fn is_geometry(p: &Prim) -> bool {
    !matches!(
        p,
        Prim::Clip(_) | Prim::Alpha(_) | Prim::Shape(_) | Prim::Effect(_) | Prim::EndEffect
    )
}

/// 构建中的配对结果（按终点 IR 的图元下标）。
struct Pairing {
    /// 起点。
    from: Vec<Option<Prim>>,
    /// 替换终点（形状不同的 morph：重采样后的多边形；动画期间画它，原图元在静止场景里画）。
    to: Vec<Option<Prim>>,
    /// 槽。
    slot_of: Vec<u32>,
    /// pathIn 的起始长度。
    s0: Vec<f32>,
    /// 不在终点 IR 里的图元（exit、交叉淡化的旧图元）：（插在哪个下标之前，key，图元）。
    extra: Vec<(usize, Option<AnimKey>, AnimItem)>,
}

impl AnimIr {
    /// 后台构建：`to` 是新静止场景的来源；没有任何需要动画的图元时返回 `None`。
    pub fn build(
        input: &AnimInput,
        to: &AnimSource,
        fonts: Option<&dyn crate::text::Fonts>,
    ) -> Option<AnimIr> {
        let plan = &*to.plan;
        let mut b = Builder {
            base_ms: input.base_ms,
            easings: Vec::new(),
            slots: Vec::new(),
            timings: HashMap::new(),
        };
        let prev_keys = input.prev.as_ref().map(|p| p.keys()).unwrap_or_default();
        let running = input.running.as_ref();
        // 起点：正在播放的动画此刻的样子，否则上一张静止场景。
        let visual = |key: &AnimKey| -> Option<Vec<Vis>> {
            if let Some((ir, ms)) = running {
                if let Some(v) = ir.eval_key(key, *ms) {
                    return Some(v);
                }
                if ir.by_key.contains_key(key) {
                    return None;
                }
            }
            let src = input.prev.as_ref()?;
            let t = *prev_keys.get(key)?;
            let v = src.visual(t);
            (!v.is_empty()).then_some(v)
        };
        let update = !input.enter && (input.prev.is_some() || running.is_some());
        if !update && !input.enter {
            return None;
        }
        let n = to.ir.prims.len();
        let mut st = Pairing {
            from: vec![None; n],
            to: vec![None; n],
            slot_of: vec![STATIC; n],
            s0: vec![0.0; n],
            extra: Vec::new(),
        };
        let mut seen = KeySet::default();
        let mut first_of_view: HashMap<usize, usize> = HashMap::new();
        let mut i = 0;
        while i < to.order.len() {
            let t = to.order[i].0;
            let j = to.order[i..].partition_point(|p| p.0 == t) + i;
            let idx: Vec<usize> = to.order[i..j].iter().map(|p| p.1 as usize).collect();
            i = j;
            let Some(key) = to.key_of(t) else { continue };
            if t >= tag::AXIS {
                if update {
                    seen.insert(key.clone());
                    axis_morph(&mut b, plan, t, &idx, to, visual(&key), &mut st);
                }
                continue;
            }
            let Some((el, opts, mark)) = element_of(plan, t) else {
                continue;
            };
            first_of_view.entry(el.view).or_insert(idx[0]);
            let mut old = if update { visual(&key) } else { None };
            if old.is_some() {
                seen.insert(key.clone());
            } else if update && t < tag::COLUMN {
                // split / merge：key 没对上时按 key / groupKey 找旧图元（timingKeyframe）。
                old = (|| {
                    let (src, prep) = (input.prev.as_ref()?, to.prepared.as_ref()?);
                    let pprep = src.prepared.as_ref()?;
                    let (k, g) = termchart::keyframe::idents(prep, el);
                    if k.is_none() && g.is_none() {
                        return None;
                    }
                    let m = src.plan.elements.iter().find(|p| {
                        let (pk, pg) = termchart::keyframe::idents(pprep, p);
                        (k.is_some() && pg.is_some() && pg == k)
                            || (g.is_some() && (pk == g || pg == g))
                    })?;
                    visual(&AnimKey::El(m.key.clone()))
                })();
            }
            let phase = if old.is_some() {
                Phase::Update
            } else {
                Phase::Enter
            };
            let Some((mut slot, kind)) = b.timing_cached(el, opts, phase) else {
                continue;
            };
            let prims: Vec<usize> = idx
                .iter()
                .copied()
                .filter(|&k| !matches!(to.ir.prims[k], Prim::Effect(_)))
                .collect();
            match old {
                Some(old) if kind.as_deref().is_none_or(|k| k == "morphing") => {
                    morph(&mut b, &mut slot, &old, &prims, to, &mut st);
                }
                _ => {
                    let kind = kind
                        .as_deref()
                        .map(str::to_string)
                        .unwrap_or_else(|| default_enter(mark, plan, el.view).to_string());
                    // 列式项：类的代表图元换成这一项的几何（只在 enter 需要几何时复制）。
                    let el = item_element(plan, t, el);
                    let Some(fx) = effect_of(&kind, &el, mark, plan) else {
                        continue;
                    };
                    enter(&mut slot, &fx, &el, mark, &prims, to, &mut st);
                    let id = b.slot(slot);
                    for &k in &prims {
                        st.slot_of[k] = id;
                    }
                }
            }
        }
        if update {
            exits(
                &mut b,
                input,
                to,
                &prev_keys,
                &seen,
                &first_of_view,
                &mut st,
            );
        }
        if b.slots.is_empty() {
            return None;
        }
        // 效果组（阴影、透明组）里有动画中的图元：动画期间不画效果（静止场景里画）。
        let mut skip = vec![false; n];
        let mut k = 0;
        while k < n {
            if matches!(to.ir.prims[k], Prim::Effect(_)) {
                let e = (k + 1..n)
                    .find(|&e| matches!(to.ir.prims[e], Prim::EndEffect | Prim::Effect(_)))
                    .unwrap_or(n);
                // 组员没有图片等 egui 形状、中间没有插入退场图元时，效果组跟着动画（GPU 每帧按插值后的实例重画
                // 效果图集，实例按各自组员的槽插值——组员可以在不同的槽里、可以是 pathIn，§2.24；文字组员
                // 画成带动画数据的字形，平移、淡入淡出、过渡文字都在 GPU 上，遮罩跟着动，§2.25；CPU 路径
                // 本来就不画效果）；否则动画期间不画效果。
                let members = || {
                    (k + 1..e)
                        .filter(|&j| !matches!(to.ir.prims[j], Prim::Clip(_) | Prim::Alpha(_)))
                };
                let keep = members().any(|j| st.slot_of[j] != STATIC)
                    && members().all(|j| {
                        !matches!(&to.ir.prims[j], Prim::Shape(s) if !matches!(s, Shape::Text(_)))
                    })
                    && !st.extra.iter().any(|x| x.0 > k && x.0 <= e);
                if !keep && st.slot_of[k + 1..e].iter().any(|s| *s != STATIC) {
                    skip[k] = true;
                    if e < n && matches!(to.ir.prims[e], Prim::EndEffect) {
                        skip[e] = true;
                    }
                }
                k = e.max(k + 1);
                continue;
            }
            k += 1;
        }
        // 组装（绘制顺序）；exit 插在所属视图第一个新图元之前。
        st.extra.sort_by_key(|e| e.0);
        let mut items = Vec::with_capacity(n + st.extra.len());
        let mut by_key: KeyMap<Vec<u32>> = KeyMap::default();
        let mut tween_budget = TWEEN_BUDGET;
        let mut ex = std::mem::take(&mut st.extra).into_iter().peekable();
        for k in 0..=n {
            while ex.peek().is_some_and(|e| e.0 <= k) {
                let (_, key, it) = ex.next().expect("peeked");
                if let Some(key) = key {
                    by_key.entry(key).or_default().push(items.len() as u32);
                }
                items.push(it);
            }
            if k == n {
                break;
            }
            let p = &to.ir.prims[k];
            if skip[k] || matches!(p, Prim::Clip(_) | Prim::Alpha(_)) {
                continue;
            }
            let (clip, alpha) = to.ctx[k];
            let from = st.from[k].take();
            // 数值标签：起点 / 终点文字只差一个数字时后台预排过渡文字。
            let tween = match (fonts, &from, p) {
                (Some(fonts), Some(Prim::Shape(Shape::Text(ta))), Prim::Shape(Shape::Text(tb)))
                    if st.slot_of[k] != STATIC =>
                {
                    let anchor = text_anchor(&to.ir, k);
                    Tween::build(ta, tb, anchor, fonts, &mut tween_budget).map(Arc::new)
                }
                _ => None,
            };
            if st.slot_of[k] != STATIC
                && let Some(key) = key_of(plan, to.ir.tags.get(k).copied().unwrap_or(0))
            {
                by_key.entry(key).or_default().push(items.len() as u32);
            }
            items.push(AnimItem {
                clip,
                alpha,
                to: st.to[k].take().unwrap_or_else(|| p.clone()),
                from,
                slot: st.slot_of[k],
                s0: st.s0[k],
                tag: to.ir.tags.get(k).copied().unwrap_or(0),
                tween,
            });
        }
        let end_ms = b
            .slots
            .iter()
            .map(|s| s.delay + s.duration.max(0.0))
            .fold(0.0, f32::max);
        let easings = b.easings.iter().map(|e| lut(e)).collect();
        Some(AnimIr {
            base_clip: to.ir.base_clip,
            items,
            slots: b.slots,
            easings,
            end_ms,
            marker_paints: to.ir.marker_paints.clone(),
            by_key,
        })
    }

    /// 槽在 `ms` 时的缓动进度。
    pub fn t(&self, slot: u32, ms: f32) -> f32 {
        let Some(s) = self.slots.get(slot as usize) else {
            return 1.0;
        };
        let raw = s.raw(ms);
        match self.easings.get(s.easing as usize) {
            Some(table) => lut_at(table, raw),
            None => raw,
        }
    }

    /// 一个图元在 `ms` 时的样子（CPU 插值）：图元、裁剪、不透明度、效果与进度。
    fn item_at(&self, it: &AnimItem, ms: f32) -> Vis {
        if it.slot == STATIC {
            return Vis {
                clip: it.clip,
                alpha: it.alpha,
                prim: it.to.clone(),
                fx: FxKind::None,
                frac: 1.0,
                slot: None,
            };
        }
        let s = &self.slots[it.slot as usize];
        let t = self.t(it.slot, ms);
        let mut prim = match &it.from {
            Some(f) => lerp_prim(f, &it.to, t),
            None => it.to.clone(),
        };
        if let (Some(tw), Prim::Shape(Shape::Text(ts))) = (&it.tween, &mut prim) {
            tw.apply(t, ts);
        }
        Vis {
            clip: it.clip,
            alpha: it.alpha * lerp(s.alpha[0], s.alpha[1], t),
            prim,
            fx: s.fx,
            frac: lerp(s.frac[0], s.frac[1], t),
            slot: Some(s.clone()),
        }
    }

    /// 某个 key 在 `ms` 时的样子（下一段动画的起点）。
    fn eval_key(&self, key: &AnimKey, ms: f32) -> Option<Vec<Vis>> {
        let list = self.by_key.get(key)?;
        let v: Vec<Vis> = list
            .iter()
            .map(|&i| {
                let it = &self.items[i as usize];
                let mut v = self.item_at(it, ms);
                // 裁剪类效果：路径按此刻的长度截断，露出按此刻的裁剪区域（起点就是画面上的样子）。
                apply_fx(&mut v, it.s0);
                v
            })
            .filter(|v| !matches!(v.prim, Prim::Effect(_) | Prim::EndEffect))
            .collect();
        (!v.is_empty()).then_some(v)
    }

    /// CPU 路径的一帧：逐图元插值、套上透明度与裁剪类效果，得到可以重放的 IR（不重新布局）。
    pub fn frame(&self, ms: f32) -> SceneIr {
        let mut prims = Vec::with_capacity(self.items.len() + 8);
        let (mut clip, mut alpha) = (self.base_clip, 1.0f32);
        for it in &self.items {
            let mut v = self.item_at(it, ms);
            apply_fx(&mut v, it.s0);
            if v.clip != clip {
                clip = v.clip;
                prims.push(Prim::Clip(clip));
            }
            if v.alpha != alpha {
                alpha = v.alpha;
                prims.push(Prim::Alpha(alpha));
            }
            if let Prim::Shape(Shape::Text(ts)) = &mut v.prim {
                // 文字是记录好的形状（颜色已定）：淡入淡出改它的 opacity。
                ts.opacity_factor *= (v.alpha / it.alpha.max(1e-6)).clamp(0.0, 1.0);
            }
            prims.push(v.prim);
        }
        SceneIr {
            prims,
            base_clip: self.base_clip,
            tags: Vec::new(),
            marker_tags: Vec::new(),
            aliases: Vec::new(),
            ghosts: Vec::new(),
            text_anchors: Vec::new(),
            marker_paints: self.marker_paints.clone(),
        }
    }

    /// GPU 路径的文字形状在 `ms` 时的位置与透明度（离散轴刻度、标签移动；跟着图元淡入淡出）。
    pub fn text_at(
        &self,
        slot: u32,
        from: Option<Pos2>,
        to: Pos2,
        tween: Option<&Tween>,
        ms: f32,
        shape: &mut Shape,
    ) {
        let Some(s) = self.slots.get(slot as usize) else {
            return;
        };
        let t = self.t(slot, ms);
        if let Shape::Text(ts) = shape {
            if let Some(f) = from {
                ts.pos = lerp_pos(f, to, t);
            }
            if let Some(tw) = tween {
                tw.apply(t, ts);
            }
            ts.opacity_factor *= lerp(s.alpha[0], s.alpha[1], t).clamp(0.0, 1.0);
        }
    }

    /// 动画中的图元数（不含静止图元）。
    pub fn animated(&self) -> usize {
        self.items.iter().filter(|i| i.slot != STATIC).count()
    }
}

/// 把裁剪类效果直接作用到图元上（CPU 路径；GPU 在片元里丢弃）。
fn apply_fx(v: &mut Vis, s0: f32) {
    let Some(slot) = &v.slot else { return };
    match v.fx {
        FxKind::None => {}
        FxKind::RevealX => {
            let cut = slot.lo + (slot.hi - slot.lo) * v.frac;
            v.clip = v.clip.intersect(Rect::from_min_max(
                pos2(-1e7, -1e7),
                pos2(cut.max(-1e7), 1e7),
            ));
        }
        FxKind::RevealY => {
            let cut = slot.hi - (slot.hi - slot.lo) * v.frac;
            v.clip = v
                .clip
                .intersect(Rect::from_min_max(pos2(-1e7, cut.min(1e7)), pos2(1e7, 1e7)));
        }
        FxKind::Path => {
            let target = v.frac * slot.hi;
            match &mut v.prim {
                Prim::Stroke { pts, .. } => *pts = truncate(pts, target - s0),
                Prim::Trail {
                    pts, half_widths, ..
                } => {
                    let t = truncate(pts, target - s0);
                    half_widths.truncate(t.len());
                    if let (Some(last), Some(w)) = (t.len().checked_sub(1), half_widths.last_mut())
                        && last + 1 == t.len()
                    {
                        let _ = w;
                    }
                    *pts = t;
                }
                Prim::Fill { .. } | Prim::Mesh(_) if slot.path_x.is_some() => {
                    let cut = slot.x_at_s(target);
                    v.clip = v
                        .clip
                        .intersect(Rect::from_min_max(pos2(-1e7, -1e7), pos2(cut, 1e7)));
                }
                _ => {}
            }
        }
    }
}

/// enter 效果：起点 = 按效果变换后的终点（或只有裁剪 / 透明度在变），写进 `slot` 与 `st`。
fn enter(
    slot: &mut Slot,
    fx: &Effect,
    el: &Element,
    mark: &str,
    prims: &[usize],
    to: &AnimSource,
    st: &mut Pairing,
) {
    match fx {
        Effect::Fade => slot.alpha = [0.0, 1.0],
        Effect::Reveal(kind, lo, hi) => {
            slot.fx = *kind;
            slot.frac = [0.0, 1.0];
            slot.lo = *lo;
            slot.hi = *hi;
        }
        Effect::Path => {
            slot.fx = FxKind::Path;
            slot.frac = [0.0, 1.0];
            let mut total = 0.0;
            let mut fills = false;
            for &k in prims {
                match &to.ir.prims[k] {
                    Prim::Stroke { pts, .. } | Prim::Trail { pts, .. } => {
                        st.s0[k] = total;
                        total += path_len(pts);
                    }
                    Prim::Fill { .. } | Prim::Mesh(_) => fills = true,
                    _ => {}
                }
            }
            if fills {
                // 面积：沿上边线（前一半点）的长度；x 单调时按 x 换算。
                let half = (el.points.len() / 2).max(1).min(el.points.len());
                let mut table: Vec<[f32; 2]> = Vec::with_capacity(half);
                let mut acc = 0.0f32;
                let mut last: Option<Pos2> = None;
                let mut monotone = true;
                for &(x, y) in &el.points[..half] {
                    if !(x.is_finite() && y.is_finite()) {
                        continue;
                    }
                    let p = pos2(x as f32, y as f32);
                    if let Some(l) = last {
                        monotone &= p.x >= l.x;
                        acc += (p - l).length();
                    }
                    table.push([p.x, acc]);
                    last = Some(p);
                }
                if monotone && table.len() >= 2 && acc > 0.0 {
                    if total > 0.0 {
                        // 面积带描边（线）：按描边的长度为准，把表的长度按比例换算。
                        let k = total / acc;
                        for r in &mut table {
                            r[1] *= k;
                        }
                    } else {
                        total = acc;
                    }
                    slot.path_x = Some(table.into());
                } else if total == 0.0 {
                    slot.fx = FxKind::None;
                    slot.alpha = [0.0, 1.0];
                }
            }
            if total == 0.0 && slot.fx == FxKind::Path {
                // 没有可画的路径（单点）：淡入。
                slot.fx = FxKind::None;
                slot.alpha = [0.0, 1.0];
            }
            slot.hi = total.max(1e-3);
        }
        _ => {
            let mut ok = true;
            for &k in prims {
                let p = &to.ir.prims[k];
                match transform(p, fx) {
                    Some(f) if compatible(&f, p) => st.from[k] = Some(f),
                    _ => ok &= !is_geometry(p),
                }
            }
            if !ok {
                // 有图元不能变换（网格、虚线）：整体淡入。
                for &k in prims {
                    st.from[k] = None;
                }
                slot.alpha = [0.0, 1.0];
            }
        }
    }
    let _ = mark;
}

/// update 的 morph：同 key 的旧图元（画面上此刻的样子）与新图元配对。
fn morph(
    b: &mut Builder,
    slot: &mut Slot,
    old: &[Vis],
    prims: &[usize],
    to: &AnimSource,
    st: &mut Pairing,
) {
    // 打断时继承此刻的透明度与裁剪进度（从画面上此刻的样子接着走）。
    if let Some(v) = old.first() {
        let base = prims.first().map_or(1.0, |&k| to.ctx[k].1);
        slot.alpha = [(v.alpha / base.max(1e-6)).clamp(0.0, 1.0), 1.0];
        if v.fx != FxKind::None
            && v.frac < 1.0
            && let Some(s) = &v.slot
        {
            slot.fx = v.fx;
            slot.frac = [v.frac, 1.0];
            slot.lo = s.lo;
            slot.hi = s.hi;
            slot.path_x = s.path_x.clone();
        }
    }
    let id = b.slot(slot.clone());
    // 快路径（大图的每个点 / 柱：一个图元对一个图元）。
    if let ([v], [k]) = (old, prims)
        && compatible(&v.prim, &to.ir.prims[*k])
    {
        st.from[*k] = Some(v.prim.clone());
        st.slot_of[*k] = id;
        return;
    }
    let geo_old: Vec<&Vis> = old.iter().filter(|v| is_geometry(&v.prim)).collect();
    let txt_old: Vec<&Vis> = old
        .iter()
        .filter(|v| matches!(v.prim, Prim::Shape(Shape::Text(_))))
        .collect();
    let geo_new: Vec<usize> = prims
        .iter()
        .copied()
        .filter(|&k| is_geometry(&to.ir.prims[k]))
        .collect();
    let txt_new: Vec<usize> = prims
        .iter()
        .copied()
        .filter(|&k| matches!(to.ir.prims[k], Prim::Shape(Shape::Text(_))))
        .collect();
    for &k in prims {
        st.slot_of[k] = id;
    }
    let mut fade_out: Vec<&Vis> = Vec::new();
    let mut fade_in: Vec<usize> = Vec::new();
    for (gi, &k) in geo_new.iter().enumerate() {
        let new = &to.ir.prims[k];
        let Some(v) = geo_old.get(gi) else {
            fade_in.push(k);
            continue;
        };
        if compatible(&v.prim, new) {
            st.from[k] = Some(v.prim.clone());
        } else if let Some(p) = stream_shift(&v.prim, new) {
            st.from[k] = Some(p);
        } else if let (Some((pa, ca)), Some((pb, cb))) = (outline(&v.prim), outline(new)) {
            // 形状不同（柱 ↔ 扇形、点数不同的多边形）：两边轮廓按周长重采样成同样点数的多边形插值；
            // 动画期间画多边形，静止场景里画原图元。
            let (ra, rb) = resample_pair(&pa, &pb);
            st.from[k] = Some(Prim::Fill { pts: ra, color: ca });
            st.to[k] = Some(Prim::Fill { pts: rb, color: cb });
        } else {
            fade_out.push(v);
            fade_in.push(k);
        }
    }
    fade_out.extend(geo_old.iter().skip(geo_new.len()));
    for (ti, &k) in txt_new.iter().enumerate() {
        if let Some(v) = txt_old.get(ti) {
            st.from[k] = Some(v.prim.clone());
        }
    }
    if fade_in.is_empty() && fade_out.is_empty() {
        return;
    }
    // 不能插值的图元：旧的淡出、新的淡入（交叉淡化）。
    let mut s_in = slot.clone();
    s_in.alpha = [0.0, 1.0];
    let in_id = b.slot(s_in);
    for k in fade_in {
        st.from[k] = None;
        st.slot_of[k] = in_id;
    }
    let mut s_out = slot.clone();
    s_out.alpha = [slot.alpha[0], 0.0];
    s_out.fx = FxKind::None;
    let out_id = b.slot(s_out);
    let at = prims.first().copied().unwrap_or(0);
    for v in fade_out {
        st.extra.push((
            at,
            None,
            AnimItem {
                clip: v.clip,
                alpha: 1.0,
                to: v.prim.clone(),
                from: None,
                slot: out_id,
                s0: 0.0,
                tag: 0,
                tween: None,
            },
        ));
    }
}

/// 离散坐标轴：同一文字的刻度标签从旧位置移到新位置（termchart `interpolate_axes`；连续轴不打标签）。
fn axis_morph(
    b: &mut Builder,
    plan: &Plan,
    t: u32,
    idx: &[usize],
    to: &AnimSource,
    old: Option<Vec<Vis>>,
    st: &mut Pairing,
) {
    let Some(old) = old else { return };
    let vi = tag::axis_view(t);
    let easing = plan
        .marks
        .get(vi)
        .and_then(|m| m.first())
        .and_then(|(_, o, _)| o.at("animate.update.easing").str())
        .unwrap_or("cubicInOut")
        .to_string();
    let e = b.easing(&easing);
    let mut old_text: HashMap<String, Pos2> = HashMap::new();
    for v in &old {
        if let Prim::Shape(Shape::Text(ts)) = &v.prim {
            old_text
                .entry(ts.galley.text().to_string())
                .or_insert(ts.pos);
        }
    }
    let mut slot = None;
    for &k in idx {
        if let Prim::Shape(Shape::Text(ts)) = &to.ir.prims[k]
            && let Some(&p) = old_text.get(ts.galley.text())
            && (p - ts.pos).length_sq() > 1e-4
        {
            let id = *slot.get_or_insert_with(|| b.slot(Slot::new(0.0, b.base_ms, e)));
            let mut f = ts.clone();
            f.pos = p;
            st.from[k] = Some(Prim::Shape(Shape::Text(f)));
            st.slot_of[k] = id;
        }
    }
}

/// exit：画面上有、新布局里没有的 key（默认 G2 fadeOut；显式类型倒放对应的 enter 效果）。
fn exits(
    b: &mut Builder,
    input: &AnimInput,
    to: &AnimSource,
    prev_keys: &KeyMap<u32>,
    seen: &KeySet,
    first_of_view: &HashMap<usize, usize>,
    st: &mut Pairing,
) {
    let to_keys = to.keys();
    let skip =
        |k: &AnimKey| seen.contains(k) || matches!(k, AnimKey::Axis(_)) || to_keys.contains_key(k);
    let mut olds: Vec<(u32, AnimKey, Vec<Vis>)> = Vec::new();
    match &input.running {
        Some((ir, ms)) => {
            for k in ir.by_key.keys().filter(|k| !skip(k)) {
                if let Some(v) = ir.eval_key(k, *ms) {
                    olds.push((prev_keys.get(k).copied().unwrap_or(u32::MAX), k.clone(), v));
                }
            }
        }
        None => {
            if let Some(p) = &input.prev {
                for (k, &t) in prev_keys.iter().filter(|(k, _)| !skip(k)) {
                    let v = p.visual(t);
                    if !v.is_empty() {
                        olds.push((t, k.clone(), v));
                    }
                }
            }
        }
    }
    olds.sort_by_key(|o| o.0);
    let n = to.ir.prims.len();
    for (t, key, vis) in olds {
        let info = input.prev.as_ref().and_then(|p| {
            let (e, o, m) = element_of(&p.plan, t)?;
            Some((
                item_element(&p.plan, t, e),
                o.clone(),
                m.to_string(),
                p.plan.clone(),
            ))
        });
        let tm = match &info {
            Some((e, o, _, _)) => b.timing_slot(e, o, Phase::Exit),
            None => {
                let e = b.easing("cubicInOut");
                Some((Slot::new(0.0, b.base_ms, e), None))
            }
        };
        let Some((mut slot, kind)) = tm else { continue };
        let kind = kind.as_deref().map(exit_as_enter).unwrap_or("fadeIn");
        let fx = info
            .as_ref()
            .and_then(|(e, _, m, pl)| effect_of(kind, e, m, pl));
        let view = info.as_ref().map_or(0, |i| i.0.view);
        let at = first_of_view
            .get(&view)
            .copied()
            .or_else(|| first_of_view.values().min().copied())
            .unwrap_or(n);
        let geometric = matches!(
            fx,
            Some(Effect::Affine { .. } | Effect::Sweep | Effect::Grow | Effect::SectorZoom)
        );
        slot.alpha = if geometric { [1.0, 1.0] } else { [1.0, 0.0] };
        let id = b.slot(slot);
        for v in vis {
            let collapsed = fx.as_ref().and_then(|fx| transform(&v.prim, fx));
            let (from_p, to_p) = match collapsed {
                Some(c) if geometric && compatible(&v.prim, &c) => (Some(v.prim.clone()), c),
                _ => (None, v.prim.clone()),
            };
            st.extra.push((
                at,
                Some(key.clone()),
                AnimItem {
                    clip: v.clip,
                    alpha: v.alpha.clamp(0.0, 1.0),
                    to: to_p,
                    from: from_p,
                    slot: id,
                    s0: 0.0,
                    tag: 0,
                    tween: None,
                },
            ));
        }
    }
}

/// 系列点数变化（流式追加）：重叠部分按位置插值，新增点直接出现（termchart `frame` 的规则）。
fn stream_shift(old: &Prim, new: &Prim) -> Option<Prim> {
    let shift = |o: &[Pos2], n: &[Pos2]| -> Option<Vec<Pos2>> {
        if o.is_empty() || n.is_empty() || o.len() == n.len() {
            return None;
        }
        let offset = n.len().saturating_sub(o.len());
        Some(
            n.iter()
                .enumerate()
                .map(|(i, p)| {
                    i.checked_sub(offset)
                        .and_then(|j| o.get(j))
                        .copied()
                        .unwrap_or(*p)
                })
                .collect(),
        )
    };
    match (old, new) {
        (
            Prim::Stroke {
                pts: o, style: so, ..
            },
            Prim::Stroke { pts, closed, style },
        ) if so.dash.is_empty() && style.dash.is_empty() => Some(Prim::Stroke {
            pts: shift(o, pts)?,
            closed: *closed,
            style: LineStyle {
                width: so.width,
                color: so.color,
                dash: Vec::new(),
                cap: style.cap,
            },
        }),
        (
            Prim::Trail { pts: o, color, .. },
            Prim::Trail {
                pts, half_widths, ..
            },
        ) => Some(Prim::Trail {
            pts: shift(o, pts)?,
            half_widths: half_widths.clone(),
            color: *color,
        }),
        _ => None,
    }
}

#[cfg(test)]
#[path = "animate_test.rs"]
mod tests;
