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

    /// 解析填充 / 描边值：普通颜色，或渐变（G2 `l(90) 0:#fff 1:#1890ff`、`r(...)`、
    /// CSS `linear-gradient(...)`）。终端画不了渐变，取最后一个色标（通常是主色）。
    pub fn parse_paint(text: &str) -> Option<Rgb> {
        if let Some(c) = Rgb::parse(text) {
            return Some(c);
        }
        let body = text
            .trim()
            .split_once('(')
            .filter(|(head, _)| head.contains("gradient"))
            .map_or(text, |(_, rest)| rest.strip_suffix(')').unwrap_or(rest));
        let mut tokens: Vec<String> = Vec::new();
        let (mut depth, mut cur) = (0i32, String::new());
        for ch in body.chars() {
            match ch {
                '(' => {
                    depth += 1;
                    cur.push(ch);
                }
                ')' => {
                    depth -= 1;
                    cur.push(ch);
                }
                ' ' | ',' if depth <= 0 => tokens.push(std::mem::take(&mut cur)),
                _ => cur.push(ch),
            }
        }
        tokens.push(cur);
        tokens
            .iter()
            .map(|t| t.rsplit_once(':').map_or(t.as_str(), |(_, c)| c))
            .filter_map(Rgb::parse)
            .next_back()
    }

    /// 颜色字符串里的透明度（`rgba(..., a)`、`#rrggbbaa`、`#rgba`），没有时为 `None`。
    pub fn parse_alpha(text: &str) -> Option<f64> {
        let s = text.trim().to_ascii_lowercase();
        if let Some(hex) = s.strip_prefix('#') {
            return match hex.len() {
                4 => u8::from_str_radix(hex.get(3..4)?, 16)
                    .ok()
                    .map(|d| f64::from(d * 17) / 255.0),
                8 => u8::from_str_radix(hex.get(6..8)?, 16)
                    .ok()
                    .map(|d| f64::from(d) / 255.0),
                _ => None,
            };
        }
        let body = s
            .strip_prefix("rgba(")
            .or_else(|| s.strip_prefix("hsla("))?;
        let a = body.strip_suffix(')')?.split(',').nth(3)?.trim();
        match a.strip_suffix('%') {
            Some(p) => p.parse::<f64>().ok().map(|v| v / 100.0),
            None => a.parse().ok(),
        }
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

/// CSS 命名颜色（CSS Color Module Level 4 的 148 个，按名字排序，二分查找）。
const NAMED: [(&str, Rgb); 148] = [
    ("aliceblue", Rgb(240, 248, 255)),
    ("antiquewhite", Rgb(250, 235, 215)),
    ("aqua", Rgb(0, 255, 255)),
    ("aquamarine", Rgb(127, 255, 212)),
    ("azure", Rgb(240, 255, 255)),
    ("beige", Rgb(245, 245, 220)),
    ("bisque", Rgb(255, 228, 196)),
    ("black", Rgb(0, 0, 0)),
    ("blanchedalmond", Rgb(255, 235, 205)),
    ("blue", Rgb(0, 0, 255)),
    ("blueviolet", Rgb(138, 43, 226)),
    ("brown", Rgb(165, 42, 42)),
    ("burlywood", Rgb(222, 184, 135)),
    ("cadetblue", Rgb(95, 158, 160)),
    ("chartreuse", Rgb(127, 255, 0)),
    ("chocolate", Rgb(210, 105, 30)),
    ("coral", Rgb(255, 127, 80)),
    ("cornflowerblue", Rgb(100, 149, 237)),
    ("cornsilk", Rgb(255, 248, 220)),
    ("crimson", Rgb(220, 20, 60)),
    ("cyan", Rgb(0, 255, 255)),
    ("darkblue", Rgb(0, 0, 139)),
    ("darkcyan", Rgb(0, 139, 139)),
    ("darkgoldenrod", Rgb(184, 134, 11)),
    ("darkgray", Rgb(169, 169, 169)),
    ("darkgreen", Rgb(0, 100, 0)),
    ("darkgrey", Rgb(169, 169, 169)),
    ("darkkhaki", Rgb(189, 183, 107)),
    ("darkmagenta", Rgb(139, 0, 139)),
    ("darkolivegreen", Rgb(85, 107, 47)),
    ("darkorange", Rgb(255, 140, 0)),
    ("darkorchid", Rgb(153, 50, 204)),
    ("darkred", Rgb(139, 0, 0)),
    ("darksalmon", Rgb(233, 150, 122)),
    ("darkseagreen", Rgb(143, 188, 143)),
    ("darkslateblue", Rgb(72, 61, 139)),
    ("darkslategray", Rgb(47, 79, 79)),
    ("darkslategrey", Rgb(47, 79, 79)),
    ("darkturquoise", Rgb(0, 206, 209)),
    ("darkviolet", Rgb(148, 0, 211)),
    ("deeppink", Rgb(255, 20, 147)),
    ("deepskyblue", Rgb(0, 191, 255)),
    ("dimgray", Rgb(105, 105, 105)),
    ("dimgrey", Rgb(105, 105, 105)),
    ("dodgerblue", Rgb(30, 144, 255)),
    ("firebrick", Rgb(178, 34, 34)),
    ("floralwhite", Rgb(255, 250, 240)),
    ("forestgreen", Rgb(34, 139, 34)),
    ("fuchsia", Rgb(255, 0, 255)),
    ("gainsboro", Rgb(220, 220, 220)),
    ("ghostwhite", Rgb(248, 248, 255)),
    ("gold", Rgb(255, 215, 0)),
    ("goldenrod", Rgb(218, 165, 32)),
    ("gray", Rgb(128, 128, 128)),
    ("green", Rgb(0, 128, 0)),
    ("greenyellow", Rgb(173, 255, 47)),
    ("grey", Rgb(128, 128, 128)),
    ("honeydew", Rgb(240, 255, 240)),
    ("hotpink", Rgb(255, 105, 180)),
    ("indianred", Rgb(205, 92, 92)),
    ("indigo", Rgb(75, 0, 130)),
    ("ivory", Rgb(255, 255, 240)),
    ("khaki", Rgb(240, 230, 140)),
    ("lavender", Rgb(230, 230, 250)),
    ("lavenderblush", Rgb(255, 240, 245)),
    ("lawngreen", Rgb(124, 252, 0)),
    ("lemonchiffon", Rgb(255, 250, 205)),
    ("lightblue", Rgb(173, 216, 230)),
    ("lightcoral", Rgb(240, 128, 128)),
    ("lightcyan", Rgb(224, 255, 255)),
    ("lightgoldenrodyellow", Rgb(250, 250, 210)),
    ("lightgray", Rgb(211, 211, 211)),
    ("lightgreen", Rgb(144, 238, 144)),
    ("lightgrey", Rgb(211, 211, 211)),
    ("lightpink", Rgb(255, 182, 193)),
    ("lightsalmon", Rgb(255, 160, 122)),
    ("lightseagreen", Rgb(32, 178, 170)),
    ("lightskyblue", Rgb(135, 206, 250)),
    ("lightslategray", Rgb(119, 136, 153)),
    ("lightslategrey", Rgb(119, 136, 153)),
    ("lightsteelblue", Rgb(176, 196, 222)),
    ("lightyellow", Rgb(255, 255, 224)),
    ("lime", Rgb(0, 255, 0)),
    ("limegreen", Rgb(50, 205, 50)),
    ("linen", Rgb(250, 240, 230)),
    ("magenta", Rgb(255, 0, 255)),
    ("maroon", Rgb(128, 0, 0)),
    ("mediumaquamarine", Rgb(102, 205, 170)),
    ("mediumblue", Rgb(0, 0, 205)),
    ("mediumorchid", Rgb(186, 85, 211)),
    ("mediumpurple", Rgb(147, 112, 219)),
    ("mediumseagreen", Rgb(60, 179, 113)),
    ("mediumslateblue", Rgb(123, 104, 238)),
    ("mediumspringgreen", Rgb(0, 250, 154)),
    ("mediumturquoise", Rgb(72, 209, 204)),
    ("mediumvioletred", Rgb(199, 21, 133)),
    ("midnightblue", Rgb(25, 25, 112)),
    ("mintcream", Rgb(245, 255, 250)),
    ("mistyrose", Rgb(255, 228, 225)),
    ("moccasin", Rgb(255, 228, 181)),
    ("navajowhite", Rgb(255, 222, 173)),
    ("navy", Rgb(0, 0, 128)),
    ("oldlace", Rgb(253, 245, 230)),
    ("olive", Rgb(128, 128, 0)),
    ("olivedrab", Rgb(107, 142, 35)),
    ("orange", Rgb(255, 165, 0)),
    ("orangered", Rgb(255, 69, 0)),
    ("orchid", Rgb(218, 112, 214)),
    ("palegoldenrod", Rgb(238, 232, 170)),
    ("palegreen", Rgb(152, 251, 152)),
    ("paleturquoise", Rgb(175, 238, 238)),
    ("palevioletred", Rgb(219, 112, 147)),
    ("papayawhip", Rgb(255, 239, 213)),
    ("peachpuff", Rgb(255, 218, 185)),
    ("peru", Rgb(205, 133, 63)),
    ("pink", Rgb(255, 192, 203)),
    ("plum", Rgb(221, 160, 221)),
    ("powderblue", Rgb(176, 224, 230)),
    ("purple", Rgb(128, 0, 128)),
    ("rebeccapurple", Rgb(102, 51, 153)),
    ("red", Rgb(255, 0, 0)),
    ("rosybrown", Rgb(188, 143, 143)),
    ("royalblue", Rgb(65, 105, 225)),
    ("saddlebrown", Rgb(139, 69, 19)),
    ("salmon", Rgb(250, 128, 114)),
    ("sandybrown", Rgb(244, 164, 96)),
    ("seagreen", Rgb(46, 139, 87)),
    ("seashell", Rgb(255, 245, 238)),
    ("sienna", Rgb(160, 82, 45)),
    ("silver", Rgb(192, 192, 192)),
    ("skyblue", Rgb(135, 206, 235)),
    ("slateblue", Rgb(106, 90, 205)),
    ("slategray", Rgb(112, 128, 144)),
    ("slategrey", Rgb(112, 128, 144)),
    ("snow", Rgb(255, 250, 250)),
    ("springgreen", Rgb(0, 255, 127)),
    ("steelblue", Rgb(70, 130, 180)),
    ("tan", Rgb(210, 180, 140)),
    ("teal", Rgb(0, 128, 128)),
    ("thistle", Rgb(216, 191, 216)),
    ("tomato", Rgb(255, 99, 71)),
    ("turquoise", Rgb(64, 224, 208)),
    ("violet", Rgb(238, 130, 238)),
    ("wheat", Rgb(245, 222, 179)),
    ("white", Rgb(255, 255, 255)),
    ("whitesmoke", Rgb(245, 245, 245)),
    ("yellow", Rgb(255, 255, 0)),
    ("yellowgreen", Rgb(154, 205, 50)),
];

fn named(name: &str) -> Option<Rgb> {
    NAMED
        .binary_search_by(|(n, _)| (*n).cmp(name))
        .ok()
        .map(|i| NAMED[i].1)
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
