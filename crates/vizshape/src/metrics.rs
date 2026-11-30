//! 量文字的后端接口。布局只通过 [`Metrics`] 知道"一段文字多宽、一行多高、坐标要不要取整"，
//! 所以同一份布局代码既能按字符格（终端）也能按像素（GUI）排。间距与形状内边距属于各个布局自己。

use crate::geom::Font;
use crate::text::Label;

/// 尺寸。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    /// 宽。
    pub w: f64,
    /// 高。
    pub h: f64,
}

impl Size {
    /// 构造。
    pub fn new(w: f64, h: f64) -> Size {
        Size { w, h }
    }
}

/// 后端的文字度量。
pub trait Metrics {
    /// 一行文字的宽度。
    fn text_width(&self, text: &str, font: Font) -> f64;
    /// 行高。
    fn line_height(&self, font: Font) -> f64;
    /// 坐标是否对齐到整数格（字符格后端）。
    ///
    /// 示例：终端的字符格度量 -> `true`；GUI 的像素度量 -> `false`（默认）。
    fn grid(&self) -> bool {
        false
    }
    /// 标签尺寸：最宽一行 × 行数。
    fn label_size(&self, label: &Label, font: Font) -> Size {
        let w = label
            .lines
            .iter()
            .map(|line| {
                line.iter()
                    .map(|s| {
                        self.text_width(
                            &s.text,
                            Font {
                                bold: font.bold || s.bold,
                                ..font
                            },
                        )
                    })
                    .sum::<f64>()
            })
            .fold(0.0, f64::max);
        Size::new(w, label.lines.len() as f64 * self.line_height(font))
    }
    /// 坐标对齐（字符格后端取整）。
    fn snap(&self, v: f64) -> f64 {
        if self.grid() { v.round() } else { v }
    }
    /// 对齐到格子中心（字符格后端：`k + 0.5`）。
    fn snap_mid(&self, v: f64) -> f64 {
        if self.grid() {
            (v - 0.5).round() + 0.5
        } else {
            v
        }
    }
    /// 截断到 `max` 宽，超出时以 `…` 结尾（G2 axis `labelAutoEllipsis`）：二分找出加上 `…` 后
    /// 仍不超过 `max` 的最长前缀。放得下时原样返回。字符格后端可以覆盖（逐字累加的写法）。
    ///
    /// 示例：宽度 = 字符数时，`ellipsis("abcdef", font, 4.0) -> "abc…"`，`ellipsis("ab", font, 4.0) -> "ab"`。
    fn ellipsis(&self, text: &str, font: Font, max: f64) -> String {
        if self.text_width(text, font) <= max {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let s: String = chars[..mid].iter().collect::<String>() + "…";
            if self.text_width(&s, font) <= max {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        chars[..lo].iter().collect::<String>() + "…"
    }

    /// 按宽度折行（G2 `wordWrap`）：空格处断开，中日韩文字（码位 > U+2E80）之间可以断开，超长词不拆
    /// （独占一行）。`\n` 是硬换行。
    ///
    /// 示例：宽度 = 字符数时，`wrap("ab cd ef", font, 5.0) -> ["ab cd", "ef"]`。
    fn wrap(&self, text: &str, font: Font, max: f64) -> Vec<String> {
        let mut out = Vec::new();
        for para in text.split('\n') {
            let mut line = String::new();
            let mut tokens: Vec<String> = Vec::new();
            let mut word = String::new();
            for ch in para.chars() {
                if ch == ' ' {
                    word.push(ch);
                    tokens.push(std::mem::take(&mut word));
                } else if (ch as u32) > 0x2E80 {
                    if !word.is_empty() {
                        tokens.push(std::mem::take(&mut word));
                    }
                    tokens.push(ch.to_string());
                } else {
                    word.push(ch);
                }
            }
            if !word.is_empty() {
                tokens.push(word);
            }
            for tok in tokens {
                let candidate = format!("{line}{tok}");
                if !line.is_empty() && self.text_width(candidate.trim_end(), font) > max {
                    out.push(line.trim_end().to_string());
                    line = tok.trim_start().to_string();
                } else {
                    line = candidate;
                }
            }
            out.push(line.trim_end().to_string());
        }
        out
    }
}
