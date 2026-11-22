//! 颜色：解析、插值、对比度、按终端颜色深度量化。

use std::fmt;

/// 24 位颜色。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

impl Rgb {
    /// 解析 `#rgb`、`#rrggbb`、`#rrggbbaa`（忽略透明度）、`rgb(r,g,b)`、`rgba(...)` 和常见颜色名。
    pub fn parse(text: &str) -> Option<Rgb> {
        let s = text.trim();
        if let Some(hex) = s.strip_prefix('#') {
            let digit = |i: usize| u8::from_str_radix(hex.get(i..i + 1)?, 16).ok();
            let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
            return match hex.len() {
                3 | 4 => Some(Rgb(digit(0)? * 17, digit(1)? * 17, digit(2)? * 17)),
                6 | 8 => Some(Rgb(byte(0)?, byte(2)?, byte(4)?)),
                _ => None,
            };
        }
        let lower = s.to_ascii_lowercase();
        if let Some(body) = lower
            .strip_prefix("rgba(")
            .or_else(|| lower.strip_prefix("rgb("))
            .and_then(|b| b.strip_suffix(')'))
        {
            let mut parts = body.split(',').map(|p| p.trim().parse::<f64>().ok());
            let mut next = || {
                parts
                    .next()
                    .flatten()
                    .map(|v| v.round().clamp(0.0, 255.0) as u8)
            };
            return Some(Rgb(next()?, next()?, next()?));
        }
        if let Some(body) = lower
            .strip_prefix("hsla(")
            .or_else(|| lower.strip_prefix("hsl("))
            .and_then(|b| b.strip_suffix(')'))
        {
            let mut parts = body.split(',').map(|p| {
                p.trim()
                    .trim_end_matches('%')
                    .trim_end_matches("deg")
                    .parse::<f64>()
                    .ok()
            });
            let (h, sat, l) = (
                parts.next()??,
                parts.next()?? / 100.0,
                parts.next()?? / 100.0,
            );
            return Some(Rgb::from_hsl(h, sat, l));
        }
        named(&lower)
    }

    /// HSL（色相为度，饱和度、亮度为 0..1）转 RGB。
    pub fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
        let h = h.rem_euclid(360.0) / 60.0;
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s.clamp(0.0, 1.0);
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l.clamp(0.0, 1.0) - c / 2.0;
        let to = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgb(to(r), to(g), to(b))
    }

    /// 线性插值，`t` 在 [0,1]。
    pub fn lerp(self, other: Rgb, t: f64) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round() as u8;
        Rgb(
            mix(self.0, other.0),
            mix(self.1, other.1),
            mix(self.2, other.2),
        )
    }

    /// 均方根混合（两色重叠时比线性平均更接近人眼感受）。
    pub fn blend_rms(self, other: Rgb) -> Rgb {
        let mix = |a: u8, b: u8| {
            (((f64::from(a).powi(2) + f64::from(b).powi(2)) / 2.0).sqrt()).round() as u8
        };
        Rgb(
            mix(self.0, other.0),
            mix(self.1, other.1),
            mix(self.2, other.2),
        )
    }

    /// WCAG 相对亮度。
    pub fn luminance(self) -> f64 {
        let channel = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(self.0) + 0.7152 * channel(self.1) + 0.0722 * channel(self.2)
    }

    /// WCAG 对比度（1..=21）。
    pub fn contrast(self, other: Rgb) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// 平方距离（用于量化和两色合成）。
    pub fn distance2(self, other: Rgb) -> u32 {
        let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2) as u32;
        d(self.0, other.0) + d(self.1, other.1) + d(self.2, other.2)
    }

    /// 变暗或变亮：`amount` < 0 变暗。
    pub fn shade(self, amount: f64) -> Rgb {
        if amount >= 0.0 {
            self.lerp(Rgb(255, 255, 255), amount)
        } else {
            self.lerp(Rgb(0, 0, 0), -amount)
        }
    }
}

/// 终端颜色深度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorDepth {
    /// 24 位真彩色。
    #[default]
    TrueColor,
    /// xterm 256 色。
    Ansi256,
    /// 16 色。
    Ansi16,
    /// 无颜色（只用字形区分）。
    Mono,
}

/// 量化后的终端颜色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TermColor {
    /// 真彩色。
    Rgb(Rgb),
    /// 调色板索引。
    Indexed(u8),
}

