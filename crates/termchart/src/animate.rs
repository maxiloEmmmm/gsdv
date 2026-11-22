//! 动画：终端能表达的那部分（G2 `src/animation` 的终端版）。
//!
//! 插值发生在图元的归一化几何与颜色上：数据更新时同 key 图元从旧几何过渡到新几何（morph），
//! 新出现的图元按 enter 类型长出来（growInY、pathIn、waveIn、fadeIn、zoomIn…）。

use crate::color::Rgb;
use crate::coord::CoordKind;
use crate::layout::Plan;
use crate::model::Element;
use crate::opts::Opt;
use crate::theme::Theme;
use std::collections::HashMap;

/// 缓动。
pub fn ease(name: &str, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match name {
        "linear" => t,
        "easeQuadIn" | "quadIn" => t * t,
        "easeQuadOut" | "quadOut" => t * (2.0 - t),
        "easeCubicIn" | "cubicIn" => t * t * t,
        "easeCubicInOut" | "cubicInOut" => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
            }
        }
        "easeCubicOut" | "cubicOut" => 1.0 - (1.0 - t).powi(3),
        "easeQuadInOut" | "quadInOut" => {
            if t < 0.5 {
                2.0 * t * t
            } else {
                -1.0 + (4.0 - 2.0 * t) * t
            }
        }
        // 未知名字：三次缓出。
        _ => 1.0 - (1.0 - t).powi(3),
    }
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        b
    } else {
        a + (b - a) * t
    }
}

/// enter 动画类型：显式配置 > mark 默认。
fn enter_type<'a>(mark_kind: &str, opts: &'a Opt, kind: CoordKind) -> &'a str {
    if let Some(t) = opts.at("animate.enter.type").str() {
        return t;
    }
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

/// 图元退场（数据更新后不再存在的图元）：enter 的逆过程——条缩回基线、线收回、其余淡出。
pub fn exit(
    el: &Element,
    progress: f64,
    kind: CoordKind,
    mark_kind: &str,
    opts: &Opt,
    theme: &Theme,
) -> Option<Element> {
    if progress >= 1.0 || opts.get("animate").is_false() || opts.at("animate.exit").is_false() {
        return None;
    }
    let easing = opts
        .at("animate.update.easing")
        .str()
        .unwrap_or(DEFAULT_EASING);
    enter(
        el,
        1.0 - ease(easing, progress),
        kind,
        mark_kind,
        opts,
        theme,
    )
}

