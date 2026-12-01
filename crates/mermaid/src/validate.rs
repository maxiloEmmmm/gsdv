//! 检查 Markdown 里的 ```` ```mermaid ```` 块：解析 → 布局 → 按宽度渲染 → 自检。
//! 给 `validate` 工具（本 crate 与 termchart 的 `validate` 示例）共用。

use crate::markdown::mermaid_blocks;
use diagram::diag::Diagnostic;
use diagram::term::TermDiagram;
use diagram::{Diagram, check};

/// 一个块的检查结果。
#[derive(Debug, Clone)]
pub struct BlockReport {
    /// 围栏所在行（从 1 开始）。
    pub line: usize,
    /// 图类型（`flowchart` / `sequenceDiagram`），解析失败时为空。
    pub kind: &'static str,
    /// 解析 / 布局错误（行号已换算成 Markdown 文件里的行号）。
    pub error: Option<String>,
    /// 警告（同上）。
    pub warnings: Vec<String>,
    /// 布局自检发现的问题（框重叠等，属于本库的 bug）。
    pub issues: Vec<String>,
    /// 渲染需要的宽度（列）。
    pub needed_width: usize,
    /// 是否放进了 `width`。
    pub fits: bool,
    /// 预览（纯文字或 ANSI）。
    pub preview: Option<String>,
}

impl BlockReport {
    /// 没有错误；`strict` 时警告与自检问题也算失败。
    pub fn ok(&self, strict: bool) -> bool {
        self.error.is_none() && self.issues.is_empty() && (!strict || self.warnings.is_empty())
    }
}

/// 把块内的行号换算成文件里的行号（块内第 1 行在围栏下一行）。
fn shift(d: &Diagnostic, fence_line: usize) -> String {
    let mut d = d.clone();
    if d.line > 0 {
        d.line += fence_line;
    }
    d.to_string()
}

/// 检查 Markdown 文本里所有 mermaid 块。`preview`: 0 不出预览，1 纯文字，2 ANSI。
/// 不解析 `file=`（块内源码原样检查）；要解析引用用 [`check_markdown_with`]。
///
/// 示例：一个 ```` ```mermaid ```` 块写了 `A[oops` -> 一个带文件行号错误的报告。
pub fn check_markdown(markdown: &str, width: usize, preview: u8) -> Vec<BlockReport> {
    check_markdown_with(markdown, width, preview, |_| None)
}

/// 块引用的外部文件（`file=`）读出来的源码。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct External {
    /// 写在围栏里的文件名（报告里的前缀）。
    pub name: String,
    /// 文件内容（mermaid 源码）。
    pub source: String,
}

/// 同 [`check_markdown`]，但每个块先交给 `resolve`：`None` = 检查块内源码；`Some(Ok)` = 检查引用文件的
/// 源码（错误与警告的行号是文件里的行号，前面加 `文件名: `）；`Some(Err)` = 引用本身的错误（文件不存在、越界……）。
///
/// 为什么文件解析交给宿主：引用的安全规则（只读工作区 / Markdown 目录内的普通文件、大小上限、不读 URL）
/// 在宿主的图表引用解析器里，本 crate 不依赖它。
///
/// 示例：```` ```mermaid file=d/x.mmd ```` + `resolve` 读到 `flowchart LR\nA[x` -> 错误 `d/x.mmd: line 2:…`。
pub fn check_markdown_with(
    markdown: &str,
    width: usize,
    preview: u8,
    resolve: impl Fn(&crate::markdown::Block) -> Option<Result<External, String>>,
) -> Vec<BlockReport> {
    mermaid_blocks(markdown)
        .into_iter()
        .map(|b| match resolve(&b) {
            None => check_source(&b.source, b.line, width, preview),
            Some(Err(message)) => BlockReport {
                line: b.line,
                kind: "",
                error: Some(message),
                warnings: Vec::new(),
                issues: Vec::new(),
                needed_width: 0,
                fits: true,
                preview: None,
            },
            Some(Ok(ext)) => {
                let mut report = check_source(&ext.source, 0, width, preview);
                report.line = b.line;
                let prefix = |s: &mut String| *s = format!("{}: {s}", ext.name);
                if let Some(e) = report.error.as_mut() {
                    prefix(e);
                }
                report.warnings.iter_mut().for_each(prefix);
                report
            }
        })
        .collect()
}

/// 检查一段 mermaid 源码；`fence_line` 是它在文件里的起始行减 1（单独的 .mmd 文件传 0）。
pub fn check_source(src: &str, fence_line: usize, width: usize, preview: u8) -> BlockReport {
    let mut report = BlockReport {
        line: fence_line,
        kind: "",
        error: None,
        warnings: Vec::new(),
        issues: Vec::new(),
        needed_width: 0,
        fits: true,
        preview: None,
    };
    let mut d = match crate::parse(src).map(TermDiagram::new) {
        Ok(d) => d,
        Err(e) => {
            report.error = Some(shift(e.diagnostic(), fence_line));
            return report;
        }
    };
    report.kind = match d.parsed().diagram {
        Diagram::Flowchart(_) => "flowchart",
        Diagram::Sequence(_) => "sequenceDiagram",
        Diagram::Network(_) => "g6",
    };
    report.warnings = d.warnings().iter().map(|w| shift(w, fence_line)).collect();
    let (attempt, text) = match d.render(width) {
        Ok(r) => {
            report.needed_width = r.needed_width;
            report.fits = r.fits;
            let text = match preview {
                1 => Some(r.grid.to_plain()),
                2 => Some(r.grid.to_ansi()),
                _ => None,
            };
            (r.attempt, text)
        }
        Err(e) => {
            report.error = Some(shift(e.diagnostic(), fence_line));
            return report;
        }
    };
    report.preview = text;
    if let Ok(geom) = d.geometry(attempt) {
        let geom = geom.clone();
        let mut issues = match &d.parsed().diagram {
            Diagram::Flowchart(f) => check::flowchart_issues(f, &geom),
            Diagram::Sequence(s) => {
                let mut v = check::geometry_issues(&geom);
                v.extend(diagram::sequence::check_layout(s, &geom));
                v
            }
            Diagram::Network(_) => check::geometry_issues(&geom),
        };
        issues.extend(check::grid_issues(&geom));
        report.issues = issues;
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_errors_with_file_line_numbers() {
        let md = "# doc\n\n```mermaid\nflowchart LR\n  A[oops --> B\n```\n\n```mermaid\nsequenceDiagram\n```\n";
        let r = check_markdown(md, 80, 0);
        assert_eq!(r.len(), 2);
        let e = r[0].error.as_deref().unwrap();
        assert!(e.contains("line 5"), "{e}");
        assert!(!r[0].ok(false));
    }

    #[test]
    fn valid_blocks_pass_strict() {
        let md = "```mermaid\nflowchart TD\n  A --> B\n```\n";
        let r = check_markdown(md, 80, 1);
        assert!(r[0].ok(true), "{:?}", r[0]);
        assert!(r[0].preview.as_deref().unwrap().contains("│ A │"));
    }
}
