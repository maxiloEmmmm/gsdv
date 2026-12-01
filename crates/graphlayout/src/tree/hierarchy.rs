//! @antv/hierarchy 的节点（`layout/hierarchy.ts`）：每个节点一个带间距的盒子，`(x, y)` 是盒子左上角。
//!
//! ```text
//! (x, y) ─────────────── 宽 = width + 2 × hgap
//! │       vgap          │
//! │ hgap  [节点]  hgap  │  高 = height + 2 × vgap
//! │       vgap          │
//! └─────────────────────┘
//! ```
//!
//! 节点放在一个数组里（arena），子节点是下标。左右分树（`H` / `V`）时复制一份根、分走一部分子节点，
//! 原来的根与子节点不变（与 @antv/hierarchy 的 `separateRoot` 一样，子节点的 `parent` 仍是原来的根）。
//! 所有遍历都是迭代的：5000 层的链不会栈溢出。

use super::forest::Forest;

/// 一个树节点（坐标是盒子左上角，宽高含两倍间距）。
#[derive(Debug, Clone, Default)]
pub(crate) struct HNode {
    /// 对应的图节点下标。
    pub node: usize,
    /// 盒子左上角 x。
    pub x: f64,
    /// 盒子左上角 y。
    pub y: f64,
    /// 宽（节点宽 + 2 × hgap）。
    pub width: f64,
    /// 高（节点高 + 2 × vgap）。
    pub height: f64,
    /// 横向间距。
    pub hgap: f64,
    /// 纵向间距。
    pub vgap: f64,
    /// 深度（根 0）。
    pub depth: usize,
    /// 子节点（arena 下标）。
    pub children: Vec<usize>,
    /// 父节点（arena 下标；左右分树复制出来的根没有父节点）。
    pub parent: Option<usize>,
}

/// 节点盒子尺寸：`(宽, 高, hgap, vgap)`，宽高不含间距。
pub(crate) type BoxFn<'a> = &'a dyn Fn(usize) -> (f64, f64, f64, f64);

/// 节点数组。
#[derive(Debug, Clone, Default)]
pub(crate) struct Hier {
    /// 所有节点；建树时下标 0 是根。
    pub nodes: Vec<HNode>,
}

/// 外接框（@antv/hierarchy `getBoundingBox`：`right` / `bottom` 是最大的 `x + width` / `y + height`，
/// 不是宽高——原版就这样用，`right2left` 等平移量依赖它）。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bounds {
    /// 最小 x。
    pub left: f64,
    /// 最小 y。
    pub top: f64,
    /// 最大的 `x + width`（从 0 起取最大）。
    pub right: f64,
    /// 最大的 `y + height`（从 0 起取最大）。
    pub bottom: f64,
}

impl Hier {
    /// 以 `forest` 里的 `root` 为根建树；`boxes` 给出每个图节点的盒子。
    ///
    /// 示例：根 0、子 1；盒子都是 `(32, 32, 10, 5)` -> 两个节点，宽 52、高 42，子节点深度 1。
    pub fn build(forest: &Forest, root: usize, boxes: BoxFn) -> Hier {
        let mut nodes: Vec<HNode> = Vec::new();
        let make = |g: usize, depth: usize, parent: Option<usize>| {
            let (w, h, hg, vg) = boxes(g);
            HNode {
                node: g,
                width: w + 2.0 * hg,
                height: h + 2.0 * vg,
                hgap: hg,
                vgap: vg,
                depth,
                parent,
                ..HNode::default()
            }
        };
        nodes.push(make(root, 0, None));
        let mut queue = vec![0usize];
        let mut head = 0;
        while head < queue.len() {
            let a = queue[head];
            head += 1;
            let g = nodes[a].node;
            let depth = nodes[a].depth + 1;
            for &c in &forest.children[g] {
                let id = nodes.len();
                nodes.push(make(c, depth, Some(a)));
                nodes[a].children.push(id);
                queue.push(id);
            }
        }
        Hier { nodes }
    }

