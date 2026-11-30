//! 标签文字：mermaid 的实体（`#quot;` / `&amp;`）、`<br>` 换行、少量 HTML 标签、
//! Markdown 字符串（`` "`**粗** _斜_`" ``）统一转成按行、按样式分段的 [`Label`]，以及按宽度折行（[`Wrap`]）。

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub use vizshape::text::{Label, Line, Span};

/// [`Label`] 的折行（布局用；按显示宽度断词、CJK 逐字断开需要 Unicode 宽度表，所以不在 vizshape）。
pub trait Wrap {
    /// 按显示宽度折行（`max` 是每行最多的列数 / 单位）；超长的单词按字符断开。
    ///
    /// 示例：`"hello world"` 按 `max = 6`、每字 1 列 -> 两行 `hello` / `world`。
    fn wrapped(&self, max: f64, measure: &dyn Fn(&str) -> f64) -> Label;
}

impl Wrap for Label {
    fn wrapped(&self, max: f64, measure: &dyn Fn(&str) -> f64) -> Label {
        if max <= 0.0 {
            return self.clone();
        }
        let mut out = Vec::new();
        for line in &self.lines {
            let mut cur: Line = Vec::new();
            let mut cur_w = 0.0;
            for span in line {
                for word in split_words(&span.text) {
                    let w = measure(word);
                    let is_space = word.trim().is_empty();
                    if cur_w + w > max && cur_w > 0.0 {
                        if is_space {
                            continue;
                        }
                        out.push(std::mem::take(&mut cur));
                        cur_w = 0.0;
                    }
                    if is_space && cur_w == 0.0 {
                        continue;
                    }
                    if w > max {
                        // 长单词按字符断开。
                        for ch in word.chars() {
                            let mut b = [0u8; 4];
                            let cw = measure(ch.encode_utf8(&mut b));
                            if cur_w + cw > max && cur_w > 0.0 {
                                out.push(std::mem::take(&mut cur));
                                cur_w = 0.0;
                            }
                            push_text(&mut cur, span, &ch.to_string());
                            cur_w += cw;
                        }
                        continue;
                    }
                    push_text(&mut cur, span, word);
                    cur_w += w;
                }
            }
            out.push(cur);
        }
        Label { lines: out }.normalized()
    }
}

fn push_text(line: &mut Line, like: &Span, text: &str) {
    if let Some(last) = line.last_mut()
        && last.bold == like.bold
        && last.italic == like.italic
        && last.code == like.code
    {
        last.text.push_str(text);
        return;
    }
    line.push(Span {
        text: text.to_string(),
        bold: like.bold,
        italic: like.italic,
        code: like.code,
    });
}

