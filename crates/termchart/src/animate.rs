//! 动画：G2 `src/animation` 的终端版。
//!
//! 插值发生在图元的几何与颜色上：数据更新时同 key 图元从旧几何过渡到新几何（morphing，
//! 点数不同的形状按周长重采样后再插值），新出现的图元按 enter 类型出现，消失的图元按 exit 类型退场。
//! 支持 G2 的全部类型：fadeIn / fadeOut、scaleInX / scaleInY / scaleOutX / scaleOutY、
//! zoomIn / zoomOut、growInX / growInY（裁剪式展开）、pathIn、waveIn、morphing；
//! 每个图元的类型、延迟、时长、缓动可以用通道（`enterType`、`enterDelay`、`enterDuration`、
//! `enterEasing`，update / exit 同理）单独指定，mark 的 `animate.{enter,update,exit}` 给默认值。
//!
//! 终端做法：几何按格量化，缩放 / 展开在格坐标里做（直角坐标）或在归一化空间里做（极坐标）；
//! 透明度变化用"从背景色过渡到目标色"表示（终端没有 alpha）。

/// 动画时长上限（毫秒）：一小时。spec 里的 `duration: 1e20` / `Infinity` 夹到这里，
/// 转 `Duration` 与 `Instant + Duration` 都不会溢出。
pub const MAX_DURATION_MS: f64 = 3.6e6;

/// 毫秒数 → `Duration`，夹到 `[0, MAX_DURATION_MS]`（NaN 当 0）。
pub fn duration_ms(ms: f64) -> std::time::Duration {
    let ms = if ms.is_nan() {
        0.0
    } else {
        ms.clamp(0.0, MAX_DURATION_MS)
    };
    std::time::Duration::from_secs_f64(ms / 1e3)
}

use crate::color::Rgb;
use crate::coord::CoordKind;
use crate::layout::Plan;
use crate::model::{Element, ViewPlan};
use crate::opts::Opt;
use crate::theme::Theme;
use std::collections::HashMap;
use std::sync::Arc;

/// 缓动：d3 / G2 的名字（`linear`、`cubicInOut`、`ease-in-out`、`easeOutBounce`、
/// `ease-out-elastic`、`cubic-bezier(a, b, c, d)`、`steps(n)`…）。未知名字按三次缓出。
pub fn ease(name: &str, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    let lower = name.trim().to_ascii_lowercase();
    if let Some(args) = lower
        .strip_prefix("cubic-bezier(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let v: Vec<f64> = args
            .split(',')
            .filter_map(|a| a.trim().parse().ok())
            .collect();
        if let [x1, y1, x2, y2] = v[..] {
            return cubic_bezier(x1, y1, x2, y2, t);
        }
    }
    if let Some(n) = lower
        .strip_prefix("steps(")
        .and_then(|s| s.split([',', ')']).next())
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|n| *n >= 1.0)
    {
        return (t * n).floor().min(n) / n;
    }
    // 统一名字：去掉 `ease` / `easing` 前缀和连字符，`InOut` 之类的方向放在最后。
    let key: String = lower
        .replace("easing", "")
        .replace("ease", "")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let (family, dir) = ["inout", "in", "out"]
        .iter()
        .find_map(|d| {
            if let Some(f) = key.strip_suffix(d) {
                Some((f.to_string(), *d))
            } else {
                key.strip_prefix(d).map(|f| (f.to_string(), *d))
            }
        })
        .unwrap_or((key.clone(), ""));
    let f_in = |t: f64| -> f64 {
        match family.as_str() {
            "linear" => t,
            "quad" => t * t,
            "cubic" | "" => t * t * t,
            "quart" => t.powi(4),
            "quint" => t.powi(5),
            "sin" | "sine" => 1.0 - (t * std::f64::consts::FRAC_PI_2).cos(),
            "exp" | "expo" => {
                if t <= 0.0 {
                    0.0
                } else {
                    2f64.powf(10.0 * t - 10.0)
                }
            }
            "circ" | "circle" => 1.0 - (1.0 - t * t).max(0.0).sqrt(),
            "back" => {
                let s = 1.70158;
                t * t * ((s + 1.0) * t - s)
            }
            "elastic" => {
                if t <= 0.0 || t >= 1.0 {
                    t
                } else {
                    let c = std::f64::consts::TAU / 3.0;
                    -(2f64.powf(10.0 * t - 10.0)) * ((t * 10.0 - 10.75) * c).sin()
                }
            }
            "bounce" => 1.0 - bounce_out(1.0 - t),
            _ => t * t * t,
        }
    };
    match (family.as_str(), dir) {
        ("linear", _) => t,
        // 只有 `ease`（CSS 默认）。
        ("", "") if key.is_empty() => cubic_bezier(0.25, 0.1, 0.25, 1.0, t),
        (_, "in") => f_in(t),
        (_, "inout") => {
            if t < 0.5 {
                f_in(2.0 * t) / 2.0
            } else {
                1.0 - f_in(2.0 - 2.0 * t) / 2.0
            }
        }
        // 缓出与未写方向的名字（`bounce`、`elastic`）：反过来的缓入。
        (_, "out") | ("bounce" | "elastic" | "back", "") => 1.0 - f_in(1.0 - t),
        // 未知名字：三次缓出。
        _ => 1.0 - (1.0 - t).powi(3),
    }
}

