//! GPU 颜料（docs/eguichart-gpu-design.md §3.4 渐变 / 图案两行，P4）：按像素着色的填充与描边。
//!
//! - CPU 路径能画的渐变（G2 `l(…)` / `r(…)`、CSS `linear-gradient`，[`Gradient`]）：CPU 路径照旧按 12 px 网格的
//!   顶点色画，GPU 路径在片元里逐像素查 LUT（包围盒语义与 [`Gradient::color`] 相同）。
//! - 只有 GPU 路径画的颜料（CPU 路径画代表色，PNG 逐字节不变）：G2 图案（`dots` / `lines` / `squares`、
//!   自定义图形树、`p(a)url` 图片图案，termchart [`Texture::Pattern`]）、CSS `radial-gradient`、颜色比例尺值域里的
//!   渐变（termchart [`Texture::Linear`] / [`Texture::Radial`]，G 的语义）、CSS `conic-gradient`（[`FillKind::Conic`]）。
//!
//! 图元通过 [`crate::scene::Sink::painted`] 交给 sink：[`crate::scene::SceneSink`] 记录成
//! [`crate::scene::Prim::Painted`]（GPU 几何 + CPU 路径的图元），[`crate::canvas::TessSink`] 不认领、照旧画。

use crate::canvas::{Gradient, LineStyle};
use crate::scene::Sector;
use crate::style::Paint;
use egui::{Color32, Pos2, Rect, pos2};
use std::sync::Arc;
use termchart::color::Rgb;
use termchart::texture::Texture;

/// 颜料种类。
#[derive(Clone, Debug, PartialEq)]
pub enum FillKind {
    /// CPU 路径同款渐变（[`Gradient::color`] 的包围盒语义；色标已乘不透明度）。
    Gradient(Gradient),
    /// CSS `conic-gradient`：圆心（包围盒比例）、起始角（弧度，从正上方顺时针）、色标（0..=1 一圈）。
    Conic {
        /// 圆心（包围盒比例）。
        center: Pos2,
        /// 起始角（弧度，0 朝上、顺时针）。
        start: f32,
        /// 色标（位置、颜色；颜色已乘不透明度）。
        stops: Vec<(f32, Color32)>,
    },
    /// termchart 纹理：图案（含图片图案）、G 语义的线性 / 径向渐变。颜色乘 [`GpuFill::opacity`]。
    Texture(Arc<Texture>),
}

/// GPU 颜料：种类与整体不透明度（`fillOpacity` × 不透明度通道 × 状态样式；[`FillKind::Gradient`] 的色标里已含）。
#[derive(Clone, Debug, PartialEq)]
pub struct GpuFill {
    /// 种类。
    pub kind: FillKind,
    /// 整体不透明度。
    pub opacity: f32,
}

impl GpuFill {
    /// CPU 路径的渐变。
    pub fn gradient(g: &Gradient) -> Arc<GpuFill> {
        Arc::new(GpuFill {
            kind: FillKind::Gradient(g.clone()),
            opacity: 1.0,
        })
    }

    /// 乘不透明度（状态样式）。
    pub fn alpha(&self, a: f32) -> Arc<GpuFill> {
        Arc::new(GpuFill {
            kind: self.kind.clone(),
            opacity: self.opacity * a,
        })
    }

    /// 颜料的 GPU 版本：渐变直接用；实色时取只有 GPU 能画的 `extra`（图案等，CPU 路径画实色）。
    pub fn of(paint: Option<&Paint>, extra: Option<&Arc<GpuFill>>) -> Option<Arc<GpuFill>> {
        match paint? {
            Paint::Gradient(g) => Some(GpuFill::gradient(g)),
            Paint::Solid(_) => extra.cloned(),
        }
    }
}

