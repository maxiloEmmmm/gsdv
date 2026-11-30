//! 颜色与 mermaid 的样式声明（`style` / `classDef` / `linkStyle` 里的 `fill:#f9f,stroke:#333`）。

/// 24 位颜色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// 按 `t`（0..=1）向 `other` 混合。
    pub fn mix(self, other: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgb(m(self.0, other.0), m(self.1, other.1), m(self.2, other.2))
    }

    /// 相对亮度（0..=1，近似）。
    pub fn luma(self) -> f32 {
        (0.2126 * self.0 as f32 + 0.7152 * self.1 as f32 + 0.0722 * self.2 as f32) / 255.0
    }
}

/// 解析 CSS 颜色：`#rgb`、`#rgba`、`#rrggbb`、`#rrggbbaa`、`rgb()`、`rgba()`、`hsl()` 与常用颜色名。
/// 透明度被忽略（终端没有 alpha）；`transparent` / `none` 返回 `None`。
pub fn parse_color(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_end_matches("!important").trim();
    let lower = s.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix('#') {
        let digits: Vec<u8> = hex
            .chars()
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect::<Option<_>>()?;
        return match digits.len() {
            3 | 4 => Some(Rgb(digits[0] * 17, digits[1] * 17, digits[2] * 17)),
            6 | 8 => Some(Rgb(
                digits[0] * 16 + digits[1],
                digits[2] * 16 + digits[3],
                digits[4] * 16 + digits[5],
            )),
            _ => None,
        };
    }
    if let Some(args) = func_args(&lower, &["rgb", "rgba"]) {
        let v: Vec<f32> = args.iter().filter_map(|a| channel(a, 255.0)).collect();
        if v.len() >= 3 {
            let c = |x: f32| x.round().clamp(0.0, 255.0) as u8;
            return Some(Rgb(c(v[0]), c(v[1]), c(v[2])));
        }
        return None;
    }
    if let Some(args) = func_args(&lower, &["hsl", "hsla"]) {
        if args.len() < 3 {
            return None;
        }
        let h = args[0].trim_end_matches("deg").trim().parse::<f32>().ok()?;
        let s = channel(&args[1], 1.0)?;
        let l = channel(&args[2], 1.0)?;
        return Some(hsl(h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0)));
    }
    named(&lower)
}

