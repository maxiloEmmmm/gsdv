//! 树布局（G6 的 `compact-box` / `dendrogram` / `indented` / `mindmap` 来自 @antv/hierarchy，
//! `fishbone` / `snake` 是 G6 自己的）。
//!
//! - 树结构由边得到（[`Forest`]：`source → target` 是父 → 子，与 G6 `createTreeStructure` 一样）。
//! - [`TreeLayout`]：@antv/hierarchy 的四种，方向 `LR` / `RL` / `TB` / `BT` / `H` / `V`（左右 / 上下分树，
//!   `getSide`）、`radial`（compact-box、dendrogram、mindmap）、固定根节点；每个节点的盒子
//!   （`getWidth` / `getHeight` / `getHGap` / `getVGap`）是值或逐节点的值（回调求值后）。
//!   与原版一样，盒子左上角的坐标就当节点中心（G6 原样传给节点）。
//! - [`FishboneLayout`]（鱼骨图）、[`SnakeLayout`]（蛇形）。
//! - 多棵树（多个根）时每棵树单独排，再沿排列方向依次摆开（G6 把它们都叠在原点，见设计文档的偏离）。
//! - `fit`（终端用）：盒子至少与图里的节点框一样大、间距至少 `fit` px——字符格里的框比像素大，
//!   按像素尺寸排会压在一起。
//!
//! 所有遍历是迭代的（深链不栈溢出），各算法 O(n)（鱼骨图 O(n × 深度)）；5000 个节点在 1ms 量级。

mod arrange;
mod dendrogram;
mod fishbone;
mod forest;
mod hierarchy;
mod indented;
mod mindmap;
mod snake;
mod tidy;

pub use fishbone::FishboneLayout;
pub use forest::Forest;
pub use snake::SnakeLayout;

use crate::force::Param;
use crate::geom::{Point, Rect};
use crate::graph::{Graph, Layout, LayoutError, Positions};
use crate::place::{finite, from_centers};
use hierarchy::Hier;

/// 树的方向（@antv/hierarchy `direction`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TreeDirection {
    /// 根在左、向右长（默认）。
    #[default]
    LR,
    /// 根在右、向左长。
    RL,
    /// 根在上、向下长。
    TB,
    /// 根在下、向上长。
    BT,
    /// 根在中间、子树分到左右两边。
    H,
    /// 根在中间、子树分到上下两边。
    V,
}

impl TreeDirection {
    /// 层沿 x 展开（`LR` / `RL` / `H`）。示例：`LR` -> true；`TB` -> false。
    pub fn is_horizontal(self) -> bool {
        matches!(
            self,
            TreeDirection::LR | TreeDirection::RL | TreeDirection::H
        )
    }
}

/// 左右分树时子树在哪一边（`getSide`；`V` 方向里 `Left` 是上、`Right` 是下）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// 左（上）。
    Left,
    /// 右（下）。
    Right,
}

/// @antv/hierarchy 的四种树算法与各自的选项。
#[derive(Debug, Clone, PartialEq)]
pub enum TreeKind {
    /// 紧凑树（`compact-box`）。
    CompactBox,
    /// 系统树（`dendrogram`）：叶子对齐到最深一层。
    Dendrogram {
        /// 相邻叶子的间距（`nodeSep`，默认 20）。
        node_sep: f64,
        /// 层间距（`rankSep`，默认 200）。
        rank_sep: f64,
        /// 不同父节点的叶子额外的间距（`subTreeSep`，默认 10）。
        sub_tree_sep: f64,
    },
    /// 缩进树（`indented`；方向只有 `LR` / `RL` / `H`）。
    Indented {
        /// 每层缩进（`indent`，逐节点，默认 20）。
        indent: Param,
        /// 第一个子节点另起一行（`dropCap`，默认真）。
        drop_cap: bool,
        /// 行高按前后两个节点的平均（`align: 'center'`）。
        center: bool,
    },
    /// 脑图（`mindmap`）。
    Mindmap {
        /// 子树上下额外的间距（`getSubTreeSep`，逐节点，默认 0）。
        sub_tree_sep: Param,
    },
}

