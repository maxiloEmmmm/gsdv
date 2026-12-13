//! [`crate::motion::Ease`] 的实现：缓动名解析与求值，照 G（`@antv/g` 6.x 的 `parseEasingFunction`、
//! `EasingFunctions`、`bezier`、`step`）逐式移植。G2 与 G6 都把 `easing` 原样交给 G，所以这里就是两者的语义。
//!
//! 解析顺序（同 G）：
//! 1. 名字里有 `cubic-bezier(x1, y1, x2, y2)` → 贝塞尔（x 越界时 G 抛错，这里 `None`）；
//! 2. 有 `steps(n)` / `steps(n, start|middle|end)` → 台阶；
//! 3. 否则规范化后查表：驼峰转连字符（`easeInSine` → `ease-in-sine`）、去掉开头的 `ease-`、去掉括号参数、小写。
//!    表里有 `linear`、`ease`、`steps`（10 级）、`step-start`、`step-end`、`in` / `out` / `in-out` / `out-in`
//!    （以 `cubic-bezier(0.42, 0, 1, 1)` 为缓入拼出）、`{in,out,in-out,out-in}-{sine,quad,cubic,quart,quint,expo,
//!    circ,back,elastic,bounce}`、`spring`、`spring-{in,out,in-out,out-in}`。表里没有的（d3 名 `cubicInOut`、
//!    只写族的 `ease-cubic`、拼错的 `easing-out-bounce`）G 用 `linear`，这里返回 `None` 交给调用方。
//!
//! 与 G 的出入：名字先去掉首尾空白（G 遇到开头的空白会落到 `linear`）；括号参数（elastic 的振幅、spring 的
//! 质量……）与 G 一样被忽略，用默认值。
//!
//! 示例：`parse("ease-in-out-cubic") -> Penner { Cubic, InOut }`；`at(Penner { Quad, In }, 0.5) -> 0.25`。

use crate::motion::{Ease, EaseMode, Penner};

/// CSS / G `ease`。
const EASE: [f32; 4] = [0.25, 0.1, 0.25, 1.0];
/// G `in`（`ease-in`）的贝塞尔；`out` / `in-out` / `out-in` 由它按方向拼出（[`Penner::Css`]）。
const EASE_IN: [f32; 4] = [0.42, 0.0, 1.0, 1.0];

/// 缓动名 → 缓动；G 表里没有的名字（含越界的 `cubic-bezier`）返回 `None`。
///
/// 示例：`"linear"` -> `Some(Linear)`；`"easeOutBounce"` -> `Some(Penner { Bounce, Out })`；
/// `"ease-in-out"` -> `Some(Penner { Css, InOut })`；`"steps(4, start)"` -> `Some(Steps { 4, 1.0 })`；
/// `"cubic-bezier(2, 0, 1, 1)"`（x 越界，G 抛错）-> `None`；`"ease-cubic"` -> `None`。
pub(crate) fn parse(name: &str) -> Option<Ease> {
    let name = name.trim();
    if let Some(e) = call_args(name, "cubic-bezier(").and_then(bezier_args) {
        return Some(e);
    }
    if let Some(e) = call_args(name, "steps(").and_then(steps_args) {
        return Some(e);
    }
    let key = normalize(name);
    let key = key.strip_prefix("ease-").unwrap_or(&key);
    let css = |mode| Ease::Penner {
        family: Penner::Css,
        mode,
    };
    Some(match key {
        "linear" => Ease::Linear,
        "ease" => Ease::Bezier(EASE),
        "steps" => Ease::Steps {
            count: 10,
            jump: 0.0,
        },
        "step-start" => Ease::Steps {
            count: 1,
            jump: 1.0,
        },
        "step-end" => Ease::Steps {
            count: 1,
            jump: 0.0,
        },
        "in" => css(EaseMode::In),
        "out" => css(EaseMode::Out),
        "in-out" => css(EaseMode::InOut),
        "out-in" => css(EaseMode::OutIn),
        _ => {
            // G 表里 spring 的方向写在族名后面（`spring-out`），其余族写在前面（`out-cubic`）。
            if let Some(mode) = key.strip_prefix("spring") {
                let mode = match mode {
                    "" | "-in" => EaseMode::In,
                    "-out" => EaseMode::Out,
                    "-in-out" => EaseMode::InOut,
                    "-out-in" => EaseMode::OutIn,
                    _ => return None,
                };
                return Some(Ease::Penner {
                    family: Penner::Spring,
                    mode,
                });
            }
            let (mode, family) = [
                ("in-out-", EaseMode::InOut),
                ("out-in-", EaseMode::OutIn),
                ("in-", EaseMode::In),
                ("out-", EaseMode::Out),
            ]
            .iter()
            .find_map(|(p, m)| key.strip_prefix(p).map(|f| (*m, f)))?;
            Ease::Penner {
                family: penner_family(family)?,
                mode,
            }
        }
    })
}