fn bounce_out(t: f64) -> f64 {
    let (n, d) = (7.5625, 2.75);
    if t < 1.0 / d {
        n * t * t
    } else if t < 2.0 / d {
        let t = t - 1.5 / d;
        n * t * t + 0.75
    } else if t < 2.5 / d {
        let t = t - 2.25 / d;
        n * t * t + 0.9375
    } else {
        let t = t - 2.625 / d;
        n * t * t + 0.984375
    }
}

/// CSS `cubic-bezier`：按 x 解出参数（二分），返回 y。
fn cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64, t: f64) -> f64 {
    let b = |p1: f64, p2: f64, s: f64| {
        3.0 * (1.0 - s) * (1.0 - s) * s * p1 + 3.0 * (1.0 - s) * s * s * p2 + s * s * s
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if b(x1, x2, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    b(y1, y2, (lo + hi) / 2.0)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        b
    } else {
        a + (b - a) * t
    }
}

/// 动画阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// 新出现的图元。
    Enter,
    /// 同 key 图元的更新。
    Update,
    /// 消失的图元。
    Exit,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Enter => "enter",
            Phase::Update => "update",
            Phase::Exit => "exit",
        }
    }
}

/// 某一阶段按图元覆盖的动画参数（来自 `enterType` / `enterDelay` / `enterDuration` /
/// `enterEasing` 等通道）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Override {
    /// 类型（`false` / 空串表示不动画）。
    pub kind: Option<Arc<str>>,
    /// 延迟（毫秒）。
    pub delay: Option<f64>,
    /// 时长（毫秒）。
    pub duration: Option<f64>,
    /// 缓动。
    pub easing: Option<Arc<str>>,
}

/// 一个图元三个阶段的覆盖参数。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ElementAnim {
    /// enter。
    pub enter: Override,
    /// update。
    pub update: Override,
    /// exit。
    pub exit: Override,
}

impl ElementAnim {
    fn of(&self, phase: Phase) -> &Override {
        match phase {
            Phase::Enter => &self.enter,
            Phase::Update => &self.update,
            Phase::Exit => &self.exit,
        }
    }
}

/// 一个图元某阶段的时间参数。
#[derive(Debug, Clone, PartialEq)]
pub struct Timing {
    /// 类型；`None` 表示用该阶段的默认效果。
    pub kind: Option<Arc<str>>,
    /// 关闭动画（`animate: false`、`animate.enter: false`、类型写成 `false`）。
    pub off: bool,
    /// 延迟（毫秒）。
    pub delay: f64,
    /// 时长（毫秒）；`None` 用整段动画的基准时长（spec 的 `animate.enter.duration` /
    /// `animate.update.duration`，见 [`Clock::base`]）。
    pub duration: Option<f64>,
    /// 缓动。
    pub easing: Arc<str>,
}

