//! 脑图（`mindmap`）：@antv/hierarchy `layout/mindmap.ts`——横向按父节点盒子的宽逐层排开，纵向每棵子树
//! 占它的总高（子树高之和与自身高取大，加两倍 `subTreeSep`），父节点在子节点中间。
//!
//! 原版第三遍（`thirdWalk`）在每个节点上平移子节点的整棵子树，是 O(n × 深度)；这里把平移量记在子节点上，
//! 最后先序一次性下推。读取的只有直接子节点的坐标，而记在它们身上的平移量此时还是 0，所以结果相同。

use super::hierarchy::Hier;

/// 脑图布局；`sub_sep(图节点)` 是 `getSubTreeSep`（默认 0）。
///
/// 示例：根带两个高 36 的叶子 -> 叶子 x = 根的盒子宽，y = 0 与 36，根 y = 18。
pub(crate) fn mindmap(h: &mut Hier, root: usize, sub_sep: &dyn Fn(usize) -> f64) {
    // 第一遍（广度优先）：x = 父节点 x + 父节点宽；根 x = 0。
    let bfs = h.bfs(root);
    h.nodes[root].x = 0.0;
    for &v in &bfs {
        let d = h.nodes[v].x + h.nodes[v].width;
        for k in 0..h.nodes[v].children.len() {
            let c = h.nodes[v].children[k];
            h.nodes[c].x = d;
        }
    }
    // 第二遍（后序）：子树总高。
    let post = h.postorder(root);
    let mut total = vec![0.0f64; h.nodes.len()];
    let mut sep = vec![0.0f64; h.nodes.len()];
    for &v in &post {
        let n = &h.nodes[v];
        let sum = if n.children.is_empty() {
            n.height
        } else {
            n.children.iter().map(|&c| total[c]).sum()
        };
        sep[v] = sub_sep(n.node);
        total[v] = n.height.max(sum) + 2.0 * sep[v];
    }
    // 调整（先序）：子树依次往下排，节点在自己子树的中间。
    let mut start = vec![0.0f64; h.nodes.len()];
    h.nodes[root].y = total[root] / 2.0 - h.nodes[root].height / 2.0;
    for v in h.preorder(root) {
        let kids = h.nodes[v].children.clone();
        let Some(&first) = kids.first() else { continue };
        start[first] = start[v] + sep[v];
        if kids.len() == 1 {
            h.nodes[first].y = h.nodes[v].y + h.nodes[v].height / 2.0 - h.nodes[first].height / 2.0;
        } else {
            h.nodes[first].y = start[first] + total[first] / 2.0 - h.nodes[first].height / 2.0;
            for i in 1..kids.len() {
                let (c, p) = (kids[i], kids[i - 1]);
                start[c] = start[p] + total[p];
                h.nodes[c].y = start[c] + total[c] / 2.0 - h.nodes[c].height / 2.0;
            }
        }
    }
    // 第三遍（后序）：父节点对齐到子节点的中间，或把子节点整体移到父节点中间；平移量先记下。
    let mut delta = vec![0.0f64; h.nodes.len()];
    for &v in &post {
        let kids = &h.nodes[v].children;
        let (Some(&first), Some(&last)) = (kids.first(), kids.last()) else {
            continue;
        };
        let (fy, ly) = (h.nodes[first].y, h.nodes[last].y);
        let children_h = ly - fy + h.nodes[last].height;
        let children_total: f64 = kids.iter().map(|&c| total[c]).sum();
        let nh = h.nodes[v].height;
        if children_h > nh {
            h.nodes[v].y = fy + children_h / 2.0 - nh / 2.0;
        } else if kids.len() != 1 || nh > children_total {
            let offset = h.nodes[v].y + (nh - children_h) / 2.0 - fy;
            for k in 0..h.nodes[v].children.len() {
                let c = h.nodes[v].children[k];
                delta[c] += offset;
            }
        } else {
            h.nodes[v].y = (fy + h.nodes[first].height / 2.0 + ly + h.nodes[last].height / 2.0)
                / 2.0
                - nh / 2.0;
        }
    }
    // 下推平移量（先序：祖先的平移量累加到后代）。
    let mut acc = vec![0.0f64; h.nodes.len()];
    for v in h.preorder(root) {
        let a = acc[v] + delta[v];
        h.nodes[v].y += a;
        for k in 0..h.nodes[v].children.len() {
            let c = h.nodes[v].children[k];
            acc[c] = a;
        }
    }
}
