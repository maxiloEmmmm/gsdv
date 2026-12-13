use super::*;
use crate::workspace::markdown_preview;
use DiagramLang::{G6, Mermaid};

/// 解析并布局一篇文档（没有字体上下文：按估算字宽排）。
fn laid(md: &str) -> Vec<MarkdownBlock> {
    let mut blocks = markdown_preview::parse(md);
    markdown_diagram::layout_blocks(&mut blocks, None, None);
    blocks
}

/// 文档里图块的标识（文档顺序）。
fn ids(blocks: &[MarkdownBlock]) -> Vec<u64> {
    let mut found = Vec::new();
    markdown_diagram::collect_diagram_blocks(blocks, &mut found);
    found.iter().map(|block| block.id).collect()
}

/// 一个 g6 块的文档（`nodes` 是节点 id）。
fn g6_doc(nodes: &[&str], tail: &str) -> String {
    let nodes = nodes
        .iter()
        .map(|id| format!("{{\"id\":\"{id}\"}}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("# Doc\n\n```g6\n{{\"data\":{{\"nodes\":[{nodes}]}}}}\n```\n\n{tail}")
}

/// 一份可识别的 g6 绘制缓存（按 `model` 认）。
fn graph_cache(model: usize) -> DiagramCache {
    DiagramCache::Graph {
        view: Box::default(),
        key: (false, [0; 4]),
        model,
    }
}

/// 缓存里记下的模型标记。
fn cached_model(views: &mut DiagramViews, id: u64) -> Option<usize> {
    match views.cache_mut(id)? {
        DiagramCache::Graph { model, .. } => Some(*model),
        DiagramCache::Gpu(..) | DiagramCache::Cpu(..) => None,
    }
}

#[test]
fn edited_block_inherits_the_same_language_block_at_its_position() {
    let old = [(1, G6), (2, Mermaid), (3, G6)];
    // 改了第二个 g6 块与 mermaid 块：锚点 1 之后的段里各自对到同语言、已消失的旧块。
    assert_eq!(
        inherit(&old, &[(1, G6), (20, Mermaid), (30, G6)]),
        vec![(20, 2), (30, 3)]
    );
    // 在前面插入一个新的 g6 块：旧块标识都还在，新块按首次显示画。
    assert!(inherit(&old, &[(9, G6), (1, G6), (2, Mermaid), (3, G6)]).is_empty());
    // 前面插入新块、同时改了最后一个：插入的块在锚点 1 之前的段（那里没有消失的旧块），改过的块认回 3。
    assert_eq!(
        inherit(&old, &[(9, G6), (1, G6), (2, Mermaid), (30, G6)]),
        vec![(30, 3)]
    );
    // 删掉第一个 g6 块、改了最后那个：改过的块在锚点 2 之后，认回同一段的 3（不是被删的 1）。
    assert_eq!(inherit(&old, &[(2, Mermaid), (30, G6)]), vec![(30, 3)]);
    // 语言变了不认：mermaid 块改成 g6 块是新块。
    assert!(inherit(&[(2, Mermaid)], &[(20, G6)]).is_empty());
}

#[test]
fn editing_a_block_keeps_its_painter_cache_so_the_new_geometry_tweens() {
    let first = laid(&g6_doc(&["a", "b"], "text\n"));
    let mut views = DiagramViews::default();
    assert!(views.sync(&first));
    let old = ids(&first)[0];
    views.put_cache(old, graph_cache(7));
    views.set(old, DiagramView::default());

    // 往块里加一个节点：标识变了，画家缓存（动画时间线）跟过去，交互状态清空。
    let edited = laid(&g6_doc(&["a", "b", "c"], "text\n"));
    assert!(views.sync(&edited));
    let new = ids(&edited)[0];
    assert_ne!(old, new);
    assert!(!views.contains(old));
    assert_eq!(cached_model(&mut views, new), Some(7));
    assert_eq!(views.get(new).graph, initial_state());

    // 只改其他段落：标识不变，什么都不动。
    let other = laid(&g6_doc(&["a", "b", "c"], "more text\n"));
    assert!(!views.sync(&other));
    assert_eq!(cached_model(&mut views, new), Some(7));
}

#[test]
fn removed_blocks_drop_their_cache_and_forget_clears_everything() {
    let doc = laid(&g6_doc(
        &["a"],
        "```mermaid\nflowchart LR\n  A --> B\n```\n",
    ));
    let mut views = DiagramViews::default();
    views.sync(&doc);
    let [g, m] = ids(&doc)[..] else {
        panic!("two diagram blocks");
    };
    views.put_cache(g, graph_cache(1));
    views.put_cache(m, graph_cache(2));
    // 删掉 mermaid 块：它的缓存跟着丢，g6 块的保留。
    let fewer = laid(&g6_doc(&["a"], ""));
    views.sync(&fewer);
    assert_eq!(cached_model(&mut views, g), Some(1));
    assert!(views.cache_mut(m).is_none());
    // 换了一篇文档：全部丢掉，同序号的块不继承。
    views.forget();
    let next = laid(&g6_doc(&["x"], ""));
    views.sync(&next);
    assert!(views.cache_mut(ids(&next)[0]).is_none());
}

/// 交互状态的初始值。
fn initial_state() -> vizcomp::graph::State {
    vizcomp::graph::State::default()
}
