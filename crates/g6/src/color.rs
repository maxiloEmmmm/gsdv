//! 颜色：CSS 颜色带透明度解析，按画布背景预混（终端与几何 IR 都没有 alpha）。

use vizshape::style::{Rgb, parse_color};

/// 解析颜色与 alpha：`rgba(r,g,b,a)`、`hsla(…)`、`#rrggbbaa`、`#rgba` 取 alpha，其余 alpha 为 1；
/// `transparent` / `none` / 不认识的返回 `None`。
///
/// 示例：`"rgba(0,0,0,0.5)"` -> `(Rgb(0,0,0), 0.5)`；`"#1783ff"` -> `(Rgb(23,131,255), 1.0)`。
pub fn parse(s: &str) -> Option<(Rgb, f32)> {
    let t = s.trim().to_ascii_lowercase();
    let rgb = parse_color(&t)?;
    let alpha = if let Some(inner) = t
        .strip_prefix("rgba(")
        .or_else(|| t.strip_prefix("hsla("))
        .and_then(|r| r.strip_suffix(')'))
    {
        inner
            .split([',', '/'])
            .nth(3)
            .and_then(|a| {
                let a = a.trim();
                match a.strip_suffix('%') {
                    Some(p) => p.trim().parse::<f32>().ok().map(|v| v / 100.0),
                    None => a.parse::<f32>().ok(),
                }
            })
            .unwrap_or(1.0)
    } else if let Some(hex) = t.strip_prefix('#') {
        match hex.len() {
            8 => u8::from_str_radix(&hex[6..8], 16).map_or(1.0, |v| v as f32 / 255.0),
            4 => u8::from_str_radix(&hex[3..4], 16).map_or(1.0, |v| v as f32 / 15.0),
            _ => 1.0,
        }
    } else {
        1.0
    };
    Some((rgb, alpha.clamp(0.0, 1.0)))
}

/// 颜色按 `alpha` 盖在背景上。示例：白底上 50% 的黑 -> `Rgb(128,128,128)`。
pub fn over(c: Rgb, alpha: f32, bg: Rgb) -> Rgb {
    bg.mix(c, alpha.clamp(0.0, 1.0))
}
