//! 检查 Markdown 里的 ```` ```mermaid ```` 块：解析 → 布局 → 按宽度渲染 → 自检（通用部分在
//! [`diagram::validate`]）。给 `validate` 工具（本 crate 与 termchart 的 `validate` 示例）与 gsdv 的 chart-check 共用。

pub use diagram::validate::{BlockReport, External};

/// 检查 Markdown 文本里所有 mermaid 块。`preview`: 0 不出预览，1 纯文字，2 ANSI。
/// 不解析 `file=`（块内源码原样检查）；要解析引用用 [`check_markdown_with`]。
///
/// 示例：一个 ```` ```mermaid ```` 块写了 `A[oops` -> 一个带文件行号错误的报告。
pub fn check_markdown(markdown: &str, width: usize, preview: u8) -> Vec<BlockReport> {
    check_markdown_with(markdown, width, preview, |_| None)
}

/// 同 [`check_markdown`]，但每个块先交给 `resolve`：`None` = 检查块内源码；`Some(Ok)` = 检查引用文件的
/// 源码（错误与警告的行号是文件里的行号，前面加 `文件名: `）；`Some(Err)` = 引用本身的错误（文件不存在、越界……）。
///
/// 示例：```` ```mermaid file=d/x.mmd ```` + `resolve` 读到 `flowchart LR\nA[x` -> 错误 `d/x.mmd: line 2:…`。
pub fn check_markdown_with(
    markdown: &str,
    width: usize,
    preview: u8,
    resolve: impl Fn(&crate::markdown::Block) -> Option<Result<External, String>>,
) -> Vec<BlockReport> {
    diagram::validate::check_markdown_with(
        markdown,
        "mermaid",
        &crate::parse,
        width,
        preview,
        resolve,
    )
}

/// 检查一段 mermaid 源码；`fence_line` 是它在文件里的起始行减 1（单独的 .mmd 文件传 0）。
///
/// 示例：`check_source("flowchart LR\nA-->B", 0, 80, 1)` -> 没有错误、带预览。
pub fn check_source(src: &str, fence_line: usize, width: usize, preview: u8) -> BlockReport {
    diagram::validate::check_source(crate::parse(src), fence_line, width, preview)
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