/// @antv/hierarchy 树布局的参数。
#[derive(Debug, Clone, PartialEq)]
pub struct TreeLayout {
    /// 算法。
    pub kind: TreeKind,
    /// 方向。
    pub direction: TreeDirection,
    /// 节点宽（`getWidth`，逐节点，默认 18）。
    pub width: Param,
    /// 节点高（`getHeight`，逐节点，默认 36）。
    pub height: Param,
    /// 横向间距（`getHGap`，逐节点，默认 18）。
    pub hgap: Param,
    /// 纵向间距（`getVGap`，逐节点，默认 18）。
    pub vgap: Param,
    /// 每个节点在左右分树时的一边（`getSide`，只看根的子节点；`None` 用默认：前一半在右）。
    pub side: Vec<Option<Side>>,
    /// 径向（`radial`；缩进树没有）。
    pub radial: bool,
    /// 根节点固定在原点（`fixedRoot`，默认真；整体平移，对结果只差一个平移）。
    pub fixed_root: bool,
    /// 终端适配：盒子至少与节点框一样大、间距至少这么多 px（`None` 与 G6 一致）。
    pub fit: Option<f64>,
}

/// 默认：紧凑树、`LR`、@antv/hierarchy 的默认盒子。
impl Default for TreeLayout {
    fn default() -> TreeLayout {
        TreeLayout {
            kind: TreeKind::CompactBox,
            direction: TreeDirection::LR,
            width: Param::Default,
            height: Param::Default,
            hgap: Param::Default,
            vgap: Param::Default,
            side: Vec::new(),
            radial: false,
            fixed_root: true,
            fit: None,
        }
    }
}

/// @antv/hierarchy 的默认盒子：宽 18（`label.length × 18`，没有 label 时一个空格）、高 36、间距 18。
const DEFAULT_BOX: (f64, f64, f64, f64) = (18.0, 36.0, 18.0, 18.0);

impl Layout for TreeLayout {
    /// 树布局。示例：根带两个子节点、紧凑树 `LR` -> 子节点在根的右边、上下排开。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        graph.validate()?;
        let forest = Forest::from_graph(graph);
        let n = graph.nodes.len();
        let fit = self.fit.map(|g| finite(g).max(0.0));
        let size = |v: f64| finite(v).clamp(0.0, 1.0e5);
        let boxes = |g: usize| {
            let node = &graph.nodes[g];
            let mut b = (
                size(self.width.get(g, DEFAULT_BOX.0)),
                size(self.height.get(g, DEFAULT_BOX.1)),
                size(self.hgap.get(g, DEFAULT_BOX.2)),
                size(self.vgap.get(g, DEFAULT_BOX.3)),
            );
            if let Some(gap) = fit {
                b.0 = b.0.max(size(node.width));
                b.1 = b.1.max(size(node.height));
                b.2 = b.2.max(gap / 2.0);
                b.3 = b.3.max(gap / 2.0);
            }
            b
        };
        let mut centers = vec![Point::default(); n];
        let mut trees: Vec<Vec<usize>> = Vec::new();
        for &root in &forest.roots {
            let mut h = Hier::build(&forest, root, &boxes);
            let nroot_kids = forest.children[root].len();
            let side = |g: usize, i: usize| match self.side.get(g).copied().flatten() {
                Some(s) => s,
                // 默认：前 round(n / 2) 个子节点在右（JS `Math.round`，0.5 进位）。
                None if (i as f64) < (nroot_kids as f64 / 2.0).round() => Side::Right,
                None => Side::Left,
            };
            self.run(&mut h, graph, &side);
            // 原来的树（arena 里前 `树的大小` 个；分树复制出来的根在后面，不取）。
            let pre = h.preorder(0);
            let mut members = Vec::with_capacity(pre.len());
            for v in pre {
                let hn = &h.nodes[v];
                centers[hn.node] = Point::new(finite(hn.x), finite(hn.y));
                members.push(hn.node);
            }
            trees.push(members);
        }
        let along_x = !self.direction.is_horizontal() || self.radial;
        pack(
            graph,
            &mut centers,
            &trees,
            along_x,
            fit.unwrap_or(0.0).max(40.0),
        );
        Ok(from_centers(graph, &centers))
    }
}