/// 图元在某阶段的时间参数：图元通道 > mark 的 `animate.<阶段>` > mark 的 `animate`（duration、
/// easing）> 默认。
pub fn timing(el: &Element, opts: &Opt, phase: Phase) -> Timing {
    let a = opts.get("animate");
    let p = a.get(phase.name());
    let o = el.anim.as_deref().map(|x| x.of(phase));
    let off_value = |v: &Opt| v.is_false() || v.str() == Some("");
    let kind = o
        .and_then(|o| o.kind.clone())
        .or_else(|| p.get("type").arc_str());
    let off = a.is_false()
        || p.is_false()
        || off_value(p.get("type"))
        || kind
            .as_deref()
            .is_some_and(|k| k.is_empty() || k == "false");
    let delay = o
        .and_then(|o| o.delay)
        .or_else(|| p.get("delay").num())
        .unwrap_or(0.0)
        .max(0.0);
    let duration = o
        .and_then(|o| o.duration)
        .or_else(|| p.get("duration").num())
        .or_else(|| {
            // exit 默认跟 update 一样长（数据更新时同时进行）。
            (phase == Phase::Exit)
                .then(|| a.at("update.duration").num())
                .flatten()
        })
        .or_else(|| a.get("duration").num())
        .map(|d| d.max(0.0));
    let easing = o
        .and_then(|o| o.easing.clone())
        .or_else(|| p.get("easing").arc_str())
        .or_else(|| {
            (phase == Phase::Exit)
                .then(|| a.at("update.easing").arc_str())
                .flatten()
        })
        .or_else(|| a.get("easing").arc_str())
        .unwrap_or_else(|| Arc::from(DEFAULT_EASING));
    Timing {
        kind,
        off,
        delay,
        duration,
        easing,
    }
}

impl Timing {
    /// 在动画开始后某一刻的进度（缓动后），`None` 表示已经结束（或不动画）。
    pub fn at(&self, clock: Clock) -> Option<f64> {
        if self.off || clock.progress >= 1.0 {
            return None;
        }
        let duration = self.duration.unwrap_or(clock.base);
        let raw = if duration <= 0.0 {
            if clock.elapsed >= self.delay {
                1.0
            } else {
                0.0
            }
        } else {
            ((clock.elapsed - self.delay) / duration).clamp(0.0, 1.0)
        };
        (raw < 1.0).then(|| ease(&self.easing, raw))
    }

    /// 结束时刻（毫秒）。
    pub fn end(&self, base: f64) -> f64 {
        if self.off {
            0.0
        } else {
            self.delay + self.duration.unwrap_or(base)
        }
    }
}

/// 动画时钟：开始后经过的毫秒数、按整段时长算的进度（坐标轴、标签用），以及没有单独指定
/// 时长的图元所用的基准时长。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clock {
    /// 开始后经过的毫秒数。
    pub elapsed: f64,
    /// 整段动画的进度（0..=1）；1 表示没有动画。
    pub progress: f64,
    /// 基准时长（毫秒）。
    pub base: f64,
}

impl Clock {
    /// 没有动画。
    pub const DONE: Clock = Clock {
        elapsed: f64::INFINITY,
        progress: 1.0,
        base: 0.0,
    };

    /// 按整段进度构造（测试、宿主自己算进度时用）：经过时间 = 进度 × 基准时长。
    pub fn at_progress(progress: f64, base: f64) -> Clock {
        Clock {
            elapsed: progress * base,
            progress,
            base,
        }
    }
}

/// 整段动画的时长（毫秒）：所有图元（新出现、更新、退场）结束时刻的最大值；没有单独指定时长的
/// 图元按 `base`。
pub fn extent(plan: &Plan, previous: Option<&Plan>, base: f64) -> f64 {
    let empty = Opt::default();
    // 借用 mark 选项（每个图元深拷贝一次整份 Opt 很慢）。
    fn opts_of<'a>(p: &'a Plan, e: &Element, empty: &'a Opt) -> &'a Opt {
        p.marks
            .get(e.view)
            .and_then(|m| m.get(e.mark))
            .map_or(empty, |(_, o, _)| o)
    }
    let mut end: f64 = 0.0;
    let keys: std::collections::HashSet<&Arc<str>> = match previous {
        Some(prev) => prev.elements.iter().map(|e| &e.key).collect(),
        None => Default::default(),
    };
    for el in &plan.elements {
        let phase = if previous.is_some() && keys.contains(&el.key) {
            Phase::Update
        } else {
            Phase::Enter
        };
        end = end.max(timing(el, opts_of(plan, el, &empty), phase).end(base));
    }
    if let Some(prev) = previous {
        let now: std::collections::HashSet<&Arc<str>> =
            plan.elements.iter().map(|e| &e.key).collect();
        for el in prev.elements.iter().filter(|e| !now.contains(&e.key)) {
            end = end.max(timing(el, opts_of(prev, el, &empty), Phase::Exit).end(base));
        }
    }
    end
}