/// 名字里第一个 `head`（含左括号）到其后第一个 `)` 之间的参数（G 的正则不锚定开头）。
///
/// 示例：`call_args("steps(4)", "steps(")` -> `Some("4")`；`call_args("ease", "steps(")` -> `None`。
fn call_args<'a>(name: &'a str, head: &str) -> Option<&'a str> {
    let rest = &name[name.find(head)? + head.len()..];
    rest.find(')').map(|i| &rest[..i])
}

/// `cubic-bezier(...)` 的参数 → 缓动；四个数、x 在 [0, 1] 内才算（G 对越界的 x 抛错）。
///
/// 示例：`"0.25, 0.46, 0.45, 0.94"` -> `Some(Bezier([0.25, 0.46, 0.45, 0.94]))`；`"1, 2"` -> `None`。
fn bezier_args(args: &str) -> Option<Ease> {
    let mut v = [0.0f32; 4];
    let mut n = 0;
    for a in args.split(',') {
        if n == 4 {
            return None;
        }
        v[n] = a.trim().parse::<f32>().ok().filter(|x| x.is_finite())?;
        n += 1;
    }
    let x_ok = |x: f32| (0.0..=1.0).contains(&x);
    (n == 4 && x_ok(v[0]) && x_ok(v[2])).then_some(Ease::Bezier(v))
}

/// `steps(...)` 的参数 → 台阶（G 的 `step1Re` / `step2Re`：非负整数级数，可选 `start` / `middle` / `end`）。
///
/// 示例：`"4"` -> `Some(Steps { 4, 0.0 })`；`"3, middle"` -> `Some(Steps { 3, 0.5 })`；`"x"` -> `None`。
fn steps_args(args: &str) -> Option<Ease> {
    let mut parts = args.split(',').map(str::trim);
    let count = parts
        .next()
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))?
        .parse::<u32>()
        .ok()?;
    let jump = match parts.next() {
        None | Some("end") => 0.0,
        Some("middle") => 0.5,
        Some("start") => 1.0,
        Some(_) => return None,
    };
    parts
        .next()
        .is_none()
        .then_some(Ease::Steps { count, jump })
}

