//! 动画：终端能表达的那部分（G2 `src/animation` 的终端版）。
//!
//! 插值发生在图元的归一化几何与颜色上：数据更新时同 key 图元从旧几何过渡到新几何（morph），
//! 新出现的图元按 enter 类型长出来（growInY、pathIn、waveIn、fadeIn、zoomIn…）。

use crate::color::Rgb;
use crate::coord::CoordKind;
use crate::model::Element;
use crate::opts::Opt;
use crate::theme::Theme;

/// 缓动。
pub fn ease(name: &str, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match name {
        "linear" => t,
        "easeQuadIn" | "quadIn" => t * t,
        "easeQuadOut" | "quadOut" => t * (2.0 - t),
        "easeCubicIn" | "cubicIn" => t * t * t,
        "easeQuadInOut" | "quadInOut" => {
            if t < 0.5 {
                2.0 * t * t
            } else {
                -1.0 + (4.0 - 2.0 * t) * t
            }
        }
        // G2 默认 easeQuadInOut 的终端版：三次缓出更容易看清终点。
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
    let easing = opts.at("animate.update.easing").str().unwrap_or("cubicOut");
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