/// 切成单词与空白；CJK 等宽字符各自成词（可以在任意两个之间折行）。
fn split_words(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev: Option<u8> = None; // 0 空白，1 单词，2 宽字符
    for (i, c) in s.char_indices() {
        let class = if c.is_whitespace() {
            0
        } else if c.width().unwrap_or(0) >= 2 {
            2
        } else {
            1
        };
        if let Some(p) = prev
            && (p != class || class == 2)
        {
            out.push(&s[start..i]);
            start = i;
        }
        prev = Some(class);
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// 显示宽度（终端列数）。
pub fn display_width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// 解析标签源码。`markdown` 为 true 时按 Markdown 字符串处理（源码里的换行即换行，
/// 支持 `**粗**` / `*斜*` / `` `代码` ``）；否则只处理实体、`<br>` 与少量 HTML 标签。
/// 超过 `max_chars` 的部分截断，返回值第二项表示是否截断。
pub fn parse_label(src: &str, markdown: bool, max_chars: usize) -> (Label, bool) {
    let mut truncated = false;
    let src: String = if src.chars().count() > max_chars {
        truncated = true;
        let mut s: String = src.chars().take(max_chars).collect();
        s.push('…');
        s
    } else {
        src.to_string()
    };
    let decoded = decode_entities(&src);
    let mut lines: Vec<Line> = vec![Vec::new()];
    let mut style = Span::default();
    let mut buf = String::new();
    let flush = |buf: &mut String, lines: &mut Vec<Line>, style: &Span| {
        if !buf.is_empty() {
            let mut s = style.clone();
            s.text = std::mem::take(buf);
            lines.last_mut().expect("至少一行").push(s);
        }
    };
    let chars: Vec<char> = decoded.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            if markdown {
                flush(&mut buf, &mut lines, &style);
                lines.push(Vec::new());
                // 去掉下一行的缩进。
                i += 1;
                while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                    i += 1;
                }
                continue;
            }
            buf.push(' ');
            i += 1;
            continue;
        }
        if c == '<'
            && let Some((tag, len)) = html_tag(&chars[i..])
        {
            flush(&mut buf, &mut lines, &style);
            match tag.as_str() {
                "br" => lines.push(Vec::new()),
                "b" | "strong" => style.bold = true,
                "/b" | "/strong" => style.bold = false,
                "i" | "em" => style.italic = true,
                "/i" | "/em" => style.italic = false,
                "code" => style.code = true,
                "/code" => style.code = false,
                _ => {}
            }
            i += len;
            continue;
        }
        if markdown {
            if (c == '*' || c == '_') && i + 1 < chars.len() && chars[i + 1] == c {
                flush(&mut buf, &mut lines, &style);
                style.bold = !style.bold;
                i += 2;
                continue;
            }
            if c == '*' || (c == '_' && word_boundary(&chars, i)) {
                flush(&mut buf, &mut lines, &style);
                style.italic = !style.italic;
                i += 1;
                continue;
            }
            if c == '`' {
                flush(&mut buf, &mut lines, &style);
                style.code = !style.code;
                i += 1;
                continue;
            }
            if c == '\\' && i + 1 < chars.len() && "*_`\\".contains(chars[i + 1]) {
                buf.push(chars[i + 1]);
                i += 2;
                continue;
            }
        }
        // Font Awesome 图标（`fa:fa-car`、`fab:fa-github`）：有等价的单宽 Unicode 符号就画符号，
        // 否则去掉（终端与 egui 都没有图标字体；文字本身承载意思）。
        if c == 'f' && (i == 0 || chars[i - 1].is_whitespace() || chars[i - 1] == '>') {
            let prefix = ["fa:fa-", "fab:fa-", "fas:fa-", "far:fa-", "fak:fa-"]
                .iter()
                .map(|p| p.chars().collect::<Vec<char>>())
                .find(|p| chars[i..].starts_with(p));
            if let Some(p) = prefix {
                let mut j = i + p.len();
                while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '-') {
                    j += 1;
                }
                let name: String = chars[i + p.len()..j].iter().collect();
                if let Some(g) = fa_glyph(&name) {
                    buf.push_str(g);
                } else if chars.get(j) == Some(&' ') {
                    // 图标去掉后不留开头的空格（`fa:fa-car Car` -> `Car`）。
                    j += 1;
                }
                i = j;
                continue;
            }
        }
        buf.push(if c == '\t' { ' ' } else { c });
        i += 1;
    }
    flush(&mut buf, &mut lines, &style);
    (Label { lines }.normalized(), truncated)
}

/// Font Awesome 图标名 → 单宽 Unicode 符号（终端按 1 列；egui 默认字体与 mermaid 字体里都有，✓ 没有所以用 √）。
///
/// 为什么只挑这些：emoji 在终端里宽度不一致（有的终端按 2 列画 `⚙`），图标字体又不能假定存在；
/// 只映射有公认等价符号的图标，其余返回 `None`（去掉图标，保留文字）。
///
/// 示例：`"check"` -> `Some("√")`；`"cogs"` -> `None`。
fn fa_glyph(name: &str) -> Option<&'static str> {
    Some(match name {
        "check" | "check-circle" | "circle-check" => "√",
        "times" | "xmark" | "close" => "×",
        "circle" => "●",
        "square" => "■",
        "star" => "★",
        "arrow-right" | "long-arrow-right" => "→",
        "arrow-left" | "long-arrow-left" => "←",
        "arrow-up" => "↑",
        "arrow-down" => "↓",
        "plus" => "+",
        "minus" => "−",
        _ => return None,
    })
}

/// `_` 只有在单词边界才算斜体标记（`snake_case` 不算）。
fn word_boundary(chars: &[char], i: usize) -> bool {
    let before = i == 0 || !chars[i - 1].is_alphanumeric();
    let after = i + 1 >= chars.len() || !chars[i + 1].is_alphanumeric();
    before || after
}