/// enter 动画类型：显式配置 > mark 默认。终端默认：柱从基线长出、线沿路径画出、
/// 饼按角度扫开（比 G2 默认的淡入在终端里更看得出来）。
fn enter_type(mark_kind: &str, kind: CoordKind) -> &'static str {
    match mark_kind {
        "interval" if kind.theta => "waveIn",
        "interval" | "rect" | "cell" | "box" => {
            if kind.transposed {
                "growInX"
            } else {
                "growInY"
            }
        }
        "line" | "link" | "lineX" | "lineY" => "pathIn",
        "area" => "growInY",
        _ => "fadeIn",
    }
}

/// 图元退场（数据更新后不再存在的图元）。显式的 `animate.exit.type`（fadeOut、scaleOutX、
/// scaleOutY、zoomOut，或任何 enter 类型的逆过程）优先；默认是 enter 的逆过程——条缩回基线、
/// 线收回、其余淡出。
pub fn exit(
    el: &Element,
    clock: Clock,
    view: &ViewPlan,
    mark_kind: &str,
    opts: &Opt,
    theme: &Theme,
) -> Option<Element> {
    let tm = timing(el, opts, Phase::Exit);
    let t = tm.at(clock)?;
    let kind = tm
        .kind
        .as_deref()
        .map(exit_as_enter)
        .unwrap_or_else(|| enter_type(mark_kind, view.kind));
    effect(el, kind, 1.0 - t, view, mark_kind, theme)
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

/// 动画进行到某一刻时画面上的布局：`target` 的图元换成从 `from` 插值后的几何，
/// 离散坐标轴的刻度也换成插值位置。动画被新数据打断时，用它作为下一段动画的起点。
pub fn snapshot(target: &Plan, from: &Plan, clock: Clock) -> Plan {
    let mut out = target.clone();
    let previous: HashMap<&std::sync::Arc<str>, &Element> =
        from.elements.iter().map(|e| (&e.key, e)).collect();
    for el in &mut out.elements {
        let Some((_, opts, mark_kind)) = target.marks.get(el.view).and_then(|m| m.get(el.mark))
        else {
            continue;
        };
        let Some(view) = target.views.get(el.view) else {
            continue;
        };
        let theme = &target.themes[el.view];
        let prev = previous.get(&el.key).copied();
        let rebased =
            prev.and_then(|p| rebase(p, from.views.get(p.view)?, target.views.get(el.view)?));
        let prev = rebased.as_ref().or(prev);
        if let Some(a) = frame(el, prev, clock, view, mark_kind, opts, theme) {
            *el = a;
        }
    }
    for (vi, view) in out.views.iter_mut().enumerate() {
        if let Some(prev) = from.views.get(vi) {
            let t = view_ease(target, vi, clock.progress);
            interpolate_axes(view, prev, t);
        }
    }
    out
}

/// 默认 update 缓动：三次缓入缓出。终端里位置按格变化，缓出曲线会把大部分位移挤在前几帧，
/// 看起来像直接跳过去；对称的缓入缓出让换位、伸缩都有可见的过程。
const DEFAULT_EASING: &str = "cubicInOut";

/// 视图的缓动后进度（取第一个 mark 的 `animate.update.easing`）。
pub fn view_ease(plan: &Plan, view: usize, progress: f64) -> f64 {
    let easing = plan
        .marks
        .get(view)
        .and_then(|m| m.first())
        .and_then(|(_, o, _)| o.at("animate.update.easing").str())
        .unwrap_or(DEFAULT_EASING);
    ease(easing, progress)
}

/// 离散坐标轴（类别）的刻度跟着图元移动：同一类别从旧位置插值到新位置。
/// 连续轴的刻度是数值本身，不插值。
pub fn interpolate_axes(view: &mut crate::model::ViewPlan, prev: &crate::model::ViewPlan, t: f64) {
    for axis in &mut view.axes {
        let discrete = view
            .scales
            .get(axis.scale)
            .is_some_and(|s| s.kind.is_discrete());
        if !discrete {
            continue;
        }
        let Some(old) = prev.axes.iter().find(|a| a.position == axis.position) else {
            continue;
        };
        let old_pos: HashMap<std::sync::Arc<str>, f64> = old
            .ticks
            .iter()
            .map(|t| (t.value.to_key(), t.pos))
            .collect();
        for tick in &mut axis.ticks {
            if let Some(&p) = old_pos.get(&tick.value.to_key()) {
                tick.pos = lerp(p, tick.pos, t);
            }
        }
        // 不动的刻度排在前面：画的时候先占住自己的行，移动中的标签遇到占用的行就先不画。
        let rest: HashMap<std::sync::Arc<str>, f64> = old
            .ticks
            .iter()
            .map(|t| (t.value.to_key(), t.pos))
            .collect();
        let moving = |tick: &crate::model::Tick| {
            rest.get(&tick.value.to_key())
                .is_some_and(|&p| (p - tick.pos).abs() > 0.05)
        };
        axis.ticks.sort_by_key(|tick| moving(tick));
    }
}

/// 把上一份布局里的图元换算到新坐标系：直角坐标系在屏幕（格）空间里插值，
/// 否则绘图区大小变了（类别数变化、坐标轴变宽）时，没动的图元也会因为归一化坐标的含义变了而晃动。
/// 极坐标保留归一化空间（角度、半径插值更自然）。坐标系相同时返回 `None`。
pub fn rebase(
    prev: &Element,
    from: &crate::model::ViewPlan,
    to: &crate::model::ViewPlan,
) -> Option<Element> {
    if from.coord == to.coord || from.kind.polar || to.kind.polar {
        return None;
    }
    let mut out = prev.clone();
    for p in &mut out.norm {
        if p.0.is_finite() && p.1.is_finite() {
            *p = to.coord.invert(from.coord.map(*p));
        }
    }
    Some(out)
}

/// 数值标签的过渡文字：两段文字只有中间的数字不同（前后缀相同，例如 `12.5%` → `40.0%`）时，
/// 按 `t` 插值数字，小数位取两者中较多的；否则返回 `None`（直接显示新文字）。
pub fn tween_text(from: &str, to: &str, t: f64) -> Option<String> {
    if from == to || t >= 1.0 {
        return None;
    }
    let (p0, a, s0, d0) = split_number(from)?;
    let (p1, b, s1, d1) = split_number(to)?;
    if p0 != p1 || s0 != s1 {
        return None;
    }
    let digits = d0.max(d1);
    let v = lerp(a, b, t.clamp(0.0, 1.0));
    Some(format!("{p1}{v:.digits$}{s1}"))
}

/// 拆成 前缀、数字、后缀、小数位数。数字里有千分位等其他字符时不处理。
pub fn split_number(text: &str) -> Option<(&str, f64, &str, usize)> {
    let bytes = text.as_bytes();
    let start = bytes.iter().position(|b| b.is_ascii_digit())?;
    let start = if start > 0 && bytes[start - 1] == b'-' {
        start - 1
    } else {
        start
    };
    let mut end = start + 1;
    while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
        end += 1;
    }
    let num = &text[start..end];
    let rest = &text[end..];
    // 后面还有数字（例如日期、区间）：不是单个数值。
    if rest.bytes().any(|b| b.is_ascii_digit()) || rest.starts_with(',') {
        return None;
    }
    let value: f64 = num.parse().ok()?;
    let decimals = num.split_once('.').map_or(0, |(_, d)| d.len());
    Some((&text[..start], value, rest, decimals))
}

