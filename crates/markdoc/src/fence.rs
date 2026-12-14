//! 围栏代码块的稳定标识与收集：GUI 与 TUI 用同一套规则给块编号，宿主据此保留块的交互状态与后台结果。

use crate::layout;
use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};
use std::collections::{HashMap, HashSet};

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

/// 新旧围栏块按锚点配对（块身份跨源码变化保持）：两边都有的标识是锚点，把文档切成段；没配上的新块在同一段
/// （前面的锚点数相同）里找同类（`K`，如图的语言）、还没配过的第 k 个旧块。返回（新标识，旧标识）对。
///
/// 为什么：块源码一变标识就变；锚点之间消失了几个、又出现了几个同类块，就是这几个块被改写了。在别处插入
/// 段落或另一类块不影响配对；在锚点之间新插入同类块时，旧块都还在，新块按首次显示画。
///
/// 示例：旧 `[(a, G6), (m, Mermaid), (b, G6)]`，新 `[(a, G6), (m', Mermaid), (b', G6)]` ->
/// `[(m', m), (b', b)]`；新 `[(c, G6), (a, G6), (b', G6)]`（前面插入 c、改了 b）-> `[(b', b)]`。
pub fn pair_blocks<K: Copy + PartialEq>(old: &[(u64, K)], new: &[(u64, K)]) -> Vec<(u64, u64)> {
    let old_ids: HashSet<u64> = old.iter().map(|(id, _)| *id).collect();
    let new_ids: HashSet<u64> = new.iter().map(|(id, _)| *id).collect();
    // 没配上的块：（所在段 = 前面的锚点数，类，标识）。
    let gaps = |blocks: &[(u64, K)], other: &HashSet<u64>| {
        let mut anchors = 0usize;
        let mut out = Vec::new();
        for (id, kind) in blocks {
            if other.contains(id) {
                anchors += 1;
            } else {
                out.push((anchors, *kind, *id));
            }
        }
        out
    };
    let mut free = gaps(old, &new_ids);
    let mut out = Vec::new();
    for (gap, kind, id) in gaps(new, &old_ids) {
        if let Some(at) = free.iter().position(|(g, k, _)| *g == gap && *k == kind) {
            out.push((id, free.remove(at).2));
        }
    }
    out
}

/// 新旧围栏块按位置配对（chart 块的规则）：新块不在旧文档里、同一位置的旧块也不在新文档里时，认作同一块被改写。
/// 返回（新标识，旧标识）对。
///
/// 示例：旧 `[a, b]`、新 `[a, b']` -> `[(b', b)]`；旧 `[a, b]`、新 `[n, a, b]` -> 空（位置 0 的旧块 a 还在）。
pub fn pair_by_position(old: &[u64], new: &[u64]) -> Vec<(u64, u64)> {
    new.iter()
        .enumerate()
        .filter(|(_, id)| !old.contains(id))
        .filter_map(|(index, id)| {
            let previous = old.get(index).filter(|previous| !new.contains(previous))?;
            Some((*id, *previous))
        })
        .collect()
}

/// [`BlockSet`] 里一个块的宿主状态：新块怎么建、被改写的块怎么沿用旧状态。
///
/// 示例：chart 块 `fresh` 等待构建；`renew` 保留旧图表，新结果到达后播放 update 动画。
pub trait BlockEntry {
    /// 建立或改写块时传入的块内容（如原文与 info）。
    type Block;

    /// 新块的初始状态。示例：`fresh((source, info))` -> 等待构建。
    fn fresh(block: Self::Block) -> Self;

    /// 被改写的块：换上新内容，保留可沿用的旧状态。示例：`renew((source', info))` -> 旧图保留、重新派发构建。
    fn renew(&mut self, block: Self::Block);
}

/// 一篇文档里同一种围栏块的状态：文档顺序加标识到状态的表。
///
/// 示例：`[a, b]` 同步成 `[a, b']`（配对 `(b', b)`）-> b' 沿用 b 的状态，a 不动。
#[derive(Debug)]
pub struct BlockSet<E> {
    /// 文档顺序的块标识。
    pub order: Vec<u64>,
    /// 标识 -> 块状态。
    pub entries: HashMap<u64, E>,
}

impl<E> Default for BlockSet<E> {
    /// 空集合。示例：`BlockSet::<E>::default().order.is_empty()`。
    fn default() -> Self {
        Self {
            order: Vec::new(),
            entries: HashMap::new(),
        }
    }
}

impl<E: BlockEntry> BlockSet<E> {
    /// 按文档顺序的新块同步：标识不变的保留；配对（`pairs`：新标识，旧标识）认回的块 `renew` 旧状态；其余
    /// `fresh`；消失的丢弃。返回块集合是否变化。
    ///
    /// 示例：`[a, b]` + 新 `[(a, ..), (b', ..)]` + `[(b', b)]` -> `true`，b' 是 b 的状态 `renew` 而来。
    pub fn sync(&mut self, blocks: Vec<(u64, E::Block)>, pairs: &[(u64, u64)]) -> bool {
        let order: Vec<u64> = blocks.iter().map(|(id, _)| *id).collect();
        if order == self.order {
            return false;
        }
        for (id, block) in blocks {
            if self.entries.contains_key(&id) {
                continue;
            }
            let replaced = pairs
                .iter()
                .find(|(new, _)| *new == id)
                .and_then(|(_, old)| self.entries.remove(old));
            let entry = match replaced {
                Some(mut entry) => {
                    entry.renew(block);
                    entry
                }
                None => E::fresh(block),
            };
            self.entries.insert(id, entry);
        }
        self.entries.retain(|id, _| order.contains(id));
        self.order = order;
        true
    }
}

#[cfg(test)]
#[path = "fence_test.rs"]
mod tests;