/// 识别 `<br>`、`<br/>`、`<b>`、`</i>`、`<span style=…>` 等标签，返回小写标签名（闭合标签带 `/`）与长度。
fn html_tag(chars: &[char]) -> Option<(String, usize)> {
    let end = chars.iter().take(200).position(|&c| c == '>')?;
    let inner: String = chars[1..end].iter().collect();
    let inner = inner.trim().trim_end_matches('/').trim();
    let (closing, name_part) = match inner.strip_prefix('/') {
        Some(rest) => (true, rest),
        None => (false, inner),
    };
    let name: String = name_part
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    const KNOWN: &[&str] = &[
        "br", "b", "strong", "i", "em", "u", "s", "del", "sub", "sup", "span", "a", "code",
        "small", "big", "font", "p", "div", "mark", "kbd", "img",
    ];
    if name.is_empty() || !KNOWN.contains(&name.as_str()) {
        return None;
    }
    // `<b` 后面必须是空白、`/` 或 `>`，避免把 `<bob>` 当成 `<b>`。
    let rest = &name_part[name.len()..];
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    Some((if closing { format!("/{name}") } else { name }, end + 1))
}

/// mermaid 实体：`#quot;`、`#35;`、`#x23;`，以及 HTML 的 `&amp;`、`&#35;`。
pub fn decode_entities(s: &str) -> String {
    if !s.contains('#') && !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find(['#', '&']) {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let lead = tail.as_bytes()[0];
        let body = &tail[1..];
        let body = if lead == b'&' {
            body.strip_prefix('#').unwrap_or(body)
        } else {
            body
        };
        let skip = tail.len() - body.len();
        let mut window = body.len().min(12);
        while !body.is_char_boundary(window) {
            window -= 1;
        }
        if let Some(semi) = body[..window].find(';') {
            let name = &body[..semi];
            let numeric_html = lead == b'&' && tail[1..].starts_with('#');
            if let Some(ch) = entity(name, lead == b'&' && !numeric_html) {
                out.push(ch);
                rest = &tail[skip + semi + 1..];
                continue;
            }
        }
        out.push(lead as char);
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

fn entity(name: &str, named_only: bool) -> Option<char> {
    if !named_only {
        if let Some(hex) = name.strip_prefix('x').or_else(|| name.strip_prefix('X'))
            && let Ok(v) = u32::from_str_radix(hex, 16)
        {
            return char::from_u32(v).filter(|c| !c.is_control() || *c == '\n');
        }
        if let Ok(v) = name.parse::<u32>() {
            return char::from_u32(v).filter(|c| !c.is_control() || *c == '\n');
        }
    }
    Some(match name {
        "quot" => '"',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "apos" => '\'',
        "nbsp" => ' ',
        "copy" => '©',
        "reg" => '®',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "rarr" => '→',
        "larr" => '←',
        "infin" => '∞',
        "hearts" => '♥',
        "deg" => '°',
        "times" => '×',
        "semi" => ';',
        "colon" => ':',
        "num" => '#',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(l: &Label) -> Vec<String> {
        l.line_texts()
    }

    #[test]
    fn entity_scan_stops_on_char_boundaries() {
        // 找 `;` 的窗口（12 字节）不能切在多字节字符中间（随机输入测试找到的 panic）。
        assert_eq!(
            decode_entities("&amp;\t<--> \u{200b} }"),
            "&\t<--> \u{200b} }"
        );
        assert_eq!(decode_entities("#图图图图;"), "#图图图图;");
    }

    #[test]
    fn br_tags_and_entities_split_and_decode() {
        let (l, _) = parse_label("A<br>B<br/>C #quot;q#quot; #35; &amp; #9829;", false, 1000);
        assert_eq!(texts(&l), vec!["A", "B", "C \"q\" # & ♥"]);
    }

    #[test]
    fn markdown_string_keeps_newlines_and_styles() {
        let (l, _) = parse_label("**Bold** and _it_\n    line two", true, 1000);
        assert_eq!(texts(&l), vec!["Bold and it", "line two"]);
        assert!(l.lines[0][0].bold);
        assert!(l.lines[0].iter().any(|s| s.italic && s.text == "it"));
    }

    #[test]
    fn snake_case_is_not_italic_and_unknown_tags_stay() {
        let (l, _) = parse_label("a_b_c <bob>", true, 1000);
        assert_eq!(texts(&l), vec!["a_b_c <bob>"]);
    }

    #[test]
    fn wrap_breaks_words_and_cjk() {
        let w = |s: &str| display_width(s) as f64;
        let (l, _) = parse_label("hello world 你好世界", false, 1000);
        let wrapped = l.wrapped(6.0, &w);
        assert_eq!(texts(&wrapped), vec!["hello", "world", "你好世", "界"]);
    }

    #[test]
    fn long_labels_are_truncated() {
        let (l, truncated) = parse_label(&"x".repeat(50), false, 10);
        assert!(truncated);
        assert_eq!(display_width(&l.text()), 11);
    }
}