/// 计算动画中的图元；不需要变化时返回 `None`（直接用原图元）。
pub fn frame(
    el: &Element,
    previous: Option<&Element>,
    clock: Clock,
    view: &ViewPlan,
    mark_kind: &str,
    opts: &Opt,
    theme: &Theme,
) -> Option<Element> {
    let Some(prev) = previous else {
        let tm = timing(el, opts, Phase::Enter);
        let t = tm.at(clock)?;
        let kind = tm
            .kind
            .as_deref()
            .unwrap_or_else(|| enter_type(mark_kind, view.kind));
        return effect(el, kind, t, view, mark_kind, theme);
    };
    let tm = timing(el, opts, Phase::Update);
    let t = tm.at(clock)?;
    // update 写成 enter 类的效果（例如 fadeIn）：新几何按该效果出现，不从旧几何过渡。
    if let Some(kind) = tm.kind.as_deref().filter(|k| *k != "morphing") {
        return effect(el, kind, t, view, mark_kind, theme);
    }
    if prev.norm.len() == el.norm.len() {
        let mut out = el.clone();
        out.norm = el
            .norm
            .iter()
            .zip(&prev.norm)
            .map(|(n, p)| (lerp(p.0, n.0, t), lerp(p.1, n.1, t)))
            .collect();
        out.color = prev.color.lerp(el.color, t);
        out.size = lerp(prev.size, el.size, t);
        return Some(out);
    }
    if !el.series.is_empty() && !prev.norm.is_empty() && !prev.series.is_empty() {
        // 系列点数变化（流式追加）：重叠部分按位置插值，新增点直接出现。
        let mut out = el.clone();
        let offset = el.norm.len().saturating_sub(prev.norm.len());
        for (i, p) in out.norm.iter_mut().enumerate() {
            if let Some(old) = i.checked_sub(offset).and_then(|j| prev.norm.get(j)) {
                *p = (lerp(old.0, p.0, t), lerp(old.1, p.1, t));
            }
        }
        return Some(out);
    }
    if prev.norm.is_empty() || el.norm.is_empty() {
        return None;
    }
    // 形状不同（点数不同，例如点变成柱、扇形变成条）：两边按周长重采样到同样的点数再插值
    // （G2 morphing 的路径插值）。
    let n = prev.norm.len().max(el.norm.len());
    let (from, to) = (resample(&prev.norm, n), resample(&el.norm, n));
    let mut out = el.clone();
    out.norm = from
        .iter()
        .zip(&to)
        .map(|(p, q)| (lerp(p.0, q.0, t), lerp(p.1, q.1, t)))
        .collect();
    out.series.clear();
    out.color = prev.color.lerp(el.color, t);
    Some(out)
}