/// 着色的几何。颜色字段是代表色（GPU 端退回实色时用）；有颜料时填充（[`PaintGeom::Stroke`] 是描边）按颜料逐像素着色。
#[derive(Clone, Debug, PartialEq)]
pub enum PaintGeom {
    /// 简单多边形填充。
    Polygon {
        /// 顶点。
        pts: Vec<Pos2>,
        /// 代表色。
        color: Color32,
    },
    /// 多环填充（奇偶规则）。
    Rings {
        /// 环。
        rings: Vec<Vec<Pos2>>,
        /// 代表色。
        color: Color32,
    },
    /// 圆角矩形（与 [`crate::scene::Sink::rect`] 相同的参数；描边是实色）。
    Rect {
        /// 矩形。
        rect: Rect,
        /// 四角半径。
        radius: [f32; 4],
        /// 代表色。
        fill: Color32,
        /// 描边（宽度、颜色）。
        stroke: Option<(f32, Color32)>,
    },
    /// 扇形（`fill` 是代表色；描边是实色）。
    Sector(Sector),
    /// 折线描边（`style.color` 是代表色）。
    Stroke {
        /// 顶点。
        pts: Vec<Pos2>,
        /// 闭合。
        closed: bool,
        /// 线型。
        style: LineStyle,
    },
    /// trail（变宽线，与 [`crate::scene::Sink::trail`] 相同的参数；整条按颜料逐像素着色）。
    Trail {
        /// 顶点。
        pts: Vec<Pos2>,
        /// 每个顶点处的半宽。
        half_widths: Vec<f32>,
        /// 代表色。
        color: Color32,
    },
    /// 文字的填充（§2.24）：几何就是同一个 [`crate::scene::Prim::Painted`] 的 CPU 图元里的文字形状
    /// （egui galley）；GPU 按字形覆盖率 × 颜料逐像素着色，CPU 路径画代表色的文字。
    Text {
        /// 代表色。
        color: Color32,
    },
}

/// 一块着色的几何：几何、颜料（`None` 时按几何里的实色画）与颜料的参照包围盒（渐变、图案坐标相对它）。
#[derive(Clone, Debug, PartialEq)]
pub struct PaintPart {
    /// 几何。
    pub geom: PaintGeom,
    /// 颜料。
    pub fill: Option<Arc<GpuFill>>,
    /// 参照包围盒（局部坐标）。
    pub bbox: Rect,
}

/// 解析 CSS `conic-gradient(from 90deg at 50% 50%, red, blue 30%, …)`（色标位置可以是百分比或角度）。
pub fn parse_conic(text: &str, alpha: f32) -> Option<GpuFill> {
    let s = text.trim();
    let open = s.find('(')?;
    if !s[..open].trim().eq_ignore_ascii_case("conic-gradient") {
        return None;
    }
    let body = s[open + 1..].trim_end().strip_suffix(')')?;
    let parts = split_top(body);
    let mut first = 0;
    let mut start = 0.0f32;
    let mut center = pos2(0.5, 0.5);
    let head = parts.first()?.trim().to_ascii_lowercase();
    if head.starts_with("from ") || head.starts_with("at ") {
        first = 1;
        let (from, at) = match head.split_once("at ") {
            Some((f, a)) => (f.trim(), Some(a.trim())),
            None => (head.as_str(), None),
        };
        if let Some(a) = from.strip_prefix("from ") {
            start = angle(a.trim())?;
        }
        if let Some(at) = at {
            let mut it = at.split_whitespace();
            let axis = |v: Option<&str>| -> Option<f32> {
                Some(match v? {
                    "left" | "top" => 0.0,
                    "right" | "bottom" => 1.0,
                    "center" => 0.5,
                    p => p.strip_suffix('%')?.trim().parse::<f32>().ok()? / 100.0,
                })
            };
            center = pos2(
                axis(it.next()).unwrap_or(0.5),
                axis(it.next()).unwrap_or(0.5),
            );
        }
    }
    let raw: Vec<(Option<f32>, Color32)> = parts[first..]
        .iter()
        .filter_map(|p| {
            let p = p.trim();
            let (color, pos) = match p.rfind(char::is_whitespace) {
                Some(i) if !p[i..].contains(')') => {
                    let tail = p[i..].trim();
                    let pos = if let Some(v) = tail.strip_suffix('%') {
                        v.parse::<f32>().ok().map(|v| v / 100.0)
                    } else {
                        angle(tail).map(|a| a / std::f32::consts::TAU)
                    };
                    match pos {
                        Some(v) => (&p[..i], Some(v)),
                        None => (p, None),
                    }
                }
                _ => (p, None),
            };
            let rgb = Rgb::parse(color.trim())?;
            let a = Rgb::parse_alpha(color.trim()).unwrap_or(1.0) as f32 * alpha;
            Some((pos, crate::theme::rgba(rgb, f64::from(a))))
        })
        .collect();
    if raw.is_empty() {
        return None;
    }
    // 没写位置的色标在相邻两个位置之间均分（与 termchart 的 CSS 渐变相同）。
    let n = raw.len();
    let mut offsets: Vec<Option<f32>> = raw.iter().map(|r| r.0).collect();
    if offsets[n - 1].is_none() {
        offsets[n - 1] = Some(1.0);
    }
    if offsets[0].is_none() {
        offsets[0] = Some(0.0);
    }
    let mut prev = 0;
    for i in 1..n {
        if let Some(o) = offsets[i] {
            let p = offsets[prev].unwrap_or(0.0);
            for (j, slot) in offsets.iter_mut().enumerate().take(i).skip(prev + 1) {
                *slot = Some(p + (o - p) * (j - prev) as f32 / (i - prev) as f32);
            }
            prev = i;
        }
    }
    let stops = raw
        .iter()
        .zip(offsets)
        .map(|(r, o)| (o.unwrap_or(1.0), r.1))
        .collect();
    Some(GpuFill {
        kind: FillKind::Conic {
            center,
            start,
            stops,
        },
        opacity: 1.0,
    })
}

