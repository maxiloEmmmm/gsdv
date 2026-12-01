//! 从 Markdown 里找 ```` ```mermaid ```` 代码块（扫描器在 [`diagram::markdown`]）。

pub use diagram::markdown::Block;

/// 找出所有信息串以 `mermaid` 开头的围栏代码块（```` ``` ```` 或 `~~~`，可缩进最多 3 格）。
/// 没闭合的块延续到文末（与 CommonMark 一致）。
///
/// 示例：一个 ```` ```mermaid ```` 块 -> 一个 [`Block`]。
pub fn mermaid_blocks(markdown: &str) -> Vec<Block> {
    diagram::markdown::fenced_blocks(markdown, "mermaid")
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
