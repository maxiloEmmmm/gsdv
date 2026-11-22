//! 专用 mark 的注册与共用小工具：gauge、liquid、image、wordCloud、beeswarm、density、
//! heatmap、connector、path、shape。
//!
//! 移植自 AntV G2 v5（MIT），`src/mark/*.ts` 与对应的 `src/shape/*`；终端做法见各文件头。
//! 复合 mark（gauge、liquid、wordCloud）展开出的子 mark 带 `_part` 标记，同一个实现按
//! 标记决定几何与绘制；展开只发生一次（带标记的 mark 不再展开）。

use super::Registry;
use crate::color::Rgb;
use crate::opts::Opt;

/// 注册全部专用 mark。
pub fn register(r: &mut Registry) {
    r.register("gauge", super::gauge::Gauge);
    r.register("liquid", super::gauge::Liquid);
    r.register("image", super::annot::Image);
    r.register("connector", super::annot::Connector);
    r.register("path", super::annot::PathMark);
    r.register("shape", super::annot::ShapeMark);
    r.register("wordCloud", super::cloud::WordCloud);
    r.register("beeswarm", super::cloud::Beeswarm);
    r.register("density", super::field::Density);
    r.register("heatmap", super::field::Heatmap);
}

/// 复合 mark 展开后的子 mark 标记。
pub fn part(opts: &Opt) -> Option<&str> {
    opts.get("_part").str()
}

/// G2 `subObject`：取出带前缀的样式键并去掉前缀（`arcShape` → `shape`）。
pub fn sub_object(style: &Opt, prefix: &str) -> Opt {
    let mut out = Opt::obj();
    let Some(o) = style.as_obj() else { return out };
    for (k, v) in o.iter() {
        let Some(rest) = k.strip_prefix(prefix) else {
            continue;
        };
        let mut chars = rest.chars();
        let Some(first) = chars.next() else { continue };
        if !first.is_ascii_uppercase() {
            continue;
        }
        let key: String = first.to_ascii_lowercase().to_string() + chars.as_str();
        out.obj_mut().set(&key, v.clone());
    }
    out
}

/// 解析颜色；G2 渐变字符串（`l(0):0:#a 1:#b`、`r(...)`）取首尾两色的中间色。
pub fn color_or_gradient(text: &str) -> Option<Rgb> {
    if let Some(c) = Rgb::parse(text) {
        return Some(c);
    }
    let t = text.trim();
    if !(t.starts_with("l(") || t.starts_with("r(") || t.starts_with("p(")) {
        return None;
    }
    let body = t.split_once("):").map_or(t, |(_, b)| b);
    let stops: Vec<Rgb> = body
        .split_whitespace()
        .filter_map(|s| s.split_once(':').and_then(|(_, c)| Rgb::parse(c)))
        .collect();
    match (stops.first(), stops.last()) {
        (Some(&a), Some(&b)) => Some(a.lerp(b, 0.5)),
        _ => None,
    }
}

/// 样式里的颜色（支持渐变字符串）。
pub fn style_rgb(style: &Opt, key: &str) -> Option<Rgb> {
    style.get(key).str().and_then(color_or_gradient)
}

/// 长度：`"50%"` 按 `total` 取比例；数字按 px 换算（`px_per_cell` 像素一格）。
pub fn length(o: &Opt, total: f64, px_per_cell: f64) -> Option<f64> {
    match o {
        Opt::Str(s) => {
            let s = s.trim();
            if let Some(p) = s.strip_suffix('%') {
                p.trim().parse::<f64>().ok().map(|v| v / 100.0 * total)
            } else {
                s.parse::<f64>().ok().map(|v| v / px_per_cell)
            }
        }
        Opt::Num(n) => Some(n / px_per_cell),
        _ => None,
    }
}

/// 比例：`"50%"` → 0.5；数字原样。
pub fn ratio(o: &Opt) -> Option<f64> {
    match o {
        Opt::Str(s) => s
            .trim()
            .strip_suffix('%')
            .and_then(|p| p.trim().parse::<f64>().ok())
            .map(|v| v / 100.0),
        Opt::Num(n) => Some(*n),
        _ => None,
    }
}

/// G2 示例导出的 JS 字符串里常有 `\uXXXX` 转义；表达式解析器不认识，这里先还原。
pub fn unescape_unicode(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && chars.get(i + 1) == Some(&'u') && i + 6 <= chars.len() {
            let hex: String = chars[i + 2..i + 6].iter().collect();
            if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                out.push(c);
                i += 6;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// 点是否在多边形内（偶奇规则）。
pub fn inside(poly: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut hit = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            hit = !hit;
        }
        j = i;
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opt;

    #[test]
    fn sub_object_strips_prefix_and_lowercases() {
        let style =
            opt! {"arcShape" => "round", "arcLineWidth" => 2.0, "archive" => 1.0, "pin" => 1.0};
        let arc = sub_object(&style, "arc");
        assert_eq!(arc.get("shape").str(), Some("round"));
        assert_eq!(arc.get("lineWidth").num(), Some(2.0));
        assert!(arc.get("hive").is_null(), "前缀后必须是大写字母");
    }

    #[test]
    fn gradient_string_resolves_to_mid_color() {
        let c = color_or_gradient("l(0):0:#000000 1:#ffffff").unwrap();
        assert!(c.0 > 120 && c.0 < 135);
        assert_eq!(color_or_gradient("#ff0000"), Some(Rgb(255, 0, 0)));
        assert_eq!(color_or_gradient("nonsense"), None);
    }

    #[test]
    fn unicode_escapes_are_restored() {
        assert_eq!(unescape_unicode("'\\u5F97\\u5206'"), "'得分'");
        assert_eq!(unescape_unicode("a\\uZZZZ"), "a\\uZZZZ");
    }

    #[test]
    fn length_accepts_percent_and_px() {
        assert_eq!(length(&Opt::from("50%"), 40.0, 8.0), Some(20.0));
        assert_eq!(length(&Opt::from(16.0), 40.0, 8.0), Some(2.0));
        assert_eq!(length(&Opt::Null, 40.0, 8.0), None);
    }
}
