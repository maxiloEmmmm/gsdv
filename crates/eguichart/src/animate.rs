//! G2 动画（`src/animation`）：enter（scaleInX / scaleInY / growInX / growInY / zoomIn / fadeIn /
//! pathIn / waveIn）、update（morphing：同 key 图元的几何与颜色插值）、exit（fadeOut / scaleOut* /
//! zoomOut）。插值在归一化几何上做，再经坐标系映射回像素——直角、极坐标都成立。
//!
//! 时钟归宿主：动画进度由 `now` 算出，`next_frame` 告诉宿主何时再画。

use crate::plan::Plan;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use termchart::model::Element;
use termchart::opts::Opt;

/// CSS `cubic-bezier` 缓动（G2 默认 `ease`）。
fn cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64, t: f64) -> f64 {
    // 先由 x 解出参数 s（牛顿迭代 + 二分），再求 y。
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

/// 一帧动画后的图元。
pub struct Frame {
    /// 与 `plan.elements` 同序（插值后）。
    pub elements: Vec<Element>,
    /// 每个图元的整体不透明度。
    pub alpha: Vec<f32>,
}

struct Running {
    start: Instant,
    /// 每个图元的（延迟，时长，类型）。
    from: Option<Arc<Plan>>,
    enter: bool,
    end: Instant,
}

/// 动画状态（`Chart` 持有）。
pub struct Anim {
    /// 默认时长（G2 主题 300ms）。
    pub default_duration: Duration,
    running: Option<Running>,
}

impl Default for Anim {
    fn default() -> Self {
        Anim {
            default_duration: Duration::from_millis(300),
            running: None,
        }
    }
}

fn timing(opts: &Opt, phase: &str, default: Duration) -> (Duration, Duration, String) {
    let a = opts.get("animate");
    let o = a.get(phase);
    let dur = o
        .get("duration")
        .num()
        .or_else(|| a.get("duration").num())
        .map_or(default, |ms| Duration::from_millis(ms.max(0.0) as u64));
    let delay = o.get("delay").num().map_or(Duration::ZERO, |ms| {
        Duration::from_millis(ms.max(0.0) as u64)
    });
    let easing = o
        .get("easing")
        .str()
        .or_else(|| a.get("easing").str())
        .unwrap_or("ease")
        .to_string();
    (delay, dur, easing)
}

/// mark 的默认 enter 动画（G2 各 shape 的 `defaultEnterAnimation`）。
fn enter_type<'a>(kind: &str, opts: &'a Opt, plan: &Plan, view: usize) -> &'a str {
    if let Some(t) = opts.at("animate.enter.type").str() {
        return t;
    }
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
        "line" | "link" | "lineX" | "lineY" | "trail" | "connector" => "pathIn",
        "area" => "pathIn",
        _ => "fadeIn",
    }
}

impl Anim {
    /// 开始 enter 动画。
    pub fn enter(&mut self, plan: &Plan, now: Instant) {
        let end = now + self.longest(plan, "enter");
        self.running = Some(Running {
            start: now,
            from: None,
            enter: true,
            end,
        });
    }

    /// 开始 update 动画（同 key 图元从旧几何过渡到新几何，新图元按 enter 出现）。
    pub fn update(&mut self, old: &Arc<Plan>, plan: &Plan, now: Instant) {
        let end = now + self.longest(plan, "update");
        self.running = Some(Running {
            start: now,
            from: Some(old.clone()),
            enter: false,
            end,
        });
    }

    fn longest(&self, plan: &Plan, phase: &str) -> Duration {
        let mut d = Duration::ZERO;
        for marks in &plan.marks {
            for (_, opts, _) in marks {
                if opts.get("animate").is_false() || opts.at("animate").get(phase).is_false() {
                    continue;
                }
                let (delay, dur, _) = timing(opts, phase, self.default_duration);
                d = d.max(delay + dur);
            }
        }
        d
    }

    /// 下一帧时间：动画进行中时是"立即"（`now`）。实际节奏由宿主的帧上限决定（gsdv 是 uiloop 的
    /// `max_frame_rate`，`EguiFrames::begin_ui` 等到帧时间才画），这里不再固定 8 ms。
    pub fn next_frame(&self, now: Instant) -> Option<Instant> {
        let r = self.running.as_ref()?;
        (now < r.end).then_some(now)
    }

    /// 当前帧；动画结束或没有动画时为 `None`。
    pub fn frame(&self, plan: &Plan, now: Instant) -> Option<Frame> {
        let r = self.running.as_ref()?;
        if now >= r.end {
            return None;
        }
        let elapsed = now.saturating_duration_since(r.start);
        let previous: HashMap<&str, &Element> = r
            .from
            .as_ref()
            .map(|p| p.elements.iter().map(|e| (&*e.key, e)).collect())
            .unwrap_or_default();
        let mut elements = Vec::with_capacity(plan.elements.len());
        let mut alpha = Vec::with_capacity(plan.elements.len());
        for el in &plan.elements {
            let Some((opts, kind)) = plan.mark_of(el) else {
                elements.push(el.clone());
                alpha.push(1.0);
                continue;
            };
            let phase = if r.enter || !previous.contains_key(&*el.key) {
                "enter"
            } else {
                "update"
            };
            if opts.get("animate").is_false() || opts.at("animate").get(phase).is_false() {
                elements.push(el.clone());
                alpha.push(1.0);
                continue;
            }
            let (delay, dur, easing) = timing(opts, phase, self.default_duration);
            let raw = if elapsed <= delay {
                0.0
            } else if dur.is_zero() {
                1.0
            } else {
                ((elapsed - delay).as_secs_f64() / dur.as_secs_f64()).min(1.0)
            };
            let t = ease(&easing, raw);
            let (e, a) = match previous.get(&*el.key) {
                Some(prev) if !r.enter => morph(el, prev, t),
                _ => enter_frame(el, t, enter_type(kind, opts, plan, el.view), plan),
            };
            let mut e = e;
            remap(&mut e, plan);
            elements.push(e);
            alpha.push(a);
        }
        Some(Frame { elements, alpha })
    }
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        b
    } else {
        a + (b - a) * t
    }
}

