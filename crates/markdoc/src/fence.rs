//! 围栏代码块的稳定标识与收集：GUI 与 TUI 用同一套规则给块编号，宿主据此保留块的交互状态与后台结果。

use crate::layout;
use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};

/// 只在 GUI 里绘制的围栏块（```` ```tikz ````、```` ```typst ````）在终端里代替整块的一行占位文字；
/// 其他围栏 `None`。TUI 渲染与 Live Panel 宽度测量都按它决定，两处一致。
///
/// 示例：`"tikz"` -> `Some("[TikZ@gui]")`；`"typst"` -> `Some("[Typst@gui]")`；`"rust"` -> `None`。
pub fn gui_only_placeholder(info: &str) -> Option<&'static str> {
    if crate::tikz::is_tikz_fence(info) {
        Some(crate::tikz::TIKZ_PLACEHOLDER)
    } else if crate::typst::is_typst_fence(info) {
        Some(crate::typst::TYPST_PLACEHOLDER)
    } else {
        None
    }
}

/// 文档中的一个围栏代码块（未经渲染器筛选），用于宿主在后台预处理。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FencedSource {
    /// 围栏 info 字符串。
    pub info: String,
    /// 块内原文。
    pub source: String,
    /// 稳定标识：见 [`fenced_block_id`]。
    pub id: u64,
}

/// 围栏块的稳定标识：由 info 与原文决定，同一文档中完全相同的块按出现次序区分。
///
/// 只改动其他段落时标识不变，宿主可以据此保留块的交互状态与后台结果。
/// 示例：`fenced_block_id("chart", "{}", 0) != fenced_block_id("chart", "{}", 1)`。
pub fn fenced_block_id(info: &str, source: &str, occurrence: usize) -> u64 {
    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    hasher.update(info.as_bytes());
    hasher.update(&[0]);
    hasher.update(source.as_bytes());
    hasher.update(&(occurrence as u64).to_le_bytes());
    hasher.digest()
}

/// 按出现次序给相同块编号（整篇文档共享一份，跨报告布局的各列）。
#[derive(Debug, Default)]
pub struct Occurrences(std::collections::HashMap<(String, u64), usize>);

impl Occurrences {
    /// 下一个块的标识：相同 info 与原文的块按出现次序递增。
    ///
    /// 示例：同一文档两次 `id("box", "2\n")` -> `fenced_block_id("box", "2\n", 0)`、`…, 1)`。
    pub fn id(&mut self, info: &str, source: &str) -> u64 {
        let content = xxhash_rust::xxh3::xxh3_64(source.as_bytes());
        let count = self.0.entry((info.to_string(), content)).or_insert(0);
        let id = fenced_block_id(info, source, *count);
        *count += 1;
        id
    }
}

/// 列出文档中所有带 info 的围栏代码块（与解析时的标识一致）。
///
/// 示例：`"```chart\n{}\n```\n"` -> `[FencedSource { info: "chart", source: "{}\n", id }]`。
pub fn fenced_sources(markdown: &str) -> Vec<FencedSource> {
    let mut out = Vec::new();
    let mut occurrences = Occurrences::default();
    if layout::has_layout(markdown) {
        let nodes = layout::parse(markdown);
        for leaf in layout::markdown_leaves(&nodes) {
            collect_fenced_sources(leaf, &mut occurrences, &mut out);
        }
    } else {
        collect_fenced_sources(markdown, &mut occurrences, &mut out);
    }
    out
}

/// 收集一段（无布局）Markdown 中带 info 的围栏块，编号沿用 `occurrences`。
///
/// 示例：`"```box\n3\n```\n"` -> 追加 `FencedSource { info: "box", source: "3\n", id }`。
fn collect_fenced_sources(
    markdown: &str,
    occurrences: &mut Occurrences,
    out: &mut Vec<FencedSource>,
) {
    let mut current: Option<(String, String)> = None;
    for event in crate::parse::events(markdown) {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if !info.trim().is_empty() =>
            {
                current = Some((info.trim().to_string(), String::new()));
            }
            Event::Text(text) => {
                if let Some((_, source)) = &mut current {
                    source.push_str(&text);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((info, source)) = current.take() {
                    let id = occurrences.id(&info, &source);
                    out.push(FencedSource { info, source, id });
                }
            }
            _ => {}
        }
    }
}
