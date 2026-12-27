use super::*;

/// 测试用的块类（相当于图的语言）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lang {
    /// g6 图。
    G6,
    /// mermaid 图。
    Mermaid,
}
use Lang::{G6, Mermaid};

#[test]
fn edited_block_pairs_with_the_same_kind_block_in_its_segment() {
    let old = [(1, G6), (2, Mermaid), (3, G6)];
    // 改了第二个 g6 块与 mermaid 块：锚点 1 之后的段里各自对到同类、已消失的旧块。
    assert_eq!(
        pair_blocks(&old, &[(1, G6), (20, Mermaid), (30, G6)]),
        vec![(20, 2), (30, 3)]
    );
    // 在前面插入一个新的 g6 块：旧块标识都还在，新块按首次显示画。
    assert!(pair_blocks(&old, &[(9, G6), (1, G6), (2, Mermaid), (3, G6)]).is_empty());
    // 前面插入新块、同时改了最后一个：插入的块在锚点 1 之前的段（那里没有消失的旧块），改过的块认回 3。
    assert_eq!(
        pair_blocks(&old, &[(9, G6), (1, G6), (2, Mermaid), (30, G6)]),
        vec![(30, 3)]
    );
    // 删掉第一个 g6 块、改了最后那个：改过的块在锚点 2 之后，认回同一段的 3（不是被删的 1）。
    assert_eq!(pair_blocks(&old, &[(2, Mermaid), (30, G6)]), vec![(30, 3)]);
    // 类变了不认：mermaid 块改成 g6 块是新块。
    assert!(pair_blocks(&[(2, Mermaid)], &[(20, G6)]).is_empty());
    // 插入一块并改了后面的块：锚点分段，插入的新块不会抢走后面块的身份。
    assert_eq!(
        pair_blocks(
            &[(1, Mermaid), (2, Mermaid)],
            &[(9, G6), (1, Mermaid), (3, Mermaid)]
        ),
        vec![(3, 2)]
    );
}

#[test]
fn position_pairing_matches_rewritten_block_at_the_same_index() {
    assert_eq!(pair_by_position(&[1, 2], &[1, 20]), vec![(20, 2)]);
    // 前面插入新块：位置 0 的旧块还在，不配对。
    assert!(pair_by_position(&[1, 2], &[9, 1, 2]).is_empty());
    // 末尾追加：位置上没有旧块。
    assert!(pair_by_position(&[1], &[1, 2]).is_empty());
}

/// 测试块状态：记下创建时与最近一次的内容。
#[derive(Debug)]
struct Entry {
    /// 新建时的内容。
    first: &'static str,
    /// 最近一次的内容。
    last: &'static str,
}

impl BlockEntry for Entry {
    type Block = &'static str;

    fn fresh(block: Self::Block) -> Self {
        Self {
            first: block,
            last: block,
        }
    }

    fn renew(&mut self, block: Self::Block) {
        self.last = block;
    }
}

#[test]
fn block_set_renews_paired_blocks_and_drops_removed_ones() {
    let mut set = BlockSet::<Entry>::default();
    assert!(set.sync(vec![(1, "a"), (2, "b")], &[]));
    // 顺序不变：没有变化。
    assert!(!set.sync(vec![(1, "a"), (2, "b")], &[]));
    // b 改写成 b'（配对 (20, 2)）、追加 c。
    assert!(set.sync(vec![(1, "a"), (20, "b'"), (3, "c")], &[(20, 2)]));
    assert_eq!(set.order, vec![1, 20, 3]);
    let renewed = &set.entries[&20];
    assert_eq!((renewed.first, renewed.last), ("b", "b'"));
    assert_eq!(set.entries[&3].first, "c");
    assert!(!set.entries.contains_key(&2));
    // 删掉 a。
    assert!(set.sync(vec![(20, "b'"), (3, "c")], &[]));
    assert_eq!(set.entries.len(), 2);
}

#[test]
fn figures_only_the_gui_draws_are_known_by_their_first_word() {
    use crate::fence::is_gui_only;
    use crate::svg::is_svg_fence;
    for info in ["svg", "SVG file=plan.svg", "tikz", "typst"] {
        assert!(is_gui_only(info), "{info}");
    }
    for info in ["", "svgx", "xml", "chart", "file=a.svg", "rust"] {
        assert!(!is_gui_only(info), "{info}");
    }
    assert!(is_svg_fence("svg height=300") && !is_svg_fence("typst"));
}