/// xterm 256 色中立方体分量的取值。
const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// 16 色的近似 RGB（xterm 默认）。
const ANSI16: [Rgb; 16] = [
    Rgb(0, 0, 0),
    Rgb(205, 0, 0),
    Rgb(0, 205, 0),
    Rgb(205, 205, 0),
    Rgb(0, 0, 238),
    Rgb(205, 0, 205),
    Rgb(0, 205, 205),
    Rgb(229, 229, 229),
    Rgb(127, 127, 127),
    Rgb(255, 0, 0),
    Rgb(0, 255, 0),
    Rgb(255, 255, 0),
    Rgb(92, 92, 255),
    Rgb(255, 0, 255),
    Rgb(0, 255, 255),
    Rgb(255, 255, 255),
];

impl ColorDepth {
    /// 量化。
    pub fn quantize(self, color: Rgb) -> Option<TermColor> {
        match self {
            ColorDepth::TrueColor => Some(TermColor::Rgb(color)),
            ColorDepth::Ansi256 => Some(TermColor::Indexed(to_ansi256(color))),
            ColorDepth::Ansi16 => {
                let index = (0..16)
                    .min_by_key(|&i| ANSI16[i].distance2(color))
                    .unwrap_or(7);
                Some(TermColor::Indexed(index as u8))
            }
            ColorDepth::Mono => None,
        }
    }
}

fn to_ansi256(color: Rgb) -> u8 {
    let nearest = |c: u8| {
        (0..6)
            .min_by_key(|&i| (i32::from(CUBE[i]) - i32::from(c)).abs())
            .unwrap_or(0)
    };
    let (r, g, b) = (nearest(color.0), nearest(color.1), nearest(color.2));
    let cube = Rgb(CUBE[r], CUBE[g], CUBE[b]);
    let gray_level = ((u32::from(color.0) + u32::from(color.1) + u32::from(color.2)) / 3) as i32;
    let gray_index = ((gray_level - 8) / 10).clamp(0, 23);
    let gray_value = (8 + gray_index * 10) as u8;
    let gray = Rgb(gray_value, gray_value, gray_value);
    if gray.distance2(color) < cube.distance2(color) {
        232 + gray_index as u8
    } else {
        16 + (36 * r + 6 * g + b) as u8
    }
}

fn named(name: &str) -> Option<Rgb> {
    Some(match name {
        "black" => Rgb(0, 0, 0),
        "white" => Rgb(255, 255, 255),
        "red" => Rgb(255, 0, 0),
        "green" => Rgb(0, 128, 0),
        "lime" => Rgb(0, 255, 0),
        "blue" => Rgb(0, 0, 255),
        "yellow" => Rgb(255, 255, 0),
        "cyan" | "aqua" => Rgb(0, 255, 255),
        "magenta" | "fuchsia" => Rgb(255, 0, 255),
        "gray" | "grey" => Rgb(128, 128, 128),
        "silver" => Rgb(192, 192, 192),
        "orange" => Rgb(255, 165, 0),
        "purple" => Rgb(128, 0, 128),
        "pink" => Rgb(255, 192, 203),
        "brown" => Rgb(165, 42, 42),
        "navy" => Rgb(0, 0, 128),
        "teal" => Rgb(0, 128, 128),
        "olive" => Rgb(128, 128, 0),
        "maroon" => Rgb(128, 0, 0),
        "steelblue" => Rgb(70, 130, 180),
        "tomato" => Rgb(255, 99, 71),
        "gold" => Rgb(255, 215, 0),
        "darkgray" | "darkgrey" => Rgb(169, 169, 169),
        "lightgray" | "lightgrey" => Rgb(211, 211, 211),
        _ => return None,
    })
}

/// 颜色插值器：把 [0,1] 映射到颜色（sequential / diverging 方案）。
#[derive(Debug, Clone, PartialEq)]
pub struct Ramp {
    stops: Vec<Rgb>,
}

impl Ramp {
    /// 由等距色标构造。
    pub fn new(stops: Vec<Rgb>) -> Self {
        assert!(!stops.is_empty(), "色带至少要有一个颜色");
        Self { stops }
    }

    /// 插值。
    pub fn at(&self, t: f64) -> Rgb {
        if self.stops.len() == 1 || t.is_nan() {
            return self.stops[0];
        }
        let t = t.clamp(0.0, 1.0) * (self.stops.len() - 1) as f64;
        let i = (t.floor() as usize).min(self.stops.len() - 2);
        self.stops[i].lerp(self.stops[i + 1], t - i as f64)
    }

    /// 均匀取 `n` 个颜色。
    pub fn sample(&self, n: usize) -> Vec<Rgb> {
        match n {
            0 => Vec::new(),
            1 => vec![self.at(0.5)],
            _ => (0..n).map(|i| self.at(i as f64 / (n - 1) as f64)).collect(),
        }
    }
}

#[cfg(test)]
#[path = "color_test.rs"]
mod tests;