impl TreeLayout {
    /// 在一棵树上跑算法（含方向、固定根、径向）。示例：见 [`Layout::layout`]。
    fn run(&self, h: &mut Hier, graph: &Graph, side: &dyn Fn(usize, usize) -> Side) {
        let fit = self.fit.map(|g| finite(g).max(0.0));
        match &self.kind {
            TreeKind::Indented {
                indent,
                drop_cap,
                center,
            } => {
                let ind = |g: usize| finite(indent.get(g, 20.0)).clamp(-1.0e5, 1.0e5);
                let o = indented::IndentOpts {
                    indent: &ind,
                    drop_cap: *drop_cap,
                    center: *center,
                };
                // 终端适配时盒子宽各不相同（框加左右两侧的标签宽）：左右镜像按 `x + 宽` 翻，兄弟节点会错开、
                // 标签压到竖线上；统一成最宽的盒子，镜像只差一个平移（像素布局里 G6 的盒子本来就等宽）。
                if fit.is_some() {
                    let w = h.nodes.iter().map(|n| n.width).fold(0.0, f64::max);
                    for n in &mut h.nodes {
                        n.width = w;
                    }
                }
                // 缩进树不走 `do-layout`：没有固定根与径向，方向只有 LR / RL / H（其余按 LR）。
                match self.direction {
                    TreeDirection::RL => {
                        indented::indented(h, 0, o);
                        h.right_to_left(0);
                    }
                    TreeDirection::H => {
                        let (l, r) = h.separate(0, &|g, i| side(g, i) == Side::Right);
                        indented::indented(h, l, o);
                        h.right_to_left(l);
                        indented::indented(h, r, o);
                        let b = h.bounds(l);
                        h.translate(r, b.right, 0.0);
                        h.nodes[0].x = h.nodes[r].x - h.nodes[0].width / 2.0;
                    }
                    _ => indented::indented(h, 0, o),
                }
            }
            TreeKind::CompactBox => arrange::arrange(
                h,
                0,
                self.direction,
                &mut |h, r, hor| tidy::tidy(h, r, hor),
                side,
                self.fixed_root,
                self.radial,
            ),
            TreeKind::Dendrogram {
                node_sep,
                rank_sep,
                sub_tree_sep,
            } => {
                let horizontal = self.direction.is_horizontal();
                let mut sep = dendrogram::DendroSep {
                    node_sep: finite(*node_sep).clamp(0.0, 1.0e5),
                    rank_sep: finite(*rank_sep).clamp(0.0, 1.0e5),
                    sub_tree_sep: finite(*sub_tree_sep).clamp(0.0, 1.0e5),
                    fit: fit.is_some(),
                };
                if let Some(gap) = fit {
                    // 层间距至少放得下最大的节点框（沿层方向）加间距。
                    let depth_extent = graph
                        .nodes
                        .iter()
                        .map(|n| if horizontal { n.width } else { n.height })
                        .fold(0.0, f64::max);
                    sep.rank_sep = sep.rank_sep.max(finite(depth_extent) + gap);
                    sep.node_sep = sep.node_sep.max(gap);
                }
                // 原版把根的宽当 0（固定根时不按盒子宽平移）。
                h.nodes[0].width = 0.0;
                arrange::arrange(
                    h,
                    0,
                    self.direction,
                    &mut |h, r, hor| dendrogram::dendrogram(h, r, hor, sep),
                    side,
                    self.fixed_root,
                    self.radial,
                );
            }
            TreeKind::Mindmap { sub_tree_sep } => {
                let sep = |g: usize| finite(sub_tree_sep.get(g, 0.0)).clamp(0.0, 1.0e5);
                arrange::arrange(
                    h,
                    0,
                    self.direction,
                    &mut |h, r, _| mindmap::mindmap(h, r, &sep),
                    side,
                    self.fixed_root,
                    self.radial,
                );
            }
        }
    }
}

/// 多棵树依次摆开：`along_x` 时左右排（各树顶对齐），否则上下排（左对齐），树之间隔 `gap`。
/// 只有一棵树时不动。
///
/// 示例：两棵各一个 10×10 节点的树都在原点、上下排、gap 40 -> 第二棵的节点中心移到 y = 50。
pub(crate) fn pack(
    graph: &Graph,
    centers: &mut [Point],
    trees: &[Vec<usize>],
    along_x: bool,
    gap: f64,
) {
    if trees.len() < 2 {
        return;
    }
    let rect = |i: usize, c: Point| {
        let n = &graph.nodes[i];
        Rect::new(c.x - n.width / 2.0, c.y - n.height / 2.0, n.width, n.height)
    };
    let mut cursor: Option<f64> = None;
    let mut anchor: Option<f64> = None;
    for t in trees {
        let Some(b) = t
            .iter()
            .map(|&i| rect(i, centers[i]))
            .reduce(|a, b| a.union(&b))
        else {
            continue;
        };
        let (start, cross) = if along_x { (b.x, b.y) } else { (b.y, b.x) };
        let shift_main = cursor.map_or(0.0, |c| c - start);
        let shift_cross = anchor.map_or(0.0, |a| a - cross);
        anchor.get_or_insert(cross);
        let end = if along_x { b.right() } else { b.bottom() };
        cursor = Some(end + shift_main + gap);
        let (dx, dy) = if along_x {
            (shift_main, shift_cross)
        } else {
            (shift_cross, shift_main)
        };
        for &i in t {
            centers[i].x += dx;
            centers[i].y += dy;
        }
    }
}
