//! 从 Markdown 里找某种语言的围栏代码块（```` ```mermaid ````、```` ```g6 ````）：校验工具（chart-check、`validate`）
//! 按行号报告每个块。前端（mermaid、g6）各自用自己的语言名调用 [`fenced_blocks`]。

/// 一个围栏代码块。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// 开头围栏所在行（从 1 开始）。
    pub line: usize,
    /// 块内源码。
    pub source: String,
    /// 围栏 info（`mermaid file=diagrams/a.mmd`）：宿主据此解析 `file=` 引用。
    pub info: String,
}

/// 围栏 info 的第一个词是否是 `lang`（不分大小写；词以空白、`{`、`,` 结束）。
///
/// 示例：`is_lang("g6 file=a.json", "g6")` -> true；`is_lang("g6x", "g6")` -> false。
pub fn is_lang(info: &str, lang: &str) -> bool {
    info.split(|c: char| c.is_whitespace() || c == '{' || c == ',')
        .next()
        .is_some_and(|w| w.eq_ignore_ascii_case(lang))
}

/// 找出所有信息串以 `lang` 开头的围栏代码块（```` ``` ```` 或 `~~~`，可缩进最多 3 格）。
/// 没闭合的块延续到文末（与 CommonMark 一致）。
///
/// 示例：`fenced_blocks("```g6\n{}\n```\n", "g6")` -> 一个块，`line == 1`、`source == "{}\n"`。
pub fn fenced_blocks(markdown: &str, lang: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut lines = markdown.lines().enumerate();
    while let Some((i, line)) = lines.next() {
        let Some((fence_ch, fence_len, info)) = open_fence(line) else {
            continue;
        };
        let wanted = is_lang(info, lang);
        let mut body = Vec::new();
        for (_, l) in lines.by_ref() {
            if closes(l, fence_ch, fence_len) {
                break;
            }
            body.push(l);
        }
        if wanted {
            let mut source = body.join("\n");
            source.push('\n');
            out.push(Block {
                line: i + 1,
                source,
                info: info.to_string(),
            });
        }
    }
    out
}

/// 开头围栏：(围栏字符, 长度, info)。示例：`` "```mermaid" `` -> `('`', 3, "mermaid")`。
fn open_fence(line: &str) -> Option<(char, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let t = &line[indent..];
    let ch = t.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let n = t.chars().take_while(|&c| c == ch).count();
    if n < 3 {
        return None;
    }
    let info = t[n..].trim();
    if ch == '`' && info.contains('`') {
        return None;
    }
    Some((ch, n, info))
}

/// 是否是 `ch` × 至少 `len` 的关闭围栏。示例：四个反引号关得了三个反引号开的块。
fn closes(line: &str, ch: char, len: usize) -> bool {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return false;
    }
    let t = line[indent..].trim_end();
    t.chars().count() >= len && t.chars().all(|c| c == ch)
}