/// `rgb(1, 2, 3)` / `rgb(1 2 3 / 50%)` → 各参数。
fn func_args(s: &str, names: &[&str]) -> Option<Vec<String>> {
    let open = s.find('(')?;
    let name = s[..open].trim();
    if !names.contains(&name) || !s.ends_with(')') {
        return None;
    }
    let inner = &s[open + 1..s.len() - 1];
    Some(
        inner
            .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
            .filter(|a| !a.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

/// 通道值：百分比按 `full` 换算。
fn channel(a: &str, full: f32) -> Option<f32> {
    if let Some(p) = a.strip_suffix('%') {
        return p.trim().parse::<f32>().ok().map(|v| v / 100.0 * full);
    }
    let v = a.trim().parse::<f32>().ok()?;
    Some(if full == 1.0 && v > 1.0 { v / 100.0 } else { v })
}

fn hsl(h: f32, s: f32, l: f32) -> Rgb {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h.rem_euclid(360.0)) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let v = |t: f32| ((t + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgb(v(r), v(g), v(b))
}

fn named(s: &str) -> Option<Rgb> {
    let rgb = match s {
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "lime" => (0, 255, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "cyan" | "aqua" => (0, 255, 255),
        "magenta" | "fuchsia" => (255, 0, 255),
        "gray" | "grey" => (128, 128, 128),
        "silver" => (192, 192, 192),
        "maroon" => (128, 0, 0),
        "olive" => (128, 128, 0),
        "navy" => (0, 0, 128),
        "purple" => (128, 0, 128),
        "teal" => (0, 128, 128),
        "orange" => (255, 165, 0),
        "pink" => (255, 192, 203),
        "brown" => (165, 42, 42),
        "gold" => (255, 215, 0),
        "violet" => (238, 130, 238),
        "indigo" => (75, 0, 130),
        "coral" => (255, 127, 80),
        "salmon" => (250, 128, 114),
        "khaki" => (240, 230, 140),
        "beige" => (245, 245, 220),
        "ivory" => (255, 255, 240),
        "lavender" => (230, 230, 250),
        "tan" => (210, 180, 140),
        "turquoise" => (64, 224, 208),
        "skyblue" => (135, 206, 235),
        "lightblue" => (173, 216, 230),
        "lightgreen" => (144, 238, 144),
        "lightgray" | "lightgrey" => (211, 211, 211),
        "lightyellow" => (255, 255, 224),
        "lightpink" => (255, 182, 193),
        "darkblue" => (0, 0, 139),
        "darkgreen" => (0, 100, 0),
        "darkred" => (139, 0, 0),
        "darkgray" | "darkgrey" => (169, 169, 169),
        "darkorange" => (255, 140, 0),
        "orangered" => (255, 69, 0),
        "royalblue" => (65, 105, 225),
        "steelblue" => (70, 130, 180),
        "dodgerblue" => (30, 144, 255),
        "deepskyblue" => (0, 191, 255),
        "aquamarine" => (127, 255, 212),
        "chartreuse" => (127, 255, 0),
        "crimson" => (220, 20, 60),
        "tomato" => (255, 99, 71),
        "orchid" => (218, 112, 214),
        "plum" => (221, 160, 221),
        "wheat" => (245, 222, 179),
        "whitesmoke" => (245, 245, 245),
        "gainsboro" => (220, 220, 220),
        "honeydew" => (240, 255, 240),
        "mintcream" => (245, 255, 250),
        "aliceblue" => (240, 248, 255),
        "lemonchiffon" => (255, 250, 205),
        "peachpuff" => (255, 218, 185),
        "seagreen" => (46, 139, 87),
        "forestgreen" => (34, 139, 34),
        "limegreen" => (50, 205, 50),
        "yellowgreen" => (154, 205, 50),
        "slategray" | "slategrey" => (112, 128, 144),
        "dimgray" | "dimgrey" => (105, 105, 105),
        "firebrick" => (178, 34, 34),
        "chocolate" => (210, 105, 30),
        "sienna" => (160, 82, 45),
        "goldenrod" => (218, 165, 32),
        _ => return None,
    };
    Some(Rgb(rgb.0, rgb.1, rgb.2))
}

/// 线型：`stroke-dasharray` 非空即虚线。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Dash {
    /// 实线。
    #[default]
    Solid,
    /// 虚线。
    Dashed,
}

/// 从 mermaid 样式声明里取出的、本库用得到的属性。没写的为 `None`。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StyleProps {
    /// 填充色（`fill`）。
    pub fill: Option<Rgb>,
    /// 显式写了 `fill:none` / `transparent`。
    pub fill_none: bool,
    /// 描边色（`stroke`）。
    pub stroke: Option<Rgb>,
    /// 文字色（`color`）。
    pub color: Option<Rgb>,
    /// 描边宽度（`stroke-width`，按 px 数值）。
    pub stroke_width: Option<f32>,
    /// 虚线（`stroke-dasharray`）。
    pub dash: Option<Dash>,
    /// 粗体（`font-weight: bold` 或 ≥ 600）。
    pub bold: Option<bool>,
    /// 斜体（`font-style: italic`）。
    pub italic: Option<bool>,
}

impl StyleProps {
    /// 解析 `fill:#f9f,stroke:#333,stroke-width:4px`；返回不认识的属性名，调用方决定是否警告。
    pub fn parse(decl: &str) -> (StyleProps, Vec<String>) {
        let mut props = StyleProps::default();
        let mut unknown = Vec::new();
        for item in split_top_level(decl, &[',', ';']) {
            let Some((key, value)) = item.split_once(':') else {
                if !item.trim().is_empty() {
                    unknown.push(item.trim().to_string());
                }
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim().trim_end_matches("!important").trim();
            match key.as_str() {
                "fill" | "background" | "background-color" => {
                    let lower = value.to_ascii_lowercase();
                    if lower == "none" || lower == "transparent" {
                        props.fill_none = true;
                    } else {
                        props.fill = parse_color(value);
                    }
                }
                "stroke" | "border-color" => props.stroke = parse_color(value),
                "color" => props.color = parse_color(value),
                "stroke-width" => {
                    props.stroke_width = value
                        .trim_end_matches("px")
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite())
                }
                "stroke-dasharray" => {
                    let v = value.trim();
                    props.dash = Some(if v.is_empty() || v == "0" || v == "none" {
                        Dash::Solid
                    } else {
                        Dash::Dashed
                    });
                }
                "font-weight" => {
                    let v = value.to_ascii_lowercase();
                    props.bold = Some(
                        v == "bold"
                            || v == "bolder"
                            || v.parse::<u32>().map(|w| w >= 600).unwrap_or(false),
                    );
                }
                "font-style" => props.italic = Some(value.eq_ignore_ascii_case("italic")),
                "" => {}
                // 字号、字体、透明度、圆角等终端与布局都用不上，静默忽略。
                "font-size" | "font-family" | "opacity" | "fill-opacity" | "stroke-opacity"
                | "rx" | "ry" | "stroke-linecap" | "stroke-linejoin" | "padding" | "text-align"
                | "line-height" | "letter-spacing" | "text-decoration" | "stroke-dashoffset"
                | "animation" | "transition" => {}
                other => unknown.push(other.to_string()),
            }
        }
        (props, unknown)
    }

    /// 用 `other` 里写了的属性覆盖自己（后写的优先）。
    pub fn merge(&mut self, other: &StyleProps) {
        if other.fill.is_some() || other.fill_none {
            self.fill = other.fill;
            self.fill_none = other.fill_none;
        }
        macro_rules! take {
            ($($f:ident),*) => { $( if other.$f.is_some() { self.$f = other.$f; } )* };
        }
        take!(stroke, color, stroke_width, dash, bold, italic);
    }

    /// 什么都没写。
    pub fn is_empty(&self) -> bool {
        *self == StyleProps::default()
    }
}

/// 按分隔符切分，括号里的分隔符不算（`rgb(1,2,3)`）。
pub(crate) fn split_top_level<'a>(s: &'a str, seps: &[char]) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            c if depth <= 0 && seps.contains(&c) => {
                out.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_rgb_hsl_and_named_colors() {
        assert_eq!(parse_color("#f9f"), Some(Rgb(255, 153, 255)));
        assert_eq!(parse_color("#336699"), Some(Rgb(0x33, 0x66, 0x99)));
        assert_eq!(parse_color("rgb(10, 20, 30)"), Some(Rgb(10, 20, 30)));
        assert_eq!(parse_color("rgba(10,20,30,0.5)"), Some(Rgb(10, 20, 30)));
        assert_eq!(parse_color("hsl(0, 100%, 50%)"), Some(Rgb(255, 0, 0)));
        assert_eq!(parse_color("Orange"), Some(Rgb(255, 165, 0)));
        assert_eq!(parse_color("#12"), None);
        assert_eq!(parse_color("nonsense"), None);
    }

    #[test]
    fn style_declaration_keeps_rgb_commas_together() {
        let (p, unknown) = StyleProps::parse(
            "fill:rgb(1,2,3),stroke:#333,stroke-width:4px,color:#fff,stroke-dasharray: 5 5,foo:1",
        );
        assert_eq!(p.fill, Some(Rgb(1, 2, 3)));
        assert_eq!(p.stroke, Some(Rgb(0x33, 0x33, 0x33)));
        assert_eq!(p.stroke_width, Some(4.0));
        assert_eq!(p.color, Some(Rgb(255, 255, 255)));
        assert_eq!(p.dash, Some(Dash::Dashed));
        assert_eq!(unknown, vec!["foo".to_string()]);
    }
}

use crate::geom::FontSize;

/// 小字相对正文的比例（序列图片段条件、编号；mermaid 的 0.86 em）。
pub const SMALL_RATIO: f64 = 0.86;
/// 标题相对正文的比例（图标题；1.3 em）。
pub const TITLE_RATIO: f64 = 1.3;

/// 主题的字号角色：正文、小字、标题各是多少像素。布局按角色取字号，写进几何的是像素
/// （[`FontSize`]），画家与度量只认像素。
///
/// 两个构造按后端的原生数值类型换算：`diagram` 的像素度量一直按 `f64` 算 `em × 0.86`，egui 后端按
/// `f32` 算。两者的乘积在多数 em 下差一个 ulp，所以换算必须沿用各自的类型，迁移前后字号才逐位相同。
///
/// 示例：`FontRoles::scaled(16.0)` -> 正文 16、小字 13.76、标题 20.8。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontRoles {
    /// 正文。
    pub normal: FontSize,
    /// 小字。
    pub small: FontSize,
    /// 标题。
    pub title: FontSize,
}

impl FontRoles {
    /// 按正文字号（`f64`）换算。
    ///
    /// 示例：`FontRoles::scaled(14.0).small.get() -> 14.0 * 0.86`（`f64` 乘积）。
    pub fn scaled(em: f64) -> FontRoles {
        FontRoles {
            normal: FontSize::px(em),
            small: FontSize::px(em * SMALL_RATIO),
            title: FontSize::px(em * TITLE_RATIO),
        }
    }

    /// 按正文字号（`f32`，egui 后端）换算：乘积在 `f32` 里算，再无损放进 [`FontSize`]。
    ///
    /// 示例：`FontRoles::scaled_f32(14.0).small.get() as f32 -> 14f32 * 0.86f32`。
    pub fn scaled_f32(em: f32) -> FontRoles {
        let px = |v: f32| FontSize::px(f64::from(v));
        FontRoles {
            normal: px(em),
            small: px(em * SMALL_RATIO as f32),
            title: px(em * TITLE_RATIO as f32),
        }
    }
}
