//! 源码预处理：大小上限、YAML frontmatter（取 `title`）、`%%{init}%%` 指令、识别图类型。
//!
//! 预处理不改变行结构：被去掉的 frontmatter / 指令换成空行，后面的解析器报的行号与原文一致。

use crate::diag::{Diagnostic, Error, Limits, WarningKind};

/// 图类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagramKind {
    /// `flowchart` / `graph`。
    Flowchart,
    /// `sequenceDiagram`。
    Sequence,
}

/// 预处理结果。
#[derive(Debug, Clone)]
pub struct Prepared {
    /// 图类型。
    pub kind: DiagramKind,
    /// frontmatter 里的标题。
    pub title: Option<String>,
    /// 去掉 frontmatter 与指令后的源码（行结构不变）。
    pub text: String,
    /// 类型关键字所在行（从 1 开始）。
    pub header_line: usize,
    /// 关键字之后在 `text` 里的字节偏移（`graph TD;A-->B` 里指向 ` TD;…`）。
    pub body_offset: usize,
    /// 预处理阶段的警告。
    pub warnings: Vec<Diagnostic>,
}

/// 字节偏移 → (行, 列)，都从 1 开始，列按字符计。
pub fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(text.len());
    let before = &text[..offset];
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    (line, before[line_start..].chars().count() + 1)
}

/// 预处理。
pub fn prepare(src: &str, limits: &Limits) -> Result<Prepared, Error> {
    if src.len() > limits.max_source_bytes {
        return Err(Error::at(
            1,
            1,
            format!(
                "diagram source is {} bytes, more than the {} byte limit",
                src.len(),
                limits.max_source_bytes
            ),
        )
        .hint("split the diagram into smaller ones"));
    }
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut warnings = Vec::new();
    let mut title = None;
    let mut out = String::with_capacity(src.len());
    let lines: Vec<&str> = src.split('\n').collect();
    let mut i = 0;
    // frontmatter：第一个非空行是 `---`。
    let first = lines.iter().position(|l| !l.trim().is_empty());
    if let Some(f) = first
        && lines[f].trim() == "---"
    {
        let close = lines[f + 1..].iter().position(|l| l.trim() == "---");
        match close {
            Some(c) => {
                let end = f + 1 + c;
                let mut in_config = false;
                for (k, l) in lines[f + 1..end].iter().enumerate() {
                    let t = l.trim_end();
                    if let Some(rest) = t.strip_prefix("title:") {
                        let v = rest.trim().trim_matches(|c| c == '"' || c == '\'');
                        if !v.is_empty() {
                            title = Some(v.to_string());
                        }
                        in_config = false;
                    } else if t.starts_with("config:") {
                        in_config = true;
                        warnings.push(
                            Diagnostic::warning(
                                WarningKind::Ignored,
                                f + 2 + k,
                                1,
                                "frontmatter `config` is ignored (themes, layout engines and \
                                 renderer options do not apply here)",
                            )
                            .hint("remove it, or keep it for mermaid's own renderer"),
                        );
                    } else if !t.starts_with(' ') && !t.trim().is_empty() && !in_config {
                        // 其他顶层键（displayMode 等）静默忽略。
                    }
                }
                for _ in f..=end {
                    out.push('\n');
                }
                i = end + 1;
            }
            None => {
                return Err(Error::at(f + 1, 1, "frontmatter `---` is never closed")
                    .hint("add a line with `---` after the frontmatter"));
            }
        }
    }
    let mut header: Option<(usize, usize, DiagramKind)> = None;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        // `%%{init: …}%%` 指令（可能跨行）。
        if t.starts_with("%%{") {
            let mut j = i;
            while j < lines.len() && !lines[j].contains("}%%") {
                j += 1;
            }
            let j = j.min(lines.len() - 1);
            warnings.push(
                Diagnostic::warning(
                    WarningKind::Ignored,
                    i + 1,
                    line.find("%%{").unwrap_or(0) + 1,
                    "`%%{…}%%` directive is ignored (themes and config do not apply here)",
                )
                .hint("remove it, or keep it for mermaid's own renderer"),
            );
            // 指令后面同一行可能还有内容（`%%{init: …}%%graph LR`）。
            let tail = lines[j]
                .find("}%%")
                .map(|p| &lines[j][p + 3..])
                .unwrap_or("");
            for _ in i..j {
                out.push('\n');
            }
            if tail.trim().is_empty() {
                out.push('\n');
                i = j + 1;
                continue;
            }
            let pad = lines[j].len() - tail.len();
            let start = out.len();
            out.push_str(&" ".repeat(pad));
            out.push_str(tail);
            out.push('\n');
            if header.is_none()
                && let Some((kind, kw_len)) = detect(tail.trim_start())
            {
                let lead = tail.len() - tail.trim_start().len();
                header = Some((j + 1, start + pad + lead + kw_len, kind));
            }
            i = j + 1;
            continue;
        }
        let start = out.len();
        out.push_str(line);
        if i + 1 < lines.len() {
            out.push('\n');
        }
        if header.is_none() && !t.is_empty() && !t.starts_with("%%") {
            match detect(t) {
                Some((kind, kw_len)) => {
                    let lead = line.len() - line.trim_start().len();
                    header = Some((i + 1, start + lead + kw_len, kind));
                }
                None => {
                    let word: String = t
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '-')
                        .collect();
                    let supported = "supported diagram types are `flowchart` (or `graph`) and \
                                     `sequenceDiagram`";
                    return Err(Error::at(
                        i + 1,
                        line.len() - line.trim_start().len() + 1,
                        if word.is_empty() {
                            "expected a diagram type keyword".to_string()
                        } else {
                            format!("unsupported diagram type `{word}`")
                        },
                    )
                    .hint(supported));
                }
            }
        }
        i += 1;
    }
    let Some((header_line, body_offset, kind)) = header else {
        return Err(
            Error::at(1, 1, "empty diagram").hint("start with `flowchart TD` or `sequenceDiagram`")
        );
    };
    Ok(Prepared {
        kind,
        title,
        text: out,
        header_line,
        body_offset,
        warnings,
    })
}