/// 归一化几何改了之后重新映射到像素。
fn remap(el: &mut Element, plan: &Plan) {
    let coord = &plan.views[el.view].coord;
    el.points = el.norm.iter().map(|&p| coord.map(p)).collect();
}

fn morph(el: &Element, prev: &Element, t: f64) -> (Element, f32) {
    let mut out = el.clone();
    if prev.norm.len() == el.norm.len() {
        out.norm = el
            .norm
            .iter()
            .zip(&prev.norm)
            .map(|(n, p)| (lerp(p.0, n.0, t), lerp(p.1, n.1, t)))
            .collect();
    } else if !el.series.is_empty() && !prev.norm.is_empty() {
        // 系列点数变化（流式追加）：重叠部分按位置插值。
        let offset = el.norm.len().saturating_sub(prev.norm.len());
        for (i, p) in out.norm.iter_mut().enumerate() {
            if let Some(old) = i.checked_sub(offset).and_then(|j| prev.norm.get(j)) {
                *p = (lerp(old.0, p.0, t), lerp(old.1, p.1, t));
            }
        }
    }
    out.color = prev.color.lerp(el.color, t);
    out.size = lerp(prev.size, el.size, t);
    (out, 1.0)
}

fn enter_frame(el: &Element, t: f64, kind: &str, plan: &Plan) -> (Element, f32) {
    let mut out = el.clone();
    let n = out.norm.len();
    let view = &plan.views[el.view];
    match kind {
        "scaleInY" | "growInY" if n >= 4 && !el.norm.is_empty() => {
            // 柱：值端（点 0、1）从基线（点 2、3）长出来。
            if el.series.is_empty() {
                let base = (el.norm[2].1, el.norm[3].1);
                out.norm[0].1 = lerp(base.0, el.norm[0].1, t);
                out.norm[1].1 = lerp(base.1, el.norm[1].1, t);
            } else {
                let half = n / 2;
                for i in 0..half {
                    out.norm[i].1 = lerp(el.norm[half + i].1, el.norm[i].1, t);
                }
            }
        }
        "scaleInX" | "growInX" if n >= 4 => {
            if el.series.is_empty() {
                let base = (el.norm[2].1, el.norm[3].1);
                out.norm[0].1 = lerp(base.0, el.norm[0].1, t);
                out.norm[1].1 = lerp(base.1, el.norm[1].1, t);
            } else {
                for p in &mut out.norm {
                    p.0 *= t;
                }
            }
        }
        "scaleInY" | "growInY" => {
            for p in &mut out.norm {
                p.1 = lerp(1.0, p.1, t);
            }
        }
        "pathIn" => {
            // 按路径长度画出（像素长度）。
            let half = if &*el.shape == "area" || el.norm.len() == el.series.len() * 2 {
                n / 2
            } else {
                n
            };
            let pts: Vec<(f64, f64)> = el.norm[..half].iter().map(|&p| view.coord.map(p)).collect();
            let total: f64 = pts
                .windows(2)
                .map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt())
                .filter(|d| d.is_finite())
                .sum();
            let target = total * t;
            let mut acc = 0.0;
            let mut keep = half;
            for (i, w) in pts.windows(2).enumerate() {
                let d = ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
                if !d.is_finite() {
                    continue;
                }
                if acc + d >= target {
                    let f = ((target - acc) / d.max(1e-9)).clamp(0.0, 1.0);
                    let a = el.norm[i];
                    let b = el.norm[i + 1];
                    keep = i + 2;
                    // 最后一点截在中途。
                    let cut = (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
                    if half == n {
                        out.norm.truncate(keep);
                        out.norm[keep - 1] = cut;
                        out.series.truncate(keep.min(out.series.len()));
                    } else {
                        let mut top: Vec<(f64, f64)> = el.norm[..keep].to_vec();
                        top[keep - 1] = cut;
                        let mut bottom: Vec<(f64, f64)> = el.norm[half..half + keep].to_vec();
                        let bb = (
                            bottom[keep - 2].0 + (bottom[keep - 1].0 - bottom[keep - 2].0) * f,
                            bottom[keep - 2].1 + (bottom[keep - 1].1 - bottom[keep - 2].1) * f,
                        );
                        bottom[keep - 1] = bb;
                        top.extend(bottom);
                        out.norm = top;
                        out.series.truncate(keep.min(out.series.len()));
                    }
                    break;
                }
                acc += d;
            }
            let _ = keep;
        }
        "waveIn" if n >= 2 => {
            if view.kind.theta || view.kind.transposed {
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
            let cx = el.norm.iter().map(|p| p.0).sum::<f64>() / n.max(1) as f64;
            let cy = el.norm.iter().map(|p| p.1).sum::<f64>() / n.max(1) as f64;
            for p in &mut out.norm {
                *p = (cx + (p.0 - cx) * t, cy + (p.1 - cy) * t);
            }
            out.size = el.size * t;
        }
        _ => return (out, t as f32),
    }
    (out, 1.0)
}