/// 把点列按周长（闭合多边形）均匀重采样成 `n` 个点；只有一个点时重复它。
pub fn resample(points: &[(f64, f64)], n: usize) -> Vec<(f64, f64)> {
    let valid: Vec<(f64, f64)> = points
        .iter()
        .copied()
        .filter(|p| p.0.is_finite() && p.1.is_finite())
        .collect();
    if valid.len() <= 1 || n <= 1 {
        let k = valid.len().max(1) as f64;
        let c = (
            valid.iter().map(|p| p.0).sum::<f64>() / k,
            valid.iter().map(|p| p.1).sum::<f64>() / k,
        );
        return vec![c; n.max(1)];
    }
    if valid.len() == n {
        return valid;
    }
    let m = valid.len();
    let seg = |i: usize| {
        let (a, b) = (valid[i], valid[(i + 1) % m]);
        ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
    };
    let total: f64 = (0..m).map(seg).sum();
    if total <= 1e-12 {
        return vec![valid[0]; n];
    }
    let step = total / n as f64;
    let mut out = Vec::with_capacity(n);
    let (mut i, mut acc) = (0, 0.0);
    for k in 0..n {
        let target = k as f64 * step;
        while i < m - 1 && acc + seg(i) < target {
            acc += seg(i);
            i += 1;
        }
        let s = seg(i).max(1e-12);
        let f = ((target - acc) / s).clamp(0.0, 1.0);
        let (a, b) = (valid[i], valid[(i + 1) % m]);
        out.push((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f));
    }
    out
}

/// 折线 / 路径类 mark：按"开放折线"处理（其余是闭合的区域）。
fn is_path(mark_kind: &str, el: &Element) -> bool {
    matches!(
        mark_kind,
        "line" | "link" | "lineX" | "lineY" | "trail" | "line3D" | "connector" | "vector"
    ) || (!el.series.is_empty() && mark_kind != "area")
}

