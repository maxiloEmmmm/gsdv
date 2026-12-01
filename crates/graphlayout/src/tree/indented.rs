//! 缩进树（`indented`）：@antv/hierarchy `layout/indented.ts`——先序逐行往下排，横向按深度缩进
//! `indent × depth`；`dropCap: false` 时第一个子节点与父节点同一行。

use super::hierarchy::Hier;

/// 缩进树的选项。
#[derive(Clone, Copy)]
pub(crate) struct IndentOpts<'a> {
    /// 每层的缩进（px，逐节点：原版 `indent` 可以是回调）。
    pub indent: &'a dyn Fn(usize) -> f64,
    /// 第一个子节点另起一行（`dropCap`，默认真）。
    pub drop_cap: bool,
    /// 行高按前后两个节点的平均（`align: 'center'`），否则按前一个节点的高。
    pub center: bool,
}

/// 缩进树布局。示例：根带两个子节点、盒子高 36、`indent 20` -> 子节点 x = 20，y = 36 与 72。
pub(crate) fn indented(h: &mut Hier, root: usize, o: IndentOpts) {
    let step = |h: &Hier, pre: usize, node: usize| {
        if o.center {
            (h.nodes[pre].height + h.nodes[node].height) / 2.0
        } else {
            h.nodes[pre].height
        }
    };
    let mut prev: Option<usize> = None;
    for v in h.preorder(root) {
        let dx = (o.indent)(h.nodes[v].node) * h.nodes[v].depth as f64;
        h.nodes[v].x += dx;
        let parent = h.nodes[v].parent;
        // dropCap 关：父节点的第一个子节点与前一个节点同一行。
        if !o.drop_cap
            && let Some(p) = parent
            && h.nodes[p].children.first() == Some(&v)
        {
            h.nodes[v].y = prev.map_or(0.0, |q| h.nodes[q].y);
            prev = Some(v);
            continue;
        }
        let y = match prev {
            None => 0.0,
            Some(q) => {
                let mut y = h.nodes[q].y + step(h, q, v);
                // 前一个节点的父节点不同：至少排在那个父节点之后（防止与上一棵子树重叠）。
                if let (Some(qp), Some(p)) = (h.nodes[q].parent, parent)
                    && qp != p
                {
                    y = y.max(h.nodes[qp].y + step(h, qp, v));
                }
                y
            }
        };
        h.nodes[v].y = y;
        prev = Some(v);
    }
}
