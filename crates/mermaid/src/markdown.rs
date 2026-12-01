//! 从 Markdown 里找 ```` ```mermaid ```` 代码块。

/// 一个 mermaid 代码块。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// 开头围栏所在行（从 1 开始）。
    pub line: usize,
    /// 块内源码。
    pub source: String,
    /// 围栏 info（`mermaid file=diagrams/a.mmd`）：宿主据此解析 `file=` 引用。
    pub info: String,
}

/// 找出所有信息串以 `mermaid` 开头的围栏代码块（```` ``` ```` 或 `~~~`，可缩进最多 3 格）。
/// 没闭合的块延续到文末（与 CommonMark 一致）。
pub fn mermaid_blocks(markdown: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut lines = markdown.lines().enumerate();
    while let Some((i, line)) = lines.next() {
        let Some((fence_ch, fence_len, info)) = open_fence(line) else {
            continue;
        };
        let is_mermaid = info
            .split(|c: char| c.is_whitespace() || c == '{' || c == ',')
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("mermaid"));
        let mut body = Vec::new();
        for (_, l) in lines.by_ref() {
            if closes(l, fence_ch, fence_len) {
                break;
            }
            body.push(l);
        }
        if is_mermaid {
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

fn closes(line: &str, ch: char, len: usize) -> bool {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return false;
    }
    let t = line[indent..].trim_end();
    t.chars().count() >= len && t.chars().all(|c| c == ch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_mermaid_blocks_and_skips_others() {
        let md = "# t\n```mermaid\nflowchart LR\nA-->B\n```\n\n````rust\n```mermaid\n````\n~~~ mermaid\nsequenceDiagram\n~~~\n";
        let blocks = mermaid_blocks(md);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].line, 2);
        assert_eq!(blocks[0].source, "flowchart LR\nA-->B\n");
        assert_eq!(blocks[1].line, 10);
    }
}
