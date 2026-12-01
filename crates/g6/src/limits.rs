//! 不可信输入的上限（对照 mermaid 的 `diagram::diag::Limits`，按 G6 的数据规模放宽）。

/// 解析与布局的上限：超过时报错（不截断，免得静默画出半张图）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// 源码字节数（JSON 含内联数据，比 mermaid 的 256 KiB 大）。
    pub max_source_bytes: usize,
    /// 节点数。
    pub max_nodes: usize,
    /// 边数。
    pub max_edges: usize,
    /// combo 数。
    pub max_combos: usize,
    /// combo 嵌套深度。
    pub max_depth: usize,
    /// 单个标签的字符数（超出截断并警告）。
    pub max_label_chars: usize,
    /// 每个元素数据求值表达式的总次数（防病态的大量回调）。
    pub max_evaluations: usize,
}

/// 默认：4 MiB、5000 节点、10000 边、500 combo、嵌套 24 层、标签 1000 字符、200 万次求值。
impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_source_bytes: 4 * 1024 * 1024,
            max_nodes: 5_000,
            max_edges: 10_000,
            max_combos: 500,
            max_depth: 24,
            max_label_chars: 1_000,
            max_evaluations: 2_000_000,
        }
    }
}
