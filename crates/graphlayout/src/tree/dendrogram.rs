//! 系统树（`dendrogram`）：@antv/hierarchy `layout/dendrogram.ts`——叶子全部对齐到最深一层，
//! 按先序等距排开（不同父节点的相邻叶子多隔 `subTreeSep`），内部节点在第一个与最后一个子节点中间，
//! 层坐标 = （最浅的子节点层 - 1）× `rankSep`。节点尺寸不参与（原版把宽高当 0）。

use super::hierarchy::Hier;

/// 系统树的间距（px）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DendroSep {
    /// 相邻叶子的间距（`nodeSep`，默认 20）。
    pub node_sep: f64,
    /// 层间距（`rankSep`，默认 200）。
    pub rank_sep: f64,
    /// 不同父节点的叶子之间额外的间距（`subTreeSep`，默认 10）。
    pub sub_tree_sep: f64,
    /// 叶子沿排列方向的尺寸是否计入间距（终端里节点框比像素大，`fit` 时为真）。
    pub fit: bool,
}

/// 系统树布局。示例：根带两个叶子、`nodeSep 20`、`rankSep 100`、横向 -> 叶子 x = 100、y = 0 与 20，
/// 根 x = 0、y = 10。
pub(crate) fn dendrogram(h: &mut Hier, root: usize, horizontal: bool, sep: DendroSep) {
    let post = h.postorder(root);
    let pre = h.preorder(root);
    let max_depth = pre.iter().map(|&v| h.nodes[v].depth).max().unwrap_or(0);
    // 叶子沿排列方向占的尺寸：原版是 0（只按 nodeSep 排）；`fit` 时用节点盒子去掉间距后的大小。
    let extent = |h: &Hier, v: usize| {
        if !sep.fit {
            return 0.0;
        }
        let n = &h.nodes[v];
        if horizontal {
            n.height - 2.0 * n.vgap
        } else {
            n.width - 2.0 * n.hgap
        }
    };
    let mut drawing = vec![0usize; h.nodes.len()];
    for &v in &post {
        let n = &h.nodes[v];
        drawing[v] = if n.children.is_empty() {
            max_depth
        } else {
            n.children
                .iter()
                .map(|&c| drawing[c])
                .min()
                .unwrap_or(max_depth)
                .saturating_sub(1)
        };
    }
    // 先序访问叶子：等距排开（`position` 的叶子分支）。
    let mut pos = vec![(0.0f64, 0.0f64); h.nodes.len()];
    let mut prev: Option<usize> = None;
    for &v in &pre {
        if !h.nodes[v].children.is_empty() {
            continue;
        }
        let mut y = 0.0;
        if let Some(p) = prev {
            y = pos[p].1 + extent(h, p) + sep.node_sep;
            if h.nodes[v].parent != h.nodes[p].parent {
                y += sep.sub_tree_sep;
            }
        }
        pos[v].1 = y;
        prev = Some(v);
    }
    // 后序：内部节点在两端子节点中间；层坐标按绘制层。
    for &v in &post {
        pos[v].0 = drawing[v] as f64 * sep.rank_sep;
        let kids = &h.nodes[v].children;
        if let (Some(&a), Some(&b)) = (kids.first(), kids.last()) {
            pos[v].1 = (pos[a].1 + pos[b].1) / 2.0;
        }
    }
    for &v in &pre {
        let n = &mut h.nodes[v];
        n.width = 0.0;
        if horizontal {
            (n.x, n.y) = pos[v];
        } else {
            (n.x, n.y) = (pos[v].1, pos[v].0);
        }
    }
}