/// CSS 角度（`deg` / `rad` / `turn`，无单位按度）→ 弧度。
fn angle(s: &str) -> Option<f32> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("deg") {
        return v.trim().parse::<f32>().ok().map(f32::to_radians);
    }
    if let Some(v) = s.strip_suffix("rad") {
        return v.trim().parse().ok();
    }
    if let Some(v) = s.strip_suffix("turn") {
        return v
            .trim()
            .parse::<f32>()
            .ok()
            .map(|t| t * std::f32::consts::TAU);
    }
    s.parse::<f32>().ok().map(f32::to_radians)
}

fn split_top(s: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0i32, 0);
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

/// 只有 GPU 能画的颜料（CPU 路径在这些情况下画实色代表色）：用户 `fill` / `stroke` 写了 conic 渐变，
/// 或 termchart 解析出纹理（图案、图片图案、CSS 径向渐变、颜色比例尺值域里的渐变）而 CPU 路径没认出渐变。
/// rough 渲染器的 `fillStyle`（termchart 在终端里用图案近似）不在这里：G2 的 rough 是另一套渲染器。
/// 返回（填充、描边）。
pub fn gpu_only(
    texture: Option<&Arc<Texture>>,
    user: &termchart::opts::Opt,
    fill_is_stroke_attr: bool,
    fill_alpha: f32,
    stroke_alpha: f32,
) -> (Option<Arc<GpuFill>>, Option<Arc<GpuFill>>) {
    use termchart::opts::Opt;
    let conic = |k: &str, a: f32| match user.get(k) {
        // 色标不乘不透明度，放在 `opacity` 里（与纹理颜料一致）。
        Opt::Str(s) => parse_conic(s, 1.0).map(|mut f| {
            f.opacity = a;
            Arc::new(f)
        }),
        _ => None,
    };
    if let Some(f) = conic("fill", fill_alpha) {
        return (Some(f), conic("stroke", stroke_alpha));
    }
    if let Some(s) = conic("stroke", stroke_alpha) {
        return (None, Some(s));
    }
    let Some(t) = texture else {
        return (None, None);
    };
    if !user.get("fillStyle").is_null() || user.get("colorAttribute").str() == Some("fillStyle") {
        return (None, None);
    }
    // 纹理来自哪个键（termchart 先看 fill，线类 mark 再看 stroke；都不是时来自颜色比例尺，按颜色属性）。
    let textured = |k: &str| match user.get(k) {
        Opt::Obj(_) => true,
        Opt::Str(s) => Texture::parse(s).is_some(),
        _ => false,
    };
    let on_stroke = if textured("fill") {
        false
    } else if textured("stroke") {
        true
    } else {
        fill_is_stroke_attr
    };
    let fill = |a: f32| {
        Arc::new(GpuFill {
            kind: FillKind::Texture(t.clone()),
            opacity: a,
        })
    };
    if on_stroke {
        (None, Some(fill(stroke_alpha)))
    } else {
        (Some(fill(fill_alpha)), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conic_gradient_parses_from_at_and_spaces_stops() {
        let f = parse_conic(
            "conic-gradient(from 90deg at 25% 75%, red, #00ff00, blue 100%)",
            1.0,
        )
        .expect("conic");
        let FillKind::Conic {
            center,
            start,
            stops,
        } = f.kind
        else {
            panic!("kind");
        };
        assert_eq!(center, pos2(0.25, 0.75));
        assert!((start - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        let offs: Vec<f32> = stops.iter().map(|s| s.0).collect();
        assert_eq!(offs, vec![0.0, 0.5, 1.0]);
        assert_eq!(stops[1].1, Color32::from_rgb(0, 255, 0));
        let g = parse_conic("conic-gradient(red 0deg, blue 180deg)", 0.5).expect("conic");
        let FillKind::Conic { stops, .. } = g.kind else {
            panic!("kind")
        };
        assert!((stops[1].0 - 0.5).abs() < 1e-6);
        assert_eq!(stops[0].1.a(), 128);
        assert!(parse_conic("linear-gradient(red, blue)", 1.0).is_none());
    }
}