/// G 的 `complexEasingSyntax`（不含去 `ease-`）：驼峰转连字符、去掉括号参数、小写。
///
/// 示例：`"easeInOutSine"` -> `"ease-in-out-sine"`；`"InQuad"` -> `"in-quad"`；`"ease-in(1)"` -> `"ease-in"`。
fn normalize(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        if c == '(' || c.is_whitespace() {
            break;
        }
        if c.is_ascii_uppercase() {
            // 驼峰的大写字母前补连字符（开头不补）。
            if !out.is_empty() {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// 曲线族名 → 族（不含 `spring`，见 [`parse`]）。示例：`"sine"` -> `Some(Sine)`；`"x"` -> `None`。
fn penner_family(name: &str) -> Option<Penner> {
    Some(match name {
        "sine" => Penner::Sine,
        "quad" => Penner::Quad,
        "cubic" => Penner::Cubic,
        "quart" => Penner::Quart,
        "quint" => Penner::Quint,
        "expo" => Penner::Expo,
        "circ" => Penner::Circ,
        "back" => Penner::Back,
        "elastic" => Penner::Elastic,
        "bounce" => Penner::Bounce,
        _ => return None,
    })
}

/// 缓动求值：`x` 先夹到 [0, 1]；端点精确（`at(0) == 0`、`at(1) == 1`）。
///
/// 示例：`at(Linear, 0.3) -> 0.3`；`at(Penner { Back, In }, 0.5) -> -0.125`（回弹越出 [0, 1]）；
/// `at(Steps { 4, 0.0 }, 0.3) -> 0.25`。
pub(crate) fn at(ease: Ease, x: f32) -> f32 {
    if x.is_nan() || x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let t = f64::from(x);
    let y = match ease {
        Ease::Linear => t,
        Ease::Bezier(p) => bezier(p, t),
        Ease::Steps { count, jump } => {
            // G `step(count, pos)`：先前移 pos 级，再向下取到级（0 级在 G 里得 NaN，这里当 1 级）。
            let size = 1.0 / f64::from(count.max(1));
            let t = t + f64::from(jump) * size;
            t - t % size
        }
        Ease::Penner { family, mode } => {
            let f = |t: f64| penner_in(family, t);
            match mode {
                EaseMode::In => f(t),
                EaseMode::Out => 1.0 - f(1.0 - t),
                // G `EaseInOut`：前半段缓入压缩、后半段缓出压缩。
                EaseMode::InOut => {
                    if t < 0.5 {
                        f(t * 2.0) / 2.0
                    } else {
                        1.0 - f(2.0 - t * 2.0) / 2.0
                    }
                }
                // G `EaseOutIn`：前半段缓出压缩、后半段缓入压缩。
                EaseMode::OutIn => {
                    if t < 0.5 {
                        (1.0 - f(1.0 - t * 2.0)) / 2.0
                    } else {
                        (f(t * 2.0 - 1.0) + 1.0) / 2.0
                    }
                }
            }
        }
    };
    y as f32
}

/// G 的缓入函数（anime.js 系，注意 expo 是 `t⁶`、back 是 `t²(3t − 2)`，与 Penner 原式不同）。
///
/// 示例：`penner_in(Quad, 0.5) -> 0.25`；`penner_in(Expo, 0.5) -> 0.015625`；`penner_in(Bounce, 1.0) -> 1.0`。
fn penner_in(family: Penner, t: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    match family {
        Penner::Css => bezier(EASE_IN, t),
        Penner::Quad => t * t,
        Penner::Cubic => t * t * t,
        Penner::Quart => t.powi(4),
        Penner::Quint => t.powi(5),
        Penner::Expo => t.powi(6),
        Penner::Sine => 1.0 - (t * PI / 2.0).cos(),
        Penner::Circ => 1.0 - (1.0 - t * t).max(0.0).sqrt(),
        Penner::Back => t * t * (3.0 * t - 2.0),
        Penner::Bounce => {
            // G：`while (t < ((pow2 = 2^--b) - 1) / 11) {}`，b 从 4 开始。
            let mut b = 4i32;
            let mut pow2;
            loop {
                b -= 1;
                pow2 = 2f64.powi(b);
                if t >= (pow2 - 1.0) / 11.0 {
                    break;
                }
            }
            1.0 / 4f64.powi(3 - b) - 7.5625 * ((pow2 * 3.0 - 2.0) / 22.0 - t).powi(2)
        }
        Penner::Elastic => {
            // G 默认振幅 1、周期 0.5。
            if t == 0.0 || t == 1.0 {
                return t;
            }
            let (a, p) = (1.0f64, 0.5f64);
            -a * 2f64.powf(10.0 * (t - 1.0))
                * ((t - 1.0 - p / TAU * (1.0 / a).asin()) * TAU / p).sin()
        }
        Penner::Spring => {
            // G `Spring`：质量 1、刚度 100、阻尼 10，初速 0 被夹到 0.1；没有时长参数时进度就是 t。
            if t == 0.0 || t == 1.0 {
                return t;
            }
            let (mass, stiffness, damping, velocity) = (1.0f64, 100.0f64, 10.0f64, 0.1f64);
            let w0 = (stiffness / mass).sqrt();
            let zeta = damping / (2.0 * (stiffness * mass).sqrt());
            let wd = w0 * (1.0 - zeta * zeta).sqrt();
            let b = (zeta * w0 - velocity) / wd;
            1.0 - (-t * zeta * w0).exp() * ((wd * t).cos() + b * (wd * t).sin())
        }
    }
}

/// CSS `cubic-bezier`（G 的 `bezier`：x(u) = x 的最大实根用 Cardano 闭式解，与 G 逐式一致）。
///
/// 示例：`bezier([0.42, 0.0, 1.0, 1.0], 0.5) ≈ 0.3153`；`x1 == y1 && x2 == y2` 时是直线。
fn bezier(p: [f32; 4], x: f64) -> f64 {
    let [x1, y1, x2, y2] = p.map(f64::from);
    if x1 == y1 && x2 == y2 {
        return x;
    }
    // x(u) = ((2a·u + 3b)·u + 3c)·u，y(u) = ((ay·u + by)·u + cy)·u。
    let a = (3.0 * x1 - 3.0 * x2 + 1.0) / 2.0;
    let b = x2 - 2.0 * x1;
    let c = x1;
    let ay = 3.0 * y1 - 3.0 * y2 + 1.0;
    let by = 3.0 * (y2 - 2.0 * y1);
    let cy = 3.0 * y1;
    let u = solve_u_for_x(x, a, b, c);
    ((ay * u + by) * u + cy) * u
}

/// 解 `x(u) = x`（x ∈ (0, 1)）：`1/u` 是 `x·v³ − 3c·v² − 3b·v − 2a = 0` 的最大实根（G `solveTForX`）。
///
/// 示例：线性的 x(u)（`a = 0.5, b = -0.5... `）在 `x = 0.5` 处 -> `u ≈ 0.5`。
fn solve_u_for_x(x: f64, a: f64, b: f64, c: f64) -> f64 {
    let j = 1.0 / c.max(x.sqrt());
    let k = x * j;
    let l = k * j;
    let s = c * j;
    let q = b * l;
    let m = s * s + q;
    let h = -s * (s * s + 1.5 * q) - a * k * l;
    let d = h * h - m * m * m;
    let v = if m == 0.0 || d > 1e-12 * h * h {
        // 一个实根（Cardano）。
        let u = -(if h < 0.0 { h - d.sqrt() } else { h + d.sqrt() }).cbrt();
        let v = u + m / u;
        if v.is_nan() { 0.0 } else { v }
    } else {
        // 三个实根，取最大的。
        let r = m.sqrt();
        2.0 * r * ((-h / (m * r)).clamp(-1.0, 1.0).acos() / 3.0).cos()
    };
    (k / (v + s)).min(1.0)
}

#[cfg(test)]
#[path = "motion_ease_test.rs"]
mod tests;