/// 识别类型关键字，返回类型与关键字长度（字节）。
fn detect(t: &str) -> Option<(DiagramKind, usize)> {
    let word_end = t
        .find(|c: char| !(c.is_alphanumeric() || c == '-'))
        .unwrap_or(t.len());
    let word = &t[..word_end];
    match word {
        "flowchart" | "graph" | "flowchart-elk" | "flowchart-v2" => {
            Some((DiagramKind::Flowchart, word.len()))
        }
        "sequenceDiagram" => Some((DiagramKind::Sequence, word.len())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_title_and_directives_keep_line_numbers() {
        let src =
            "---\ntitle: Hello\nconfig:\n  theme: dark\n---\n%%{init: {}}%%\nflowchart LR\n  A-->B";
        let p = prepare(src, &Limits::default()).unwrap();
        assert_eq!(p.kind, DiagramKind::Flowchart);
        assert_eq!(p.title.as_deref(), Some("Hello"));
        assert_eq!(p.header_line, 7);
        assert_eq!(&p.text[p.body_offset..p.body_offset + 3], " LR");
        assert_eq!(p.text.lines().count(), src.lines().count());
        assert_eq!(p.warnings.len(), 2);
    }

    #[test]
    fn unknown_diagram_type_is_an_error_with_hint() {
        let e = prepare("pie\n \"a\": 1", &Limits::default()).unwrap_err();
        assert!(e.to_string().contains("unsupported diagram type `pie`"));
        assert!(e.0.hint.is_some());
    }

    #[test]
    fn oversized_source_is_rejected() {
        let limits = Limits {
            max_source_bytes: 10,
            ..Limits::default()
        };
        assert!(prepare("flowchart TD\nA-->B", &limits).is_err());
    }

    #[test]
    fn line_col_counts_chars() {
        assert_eq!(line_col("ab\n你好x", 9), (2, 3));
    }
}