/// 动画进行到 `progress` 时画面上的布局：`target` 的图元换成从 `from` 插值后的几何，
/// 离散坐标轴的刻度也换成插值位置。动画被新数据打断时，用它作为下一段动画的起点。
pub fn snapshot(target: &Plan, from: &Plan, progress: f64) -> Plan {
    let mut out = target.clone();
    let previous: HashMap<&std::sync::Arc<str>, &Element> =
        from.elements.iter().map(|e| (&e.key, e)).collect();
    for el in &mut out.elements {
        let Some((_, opts, mark_kind)) = target.marks.get(el.view).and_then(|m| m.get(el.mark))
        else {
            continue;
        };
        let kind = target.views[el.view].kind;
        let theme = &target.themes[el.view];
        let prev = previous.get(&el.key).copied();
        let rebased =
            prev.and_then(|p| rebase(p, from.views.get(p.view)?, target.views.get(el.view)?));
        let prev = rebased.as_ref().or(prev);
        if let Some(a) = frame(el, prev, progress, kind, mark_kind, opts, theme) {
            *el = a;
        }
    }
    for (vi, view) in out.views.iter_mut().enumerate() {
        if let Some(prev) = from.views.get(vi) {
            let t = view_ease(target, vi, progress);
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
fn split_number(text: &str) -> Option<(&str, f64, &str, usize)> {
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
    progress: f64,
    kind: CoordKind,
    mark_kind: &str,
    opts: &Opt,
    theme: &Theme,
) -> Option<Element> {
    if progress >= 1.0 || opts.get("animate").is_false() {
        return None;
    }
    let easing = opts
        .at("animate.update.easing")
        .str()
        .unwrap_or(DEFAULT_EASING);
    let t = ease(easing, progress);
    match previous {
        Some(prev) if prev.norm.len() == el.norm.len() => {
            if opts.at("animate.update").is_false() {
                return None;
            }
            let mut out = el.clone();
            out.norm = el
                .norm
                .iter()
                .zip(&prev.norm)
                .map(|(n, p)| (lerp(p.0, n.0, t), lerp(p.1, n.1, t)))
                .collect();
            out.color = prev.color.lerp(el.color, t);
            Some(out)
        }
        Some(prev) if !el.series.is_empty() && !prev.norm.is_empty() => {
            // 系列点数变化（流式追加）：重叠部分按位置插值，新增点直接出现。
            let mut out = el.clone();
            let offset = el.norm.len().saturating_sub(prev.norm.len());
            for (i, p) in out.norm.iter_mut().enumerate() {
                if let Some(old) = i.checked_sub(offset).and_then(|j| prev.norm.get(j)) {
                    *p = (lerp(old.0, p.0, t), lerp(old.1, p.1, t));
                }
            }
            Some(out)
        }
        Some(_) => None,
        None => enter(el, t, kind, mark_kind, opts, theme),
    }
}

fn enter(
    el: &Element,
    t: f64,
    kind: CoordKind,
    mark_kind: &str,
    opts: &Opt,
    theme: &Theme,
) -> Option<Element> {
    if opts.at("animate.enter").is_false() {
        return None;
    }
    let mut out = el.clone();
    match enter_type(mark_kind, opts, kind) {
        "growInY" | "scaleInY" if out.norm.len() >= 4 && mark_kind != "area" => {
            // 柱：顶边（点 0、1）从基线（点 2、3 的 y）长出来。
            let base = (out.norm[2].1, out.norm[3].1);
            out.norm[0].1 = lerp(base.0, el.norm[0].1, t);
            out.norm[1].1 = lerp(base.1, el.norm[1].1, t);
        }
        "growInX" | "scaleInX" if out.norm.len() >= 4 => {
            // 条（转置）与玫瑰：同一归一化几何，长的是 y。
            let base = (out.norm[2].1, out.norm[3].1);
            out.norm[0].1 = lerp(base.0, el.norm[0].1, t);
            out.norm[1].1 = lerp(base.1, el.norm[1].1, t);
        }
        "growInY" | "scaleInY" if mark_kind == "area" => {
            let n = out.norm.len() / 2;
            for i in 0..n {
                let base = el.norm[n + i].1;
                out.norm[i].1 = lerp(base, el.norm[i].1, t);
            }
        }
        "pathIn" => {
            let n = out.norm.len();
            let keep = ((n as f64 * t).ceil() as usize).clamp(1, n);
            out.norm.truncate(keep);
            out.series.truncate(keep);
        }
        "waveIn" if out.norm.len() >= 4 => {
            // 扇形按角度扫开：角度对应 y（theta）或 x（polar），从起点按进度收缩。
            if kind.theta || kind.transposed {
                for p in &mut out.norm {
                    p.1 = 1.0 - (1.0 - p.1) * t;
                }
            } else {
                for p in &mut out.norm {
                    p.0 *= t;
                }
            }
        }
        "zoomIn" | "scaleIn" => {
            let cx = out.norm.iter().map(|p| p.0).sum::<f64>() / out.norm.len().max(1) as f64;
            let cy = out.norm.iter().map(|p| p.1).sum::<f64>() / out.norm.len().max(1) as f64;
            for p in &mut out.norm {
                *p = (cx + (p.0 - cx) * t, cy + (p.1 - cy) * t);
            }
        }
        _ => {
            // fadeIn：从背景色渐变到目标色（背景未知时从灰色）。
            let from = theme.background.unwrap_or(Rgb(60, 60, 60));
            out.color = from.lerp(el.color, t);
        }
    }
    Some(out)
}

#[cfg(test)]
#[path = "animate_test.rs"]
mod tests;
