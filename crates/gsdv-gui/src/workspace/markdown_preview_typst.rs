//! 预览里的 Typst 块：解析时把 ```` ```typst ```` 围栏（`markdoc::typst` 判定）变成 Typst 块并按文档顺序编号，
//! 收集交给 Typst 服务的块体（原样，`Mode::Text` 只占位）。
//!
//! 每块是一份独立的 Typst 文档；编号与公式、TikZ 图各自从 0 起，只在 [`number_typst_from`] 一处决定，
//! [`collect_typst`] 按编号排序。

use super::MarkdownBlock;
use crate::workspace::markdown_preview::MathSource;
use texmath::Mode;

/// 一个 Typst 块。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TypstBlock {
    /// 文档内 Typst 块序号（[`number_typst_from`]）。
    pub(crate) ordinal: usize,
    /// 围栏里的原文：交给 Typst 的源码，也是出错、编译中时显示的代码。
    pub(crate) source: String,
}

/// 还没编号的 Typst 块。示例：`typst_block("$x$\n".into())` -> `Typst(TypstBlock { ordinal: 0, .. })`。
pub(super) fn typst_block(source: String) -> MarkdownBlock {
    MarkdownBlock::Typst(TypstBlock { ordinal: 0, source })
}

/// 从 `first` 起按文档顺序给全部 Typst 块（含列表、引用、脚注、布局里的）编号，返回下一个序号：
/// 多份解析结果拼成一份面板文档时接着编号（Live Panel 的 md 块按面板顺序）。
/// 示例：两个 Typst 块、`first = 3` -> 序号 3、4，返回 5。
pub(crate) fn number_typst_from(blocks: &mut [MarkdownBlock], first: usize) -> usize {
    let mut next = first;
    for block in blocks {
        match block {
            MarkdownBlock::Typst(block) => {
                block.ordinal = next;
                next += 1;
            }
            MarkdownBlock::List(list) => {
                for item in &mut list.items {
                    next = number_typst_from(&mut item.blocks, next);
                }
            }
            MarkdownBlock::Quote(children)
            | MarkdownBlock::FootnoteDefinition {
                blocks: children, ..
            } => next = number_typst_from(children, next),
            MarkdownBlock::Layout(layout) => {
                for children in layout.children_mut() {
                    next = number_typst_from(children, next);
                }
            }
            MarkdownBlock::Paragraph(_)
            | MarkdownBlock::Heading { .. }
            | MarkdownBlock::CodeBlock { .. }
            | MarkdownBlock::Table(_)
            | MarkdownBlock::Image { .. }
            | MarkdownBlock::Chart(_)
            | MarkdownBlock::Diagram(_)
            | MarkdownBlock::Math(_)
            | MarkdownBlock::Tikz(_)
            | MarkdownBlock::Rule => {}
        }
    }
    next
}

/// 全部 Typst 块，按编号排序。
/// 示例：块体 `"$x$\n"` -> `[MathSource { ordinal: 0, source: "$x$\n", mode: Text }]`。
pub(crate) fn collect_typst(blocks: &[MarkdownBlock]) -> Vec<MathSource> {
    let mut out = Vec::new();
    collect_blocks(blocks, &mut out);
    out.sort_by_key(|source| source.ordinal);
    out
}

/// [`collect_typst`] 的递归部分。
fn collect_blocks(blocks: &[MarkdownBlock], out: &mut Vec<MathSource>) {
    for block in blocks {
        match block {
            MarkdownBlock::Typst(block) => out.push(MathSource {
                ordinal: block.ordinal,
                source: block.source.clone(),
                mode: Mode::Text,
            }),
            MarkdownBlock::List(list) => {
                for item in &list.items {
                    collect_blocks(&item.blocks, out);
                }
            }
            MarkdownBlock::Quote(children)
            | MarkdownBlock::FootnoteDefinition {
                blocks: children, ..
            } => collect_blocks(children, out),
            MarkdownBlock::Layout(layout) => {
                for children in layout.children() {
                    collect_blocks(children, out);
                }
            }
            MarkdownBlock::Paragraph(_)
            | MarkdownBlock::Heading { .. }
            | MarkdownBlock::CodeBlock { .. }
            | MarkdownBlock::Table(_)
            | MarkdownBlock::Image { .. }
            | MarkdownBlock::Chart(_)
            | MarkdownBlock::Diagram(_)
            | MarkdownBlock::Math(_)
            | MarkdownBlock::Tikz(_)
            | MarkdownBlock::Rule => {}
        }
    }
}