    /// 先序（含 `root`；子节点按顺序）。示例：根 0 的子节点 `[1, 2]`、1 的子节点 `[3]` -> `[0, 1, 3, 2]`。
    pub fn preorder(&self, root: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(v) = stack.pop() {
            out.push(v);
            stack.extend(self.nodes[v].children.iter().rev());
        }
        out
    }

    /// 后序（子节点先于父节点）。示例：同 [`Hier::preorder`] 的树 -> `[3, 1, 2, 0]`。
    pub fn postorder(&self, root: usize) -> Vec<usize> {
        // 先序时子节点逆序入栈，结果反过来就是"右到左"的后序；这里要左到右，所以正序入栈再整体反转。
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(v) = stack.pop() {
            out.push(v);
            stack.extend(self.nodes[v].children.iter());
        }
        out.reverse();
        out
    }

    /// 广度优先序。示例：同 [`Hier::preorder`] 的树 -> `[0, 1, 2, 3]`。
    pub fn bfs(&self, root: usize) -> Vec<usize> {
        let mut out = vec![root];
        let mut head = 0;
        while head < out.len() {
            let v = out[head];
            head += 1;
            out.extend(self.nodes[v].children.iter());
        }
        out
    }

    /// 整棵子树平移。示例：`translate(0, 10, 0)` -> 每个节点 x + 10。
    pub fn translate(&mut self, root: usize, tx: f64, ty: f64) {
        for v in self.preorder(root) {
            self.nodes[v].x += tx;
            self.nodes[v].y += ty;
        }
    }

    /// 外接框（见 [`Bounds`]）。示例：一个节点在 `(5, 5)`、宽高 10 -> left 5、top 5、right 15、bottom 15。
    pub fn bounds(&self, root: usize) -> Bounds {
        let mut b = Bounds {
            left: f64::MAX,
            top: f64::MAX,
            right: 0.0,
            bottom: 0.0,
        };
        for v in self.preorder(root) {
            let n = &self.nodes[v];
            b.left = b.left.min(n.x);
            b.top = b.top.min(n.y);
            b.right = b.right.max(n.x + n.width);
            b.bottom = b.bottom.max(n.y + n.height);
        }
        b
    }

    /// 左右镜像（@antv/hierarchy `right2left`）。示例：根在 0、子节点在 100 -> 子节点在根的左边。
    pub fn right_to_left(&mut self, root: usize) {
        let b = self.bounds(root);
        for v in self.preorder(root) {
            let n = &mut self.nodes[v];
            n.x = n.x - (n.x - b.left) * 2.0 - n.width;
        }
        self.translate(root, b.right, 0.0);
    }

    /// 上下镜像（`bottom2top`）。示例：根在 0、子节点在 100 -> 子节点在根的上面。
    pub fn bottom_to_top(&mut self, root: usize) {
        let b = self.bounds(root);
        for v in self.preorder(root) {
            let n = &mut self.nodes[v];
            n.y = n.y - (n.y - b.top) * 2.0 - n.height;
        }
        self.translate(root, 0.0, b.bottom);
    }

    /// 左右分树（`separateRoot`）：复制两个根，`right_side(子节点, 下标)` 为真的子节点挂到右边的根上，
    /// 其余挂到左边。返回 `(左根, 右根)`；原来的根与它的子节点列表不变。
    ///
    /// 示例：根有 3 个子节点、默认分法（前 `round(3 / 2) = 2` 个在右）-> 右根 2 个子节点、左根 1 个。
    pub fn separate(
        &mut self,
        root: usize,
        right_side: &dyn Fn(usize, usize) -> bool,
    ) -> (usize, usize) {
        let mut left = self.nodes[root].clone();
        left.children.clear();
        left.parent = None;
        left.x = 0.0;
        left.y = 0.0;
        let mut right = left.clone();
        for (i, &c) in self.nodes[root].children.iter().enumerate() {
            if right_side(self.nodes[c].node, i) {
                right.children.push(c);
            } else {
                left.children.push(c);
            }
        }
        let l = self.nodes.len();
        self.nodes.push(left);
        self.nodes.push(right);
        (l, l + 1)
    }
}
