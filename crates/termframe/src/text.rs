//! 显示宽度、裁剪与 ANSI 文本工具。

use unicode_width::UnicodeWidthChar;

/// 字符串的终端显示宽度（不解析 ANSI）。
///
/// 适用场景：纯文本布局。示例：`display_width("中a") == 3`。
pub fn display_width(text: &str) -> usize {
    if text.is_ascii() {
        return text.bytes().filter(|byte| !byte.is_ascii_control()).count();
    }
    text.chars()
        .map(|ch| UnicodeWidthChar::width(ch).unwrap_or(0))
        .sum()
}

/// 按显示宽度折行，宽字符不切半。
///
/// 适用场景：弹窗提示、状态行。示例：`wrap_display_text("中文ab", 4) == ["中文", "ab"]`。
pub fn wrap_display_text(text: &str, width: u16) -> Vec<String> {
    let limit = usize::from(width.max(1));
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = 0_usize;
    for ch in text.chars() {
        let char_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used > 0 && used + char_width > limit {
            lines.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(ch);
        used += char_width;
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// 按显示宽度裁剪，宽字符不会被切半。
///
/// 适用场景：固定宽度标签。示例：`clip_text("中文", 3) == "中"`。
pub fn clip_text(text: &str, width: u16) -> String {
    clip_text_to(text, usize::from(width)).to_string()
}

/// 按显示宽度裁剪，返回原字符串的前缀切片（不分配）。
pub fn clip_text_to(text: &str, width: usize) -> &str {
    let mut used = 0;
    for (index, ch) in text.char_indices() {
        let next = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + next > width {
            return &text[..index];
        }
        used += next;
    }
    text
}

/// 裁剪并用空格补齐到固定显示宽度。
///
/// 适用场景：带背景色的行需要完整覆盖命中区域。示例：`("abc", 5) -> "abc  "`。
pub fn pad_to_width(text: &str, width: u16) -> String {
    let clipped = clip_text_to(text, usize::from(width));
    let padding = usize::from(width).saturating_sub(display_width(clipped));
    let mut out = String::with_capacity(clipped.len() + padding);
    out.push_str(clipped);
    out.extend(std::iter::repeat_n(' ', padding));
    out
}

/// 计算忽略 CSI 控制序列后的显示宽度；`ECH`（`CSI n X`）计入覆盖的列数。
///
/// 适用场景：overlay 覆盖范围。热路径：按字节扫描，ASCII 直接计 1 列，只有非 ASCII 才查宽度表。
/// 示例：`ansi_display_width("\x1b[31mab\x1b[0m") == 2`。
pub fn ansi_display_width(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut width = 0;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == 0x1b {
            if bytes.get(index + 1) != Some(&b'[') {
                // 非 CSI 转义只跳过 ESC 后一个字符。
                index += 1;
                if let Some(next) = text[index..].chars().next() {
                    index += next.len_utf8();
                }
                continue;
            }
            index += 2;
            let mut param = 0_usize;
            while index < bytes.len() {
                let byte = bytes[index];
                index += 1;
                if (0x40..=0x7e).contains(&byte) {
                    // ECH 不移动光标，但会覆盖对应列；重叠判断必须计入。
                    if byte == b'X' {
                        width += param.max(1);
                    }
                    break;
                }
                param = if byte.is_ascii_digit() {
                    param
                        .saturating_mul(10)
                        .saturating_add(usize::from(byte - b'0'))
                } else {
                    0
                };
            }
            continue;
        }
        if byte < 0x80 {
            if !byte.is_ascii_control() {
                width += 1;
            }
            index += 1;
            continue;
        }
        let ch = text[index..].chars().next().unwrap_or('\u{fffd}');
        if !ch.is_control() {
            width += UnicodeWidthChar::width(ch).unwrap_or(0);
        }
        index += ch.len_utf8();
    }
    width
}

/// 取 ANSI 文本的列区间 `[skip, skip + take)`。
///
/// 转义序列都是零宽，原样保留以维持样式（SGR、OSC 超链接）；区间外的字符丢弃，被边界切开的
/// 宽字符换成空格；ECH（擦除 n 列、不移动光标）按与区间的交集改写列数。
///
/// 适用场景：横向滚动的画布裁出可见列。示例：`("\x1b[31mabcdef\x1b[0m", 2, 3)` ->
/// `"\x1b[31mcde\x1b[0m"`；`("中a", 1, 2)` -> `" a"`。
pub fn ansi_slice_columns(text: &str, skip: usize, take: usize) -> String {
    let end = skip.saturating_add(take);
    let mut out = String::with_capacity(text.len());
    let mut column = 0_usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    let mut sequence = String::from("\x1b[");
                    let mut param = 0_usize;
                    let mut final_byte = None;
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            final_byte = Some(next);
                            break;
                        }
                        sequence.push(next);
                        param = match next.to_digit(10) {
                            Some(digit) => param.saturating_mul(10).saturating_add(digit as usize),
                            None => 0,
                        };
                    }
                    match final_byte {
                        // ECH 覆盖 [column, column + n)、不移动光标：只保留与区间的交集。
                        // 起点在区间左侧时光标正落在区间起点，从那里擦除即可。
                        Some('X') => {
                            let lo = column.max(skip);
                            let hi = (column + param.max(1)).min(end);
                            if lo < hi {
                                out.push_str(&format!("\x1b[{}X", hi - lo));
                            }
                        }
                        Some(final_byte) => {
                            out.push_str(&sequence);
                            out.push(final_byte);
                        }
                        None => out.push_str(&sequence),
                    }
                }
                Some(']') => {
                    // OSC：原样复制到 BEL 或 ST。
                    out.push(ch);
                    while let Some(next) = chars.next() {
                        out.push(next);
                        if next == '\u{7}' {
                            break;
                        }
                        if next == '\x1b' && chars.peek() == Some(&'\\') {
                            out.push(chars.next().unwrap_or('\\'));
                            break;
                        }
                    }
                }
                _ => {
                    out.push(ch);
                    if let Some(next) = chars.next() {
                        out.push(next);
                    }
                }
            }
            continue;
        }
        if ch.is_control() {
            continue;
        }
        let width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if width == 0 {
            // 组合字符跟随前一个可见字符。
            if column > skip && column <= end {
                out.push(ch);
            }
            continue;
        }
        let lo = column.max(skip);
        let hi = (column + width).min(end);
        if lo < hi {
            if lo == column && hi == column + width {
                out.push(ch);
            } else {
                out.extend(std::iter::repeat_n(' ', hi - lo));
            }
        }
        column += width;
    }
    out
}

