//! @antv/hierarchy `do-layout.ts`：方向（镜像、左右分树）、固定根节点、径向变换。

use super::hierarchy::Hier;
use super::{Side, TreeDirection};
use std::f64::consts::TAU;

/// 按方向跑一次树算法；`algo(树, 根, 横向)`，`side(图节点, 下标)` 是左右分树时的 `getSide`。
///
/// 示例：`RL` -> 先按 `LR` 排再左右镜像；`H` -> 根的子节点分成左右两棵分别排，左边那棵镜像后拼到右边那棵上。
pub(crate) fn arrange(
    h: &mut Hier,
    root: usize,
    dir: TreeDirection,
    algo: &mut dyn FnMut(&mut Hier, usize, bool),
    side: &dyn Fn(usize, usize) -> Side,
    fixed_root: bool,
    radial: bool,
) {
    let horizontal = dir.is_horizontal();
    match dir {
        TreeDirection::LR | TreeDirection::TB => algo(h, root, horizontal),
        TreeDirection::RL => {
            algo(h, root, horizontal);
            h.right_to_left(root);
        }
        TreeDirection::BT => {
            algo(h, root, horizontal);
            h.bottom_to_top(root);
        }
        TreeDirection::H | TreeDirection::V => {
            let (l, r) = h.separate(root, &|g, i| side(g, i) == Side::Right);
            algo(h, l, horizontal);
            algo(h, r, horizontal);
            if horizontal {
                h.right_to_left(l);
            } else {
                h.bottom_to_top(l);
            }
            let (dx, dy) = (h.nodes[l].x - h.nodes[r].x, h.nodes[l].y - h.nodes[r].y);
            h.translate(r, dx, dy);
            h.nodes[root].x = h.nodes[l].x;
            h.nodes[root].y = h.nodes[r].y;
            let b = h.bounds(root);
            if horizontal && b.top < 0.0 {
                h.translate(root, 0.0, -b.top);
            } else if !horizontal && b.left < 0.0 {
                h.translate(root, -b.left, 0.0);
            }
        }
    }
    if fixed_root {
        let n = &h.nodes[root];
        let (tx, ty) = (
            -(n.x + n.width / 2.0 + n.hgap),
            -(n.y + n.height / 2.0 + n.vgap),
        );
        h.translate(root, tx, ty);
    }
    if radial {
        to_radial(h, root, horizontal);
    }
}

/// 径向（`reassignXYIfRadial`）：层坐标当半径、排列坐标线性映到角度 `(avg, 2π]`。
///
/// 与原版一致：根在先序里最先处理，处理后它的坐标变成 0，后面的节点按"坐标 - 0"当半径。
///
/// 示例：横向的根与两个叶子（x 100，y 0 / 40）-> 叶子在半径约 100 的圆上，一个在 120°、一个在 360°。
pub(crate) fn to_radial(h: &mut Hier, root: usize, horizontal: bool) {
    let pre = h.preorder(root);
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for &v in &pre {
        let a = if horizontal {
            h.nodes[v].y
        } else {
            h.nodes[v].x
        };
        lo = lo.min(a);
        hi = hi.max(a);
    }
    let diff = hi - lo;
    if diff == 0.0 || !diff.is_finite() {
        return;
    }
    let avg = TAU / pre.len() as f64;
    for &v in &pre {
        let (r_root, n) = (
            if horizontal {
                h.nodes[root].x
            } else {
                h.nodes[root].y
            },
            &h.nodes[v],
        );
        let (r_node, a_node) = if horizontal { (n.x, n.y) } else { (n.y, n.x) };
        let rad = (a_node - lo) / diff * (TAU - avg) + avg;
        let r = r_node - r_root;
        let n = &mut h.nodes[v];
        n.x = rad.cos() * r;
        n.y = rad.sin() * r;
    }
}
