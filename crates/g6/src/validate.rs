//! 检查 Markdown 里的 ```` ```g6 ```` 块（feature `validate`）：解析 → 布局 → 按宽度渲染 → 自检，通用部分在
//! [`diagram::validate`]。错误与警告带块内的行列（JSON 语法错误、不认识的选项 / 样式键、不支持的行为 / 插件、
//! 缺失的 id），换算成 Markdown 文件里的行号。gsdv 的 `chart-check` 与 termchart 的 `validate` 示例共用。

pub use diagram::markdown::Block;
pub use diagram::validate::{BlockReport, External};

/// G6 options 的 JSON Schema（`schema/options.schema.json`）：编辑器补全与 `validate` 示例的结构检查。
pub const SCHEMA: &str = include_str!("../schema/options.schema.json");

/// Markdown 里所有 ```` ```g6 ```` 块（文档顺序）。示例：一个块 -> 一个 [`Block`]。
pub fn g6_blocks(markdown: &str) -> Vec<Block> {
    diagram::markdown::fenced_blocks(markdown, "g6")
}

/// 检查 Markdown 文本里所有 g6 块。每个块先交给 `resolve`（`file=` 引用，规则同 mermaid）；`preview`：0 不出预览，
/// 1 纯文字，2 ANSI。
///
/// 示例：```` ```g6 ```` 块里 `"nodez": []` -> 警告 `line 4:3 · unknown option `nodez`; ignored`（文件行号）。
pub fn check_markdown_with(
    markdown: &str,
    width: usize,
    preview: u8,
    resolve: impl Fn(&diagram::markdown::Block) -> Option<Result<External, String>>,
) -> Vec<BlockReport> {
    diagram::validate::check_markdown_with(markdown, "g6", &crate::parse, width, preview, resolve)
}

/// 检查一份 G6 options JSON；`fence_line` 是它在文件里的起始行减 1（单独的 .json 文件传 0）。
///
/// 示例：`check_source("{\"data\":{\"nodes\":[{\"id\":\"a\"}]}}", 0, 80, 0)` -> 没有错误。
pub fn check_source(src: &str, fence_line: usize, width: usize, preview: u8) -> BlockReport {
    diagram::validate::check_source(crate::parse(src), fence_line, width, preview)
}
