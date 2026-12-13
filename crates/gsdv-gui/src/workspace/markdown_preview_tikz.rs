//! 预览里的 TikZ 图块：解析时把 ```` ```tikz ```` 围栏（`markdoc::tikz` 判定）变成图块并按文档顺序编号，
//! 收集交给排版服务的图（`markdoc::tikz::tikz_source` 的源码，`Mode::Text`）。
//!
//! 图块是一份独立于公式的 TeX 文档（TikZ 快照），编号与公式各自从 0 起；编号只在 [`number_tikz_from`]
//! 一处决定，[`collect_tikz`] 按编号排序。

use super::MarkdownBlock;
use crate::workspace::markdown_preview::MathSource;
use markdoc::tikz::TikzSource;
use texmath::Mode;

/// 一个 TikZ 图块。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TikzBlock {
    /// 文档内图序号（[`number_tikz_from`]）。
    pub(crate) ordinal: usize,
    /// 围栏里的原文（出错、排版中时显示）。
    pub(crate) source: String,
    /// 交给 TeX 的源码与位置对应（`markdoc::tikz::tikz_source`）。
    pub(crate) tex: TikzSource,
}

/// 还没编号的图块。示例：`tikz_block("\\draw (0,0)--(1,0);\n".into())` -> `Tikz(TikzBlock { ordinal: 0, .. })`。
pub(super) fn tikz_block(source: String) -> MarkdownBlock {
    MarkdownBlock::Tikz(TikzBlock {
        ordinal: 0,
        tex: markdoc::tikz::tikz_source(&source),
        source,
    })
}

/// 从 `first` 起按文档顺序给全部图块（含列表、引用、脚注、布局里的）编号，返回下一个序号：
/// 多份解析结果拼成一份图文档时接着编号（Live Panel 的 md 块按面板顺序）。
/// 示例：两个图块、`first = 3` -> 序号 3、4，返回 5。
pub(crate) fn number_tikz_from(blocks: &mut [MarkdownBlock], first: usize) -> usize {
    let mut next = first;
    for block in blocks {
        match block {
            MarkdownBlock::Tikz(block) => {
                block.ordinal = next;
                next += 1;
            }
            MarkdownBlock::List(list) => {
                for item in &mut list.items {
                    next = number_tikz_from(&mut item.blocks, next);
                }
            }
            MarkdownBlock::Quote(children)
            | MarkdownBlock::FootnoteDefinition {
                blocks: children, ..
            } => next = number_tikz_from(children, next),
            MarkdownBlock::Layout(layout) => {
                for children in layout.children_mut() {
                    next = number_tikz_from(children, next);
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
            | MarkdownBlock::Typst(_)
            | MarkdownBlock::Rule => {}
        }
    }
    next
}

/// 全部图块，按编号排序（排版服务按这个顺序在同一个 TikZ 文档里排）。
/// 示例：`\draw x;` 块 -> `[MathSource { ordinal: 0, source: "\\begin{tikzpicture}\n\\draw x;\n\\end{tikzpicture}", mode: Text }]`。
pub(crate) fn collect_tikz(blocks: &[MarkdownBlock]) -> Vec<MathSource> {
    let mut out = Vec::new();
    collect_blocks(blocks, &mut out);
    out.sort_by_key(|source| source.ordinal);
    out
}

/// [`collect_tikz`] 的递归部分。
fn collect_blocks(blocks: &[MarkdownBlock], out: &mut Vec<MathSource>) {
    for block in blocks {
        match block {
            MarkdownBlock::Tikz(block) => out.push(MathSource {
                ordinal: block.ordinal,
                source: block.tex.tex.clone(),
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
            | MarkdownBlock::Typst(_)
            | MarkdownBlock::Rule => {}
        }
    }
}