/// 按某个 enter 效果画出进度 `t`（0 为刚出现 / 已退场，1 为完整）时的图元。
fn effect(
    el: &Element,
    kind: &str,
    t: f64,
    view: &ViewPlan,
    mark_kind: &str,
    theme: &Theme,
) -> Option<Element> {
    let mut out = el.clone();
    let coord_kind = view.kind;
    match kind {
        "none" => return None,
        "growInY" | "scaleInY"
            if out.norm.len() >= 4 && mark_kind != "area" && !is_path(mark_kind, el) =>
        {
            // 柱：顶边（点 0、1）从基线（点 2、3 的 y）长出来。极坐标里同一几何：
            // theta 的 y 是角度（扇形从起始角扫开）、polar 的 y 是半径。
            let base = (out.norm[2].1, out.norm[3].1);
            out.norm[0].1 = lerp(base.0, el.norm[0].1, t);
            out.norm[1].1 = lerp(base.1, el.norm[1].1, t);
        }
        "growInX" | "scaleInX"
            if out.norm.len() >= 4
                && (coord_kind.transposed || coord_kind.polar)
                && mark_kind != "area"
                && !is_path(mark_kind, el) =>
        {
            // 条（转置）：同一归一化几何，长的是 y（屏幕上从左边长出）。
            let base = (out.norm[2].1, out.norm[3].1);
            out.norm[0].1 = lerp(base.0, el.norm[0].1, t);
            out.norm[1].1 = lerp(base.1, el.norm[1].1, t);
        }
        "growInY" | "scaleInY" if mark_kind == "area" && out.norm.len() >= 2 => {
            let n = out.norm.len() / 2;
            for i in 0..n {
                let base = el.norm[n + i].1;
                out.norm[i].1 = lerp(base, el.norm[i].1, t);
            }
        }
        "growInX" | "growInY" if !coord_kind.polar => {
            // 裁剪式展开（G2 用裁剪路径）：只露出包围盒里从左（x）/ 从下（y）展开的一段。
            reveal(&mut out, view, kind == "growInX", t, mark_kind)?;
        }
        "scaleInX" | "scaleInY" | "waveIn" if !coord_kind.polar => {
            // 在屏幕上沿一个方向压扁：scaleInX 以左边为轴（转置时以底边），scaleInY 以底边为轴
            // （转置时以左边）。非极坐标的 waveIn 同 scaleInX（G2）。
            let horizontal = (kind != "scaleInY") != coord_kind.transposed;
            squash(&mut out, view, horizontal, t);
        }
        "waveIn" if out.norm.len() >= 4 => {
            // 扇形从自己的起始角扫到终止角（G2 waveIn：每个扇形同时展开自己那一段）。
            let angle_is_y = coord_kind.theta || coord_kind.transposed;
            if angle_is_y {
                let base = (out.norm[2].1, out.norm[3].1);
                out.norm[0].1 = lerp(base.0, el.norm[0].1, t);
                out.norm[1].1 = lerp(base.1, el.norm[1].1, t);
            } else {
                let x0 = out.norm.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
                for p in &mut out.norm {
                    p.0 = x0 + (p.0 - x0) * t;
                }
            }
        }
        "pathIn" if out.norm.len() >= 2 => {
            // 沿路径画出：按长度截断，最后一段按比例画到一半（不按点数跳）。
            let pts = &el.norm;
            let len = |i: usize| {
                let (a, b) = (pts[i], pts[i + 1]);
                if a.0.is_finite() && b.0.is_finite() {
                    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
                } else {
                    0.0
                }
            };
            let total: f64 = (0..pts.len() - 1).map(len).sum();
            let target = total * t;
            let (mut acc, mut keep) = (0.0, 1);
            let mut tail = None;
            for i in 0..pts.len() - 1 {
                let l = len(i);
                if acc + l <= target {
                    acc += l;
                    keep = i + 2;
                } else {
                    let f = if l > 0.0 { (target - acc) / l } else { 0.0 };
                    let (a, b) = (pts[i], pts[i + 1]);
                    tail = Some((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f));
                    keep = i + 1;
                    break;
                }
            }
            out.norm.truncate(keep.max(1));
            out.series.truncate(keep.max(1));
            if let Some(p) = tail {
                out.norm.push(p);
                if let Some(&r) = el.series.get(out.norm.len() - 1) {
                    out.series.push(r);
                }
            }
            if !el.z.is_empty() {
                out.z.truncate(out.norm.len());
            }
        }
        "zoomIn" | "scaleIn" => {
            let cx = out.norm.iter().map(|p| p.0).sum::<f64>() / out.norm.len().max(1) as f64;
            let cy = out.norm.iter().map(|p| p.1).sum::<f64>() / out.norm.len().max(1) as f64;
            for p in &mut out.norm {
                *p = (cx + (p.0 - cx) * t, cy + (p.1 - cy) * t);
            }
            // 点、符号：半径一起缩放。
            out.size = el.size * t;
            if out.norm.len() == 1 {
                out.color = fade(theme, el.color, t);
            }
        }
        _ => {
            // fadeIn（以及没有几何可变的情况）：从背景色渐变到目标色（背景未知时从灰色）。
            out.color = fade(theme, el.color, t);
        }
    }
    Some(out)
}

/// 透明度 `t` 的近似：从背景色（未知时从深灰）过渡到目标色。
fn fade(theme: &Theme, color: Rgb, t: f64) -> Rgb {
    theme.background.unwrap_or(Rgb(60, 60, 60)).lerp(color, t)
}