/// 去掉 CSI 序列，宽字符后补空格，使返回文本的字符下标等于终端列号。
///
/// 适用场景：在已编码的 ANSI 行里做点击命中、链接识别。示例：彩色 `中a` -> `"中 a"`。
pub fn ansi_plain_columns(ansi: &str) -> String {
    let mut text = String::with_capacity(ansi.len());
    let mut chars = ansi.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        // ECH 覆盖的列视为空白。
                        if next == 'X' {
                            break;
                        }
                        break;
                    }
                }
            } else {
                chars.next();
            }
            continue;
        }
        text.push(ch);
        for _ in 1..UnicodeWidthChar::width(ch).unwrap_or(1) {
            text.push(' ');
        }
    }
    let trimmed = text.trim_end_matches(' ').len();
    text.truncate(trimmed);
    text
}

/// 计算一条 SGR 参数序列执行后的下划线状态。
///
/// 适用场景：注入 hover 下划线时跟踪原文样式。示例：`"0;38;2;4;4;4"` -> false，`"4"` -> true。
pub fn sgr_underline_after(params: &str, underline: bool) -> bool {
    let mut underline = underline;
    let mut codes = params.split(';');
    while let Some(code) = codes.next() {
        match code.parse::<u16>().unwrap_or(0) {
            0 | 24 => underline = false,
            4 => underline = true,
            // 扩展色的 RGB/索引参数不能被误读成 0 或 4。
            38 | 48 | 58 => match codes.next() {
                Some("2") => {
                    codes.nth(2);
                }
                Some("5") => {
                    codes.next();
                }
                _ => {}
            },
            _ => {}
        }
    }
    underline
}

/// 给 ANSI 行的指定列区间注入下划线，保留原有颜色并在结束后恢复原文自身的下划线状态。
///
/// 适用场景：嵌入终端输出的链接 hover。示例：列 3..8 -> 只给路径加下划线。
pub fn underline_ansi_columns(ansi: &str, start: usize, end: usize) -> String {
    if start >= end {
        return ansi.to_string();
    }
    #[derive(Clone, Copy)]
    enum EscapeState {
        Text,
        Escape,
        Csi,
    }

    let mut output = String::with_capacity(ansi.len() + 16);
    let mut state = EscapeState::Text;
    let mut column = 0_usize;
    let mut underlined = false;
    // 行编码只输出样式差量：hover 结束时必须恢复原文自身的下划线状态。
    let mut source_underline = false;
    let mut csi_start = 0;
    for ch in ansi.chars() {
        match state {
            EscapeState::Text if ch == '\u{1b}' => {
                output.push(ch);
                state = EscapeState::Escape;
            }
            EscapeState::Text => {
                if !underlined && (start..end).contains(&column) {
                    if !source_underline {
                        output.push_str("\x1b[4m");
                    }
                    underlined = true;
                }
                output.push(ch);
                column = column.saturating_add(UnicodeWidthChar::width(ch).unwrap_or(1));
                if underlined && column >= end {
                    if !source_underline {
                        output.push_str("\x1b[24m");
                    }
                    underlined = false;
                }
            }
            EscapeState::Escape => {
                output.push(ch);
                state = if ch == '[' {
                    csi_start = output.len();
                    EscapeState::Csi
                } else {
                    EscapeState::Text
                };
            }
            EscapeState::Csi => {
                output.push(ch);
                if ('@'..='~').contains(&ch) {
                    state = EscapeState::Text;
                    if ch == 'm' {
                        let params = &output[csi_start..output.len() - 1];
                        source_underline = sgr_underline_after(params, source_underline);
                        if underlined && !source_underline {
                            output.push_str("\x1b[4m");
                        }
                    }
                }
            }
        }
    }
    if underlined && !source_underline {
        output.push_str("\x1b[24m");
    }
    output
}

#[cfg(test)]
#[path = "text_test.rs"]
mod tests;