/// 在屏幕（格坐标）上把图元沿一个方向压扁：横向以包围盒左边为轴，纵向以底边为轴。
fn squash(el: &mut Element, view: &ViewPlan, horizontal: bool, t: f64) {
    let pts: Vec<(f64, f64)> = el.norm.iter().map(|&p| view.coord.map(p)).collect();
    let finite = || pts.iter().filter(|p| p.0.is_finite() && p.1.is_finite());
    let left = finite().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let bottom = finite().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    if !left.is_finite() {
        return;
    }
    if pts.len() == 1 {
        el.size *= t;
        return;
    }
    el.norm = pts
        .iter()
        .map(|&(x, y)| {
            let q = if horizontal {
                (left + (x - left) * t, y)
            } else {
                (x, bottom + (y - bottom) * t)
            };
            view.coord.invert(q)
        })
        .collect();
}

/// 裁剪式展开：只保留屏幕包围盒里从左边（`horizontal`）或底边展开到比例 `t` 的部分。
/// 折线按截断点插值；面积按 x 截断上下两条边；闭合多边形（柱、区域）用半平面裁剪。
fn reveal(
    el: &mut Element,
    view: &ViewPlan,
    horizontal: bool,
    t: f64,
    mark_kind: &str,
) -> Option<()> {
    let pts: Vec<(f64, f64)> = el.norm.iter().map(|&p| view.coord.map(p)).collect();
    let finite: Vec<&(f64, f64)> = pts
        .iter()
        .filter(|p| p.0.is_finite() && p.1.is_finite())
        .collect();
    if finite.is_empty() {
        return Some(());
    }
    let (x0, x1) = finite
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| {
            (a.0.min(p.0), a.1.max(p.0))
        });
    let (y0, y1) = finite
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| {
            (a.0.min(p.1), a.1.max(p.1))
        });
    if pts.len() == 1 {
        // 单点：到达时出现。
        return (t >= 0.5).then_some(());
    }
    // 保留区域：横向 x ≤ cut，纵向 y ≥ cut（从底边往上）。
    let cut = if horizontal {
        x0 + (x1 - x0) * t
    } else {
        y1 - (y1 - y0) * t
    };
    let inside = |p: (f64, f64)| if horizontal { p.0 <= cut } else { p.1 >= cut };
    let cross = |a: (f64, f64), b: (f64, f64)| {
        let f = if horizontal {
            (cut - a.0) / (b.0 - a.0)
        } else {
            (cut - a.1) / (b.1 - a.1)
        };
        let f = if f.is_finite() {
            f.clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
    };
    let back = |v: Vec<(f64, f64)>| -> Vec<(f64, f64)> {
        v.into_iter().map(|p| view.coord.invert(p)).collect()
    };
    if mark_kind == "area" && pts.len().is_multiple_of(2) && horizontal {
        // 面积：上边（前一半）与下边（后一半）一一对应，按 x 截断两边。
        let n = pts.len() / 2;
        let (mut upper, mut lower) = (Vec::new(), Vec::new());
        for i in 0..n {
            if inside(pts[i]) {
                upper.push(pts[i]);
                lower.push(pts[n + i]);
            } else {
                if i > 0 && inside(pts[i - 1]) {
                    upper.push(cross(pts[i - 1], pts[i]));
                    lower.push(cross(pts[n + i - 1], pts[n + i]));
                }
                break;
            }
        }
        if upper.is_empty() {
            return None;
        }
        upper.extend(lower);
        el.norm = back(upper);
        el.series.truncate(el.norm.len() / 2);
        return Some(());
    }
    if is_path(mark_kind, el) {
        let mut kept = Vec::new();
        for (i, &p) in pts.iter().enumerate() {
            if inside(p) {
                kept.push(p);
            } else {
                if i > 0 && inside(pts[i - 1]) {
                    kept.push(cross(pts[i - 1], p));
                }
                if horizontal {
                    break;
                }
            }
        }
        if kept.is_empty() {
            return None;
        }
        el.series.truncate(kept.len());
        el.norm = back(kept);
        return Some(());
    }
    // 闭合多边形：Sutherland–Hodgman 半平面裁剪。
    let mut out = Vec::with_capacity(pts.len() + 2);
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        match (inside(a), inside(b)) {
            (true, true) => out.push(b),
            (true, false) => out.push(cross(a, b)),
            (false, true) => {
                out.push(cross(a, b));
                out.push(b);
            }
            (false, false) => {}
        }
    }
    if out.len() < 3 {
        return None;
    }
    // 柱等 4 点图元的绘制依赖点数：裁剪结果仍是矩形时保持 4 个点。
    if el.norm.len() == 4 && out.len() != 4 {
        out = resample(&out, 4);
    }
    el.norm = back(out);
    Some(())
}

#[cfg(test)]
#[path = "animate_test.rs"]
mod tests;
