//! [`LayeredLayout`]：把 [`super`] 的分层步骤包成通用的 [`Layout`]（图进、坐标出）。
//!
//! flowchart 的布局直接用 [`super::rank`] / [`super::build`] / [`super::channel`]（它要自己放
//! 标签、子图标题与正交走线）；这里给只需要坐标的前端（例如以后的 G6 `dagre`）一个简单入口：
//! 边是穿过虚拟节点中心的折线，子图框横跨成员所在的层。

use super::{Group, Kind, LEdge, LNode, Params};
use crate::direction::{Direction, frame_size, rect_to_screen, to_screen};
use crate::geom::Rect;
use crate::graph::{Graph, Layout, LayoutError, Positions};

/// 分层（dagre 式）布局的参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayeredLayout {
    /// 方向。
    pub direction: Direction,
    /// 同层相邻节点的间距。
    pub node_sep: f64,
    /// 相邻层的间距。
    pub rank_sep: f64,
    /// 节点总数上限（含长边的虚拟节点与子图边框）。
    pub max_nodes: usize,
}

/// 默认：从上到下，节点与层间距都是 50（与 dagre 默认一致），节点上限 60 000。
impl Default for LayeredLayout {
    fn default() -> LayeredLayout {
        LayeredLayout {
            direction: Direction::TB,
            node_sep: 50.0,
            rank_sep: 50.0,
            max_nodes: 60_000,
        }
    }
}

impl Layout for LayeredLayout {
    /// 分层布局。示例：链 `0 → 1 → 2`、`TB` -> 三个节点自上而下；有子图时子图框包住成员。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        graph.validate()?;
        let dir = self.direction;
        // 只有（直接或间接）含节点的子图参与复合分层。
        let nc = graph.clusters.len();
        let mut used = vec![false; nc];
        for n in &graph.nodes {
            let mut c = n.cluster;
            while let Some(i) = c {
                if used[i] {
                    break;
                }
                used[i] = true;
                c = graph.clusters[i].parent;
            }
        }
        let mut group_of = vec![None; nc];
        let mut groups = Vec::new();
        // 父子图先编号（父链上的子图都 used，按深度递增处理）。
        let depth = |mut c: usize| {
            let mut d = 0;
            while let Some(p) = graph.clusters[c].parent {
                d += 1;
                c = p;
            }
            d
        };
        let mut order: Vec<usize> = (0..nc).filter(|&c| used[c]).collect();
        order.sort_by_key(|&c| depth(c));
        for c in order {
            let cl = graph.clusters[c];
            group_of[c] = Some(groups.len());
            groups.push(Group {
                parent: cl.parent.and_then(|p| group_of[p]),
                pad: (cl.padding, cl.padding),
                min_cross: 2.0 * cl.padding,
            });
        }
        let nodes: Vec<LNode> = graph
            .nodes
            .iter()
            .map(|n| {
                let (cross, rank) = frame_size(dir, n.width, n.height);
                LNode {
                    cross,
                    rank,
                    kind: Kind::Real,
                    group: n.cluster.and_then(|c| group_of[c]),
                }
            })
            .collect();
        let edges: Vec<LEdge> = graph
            .edges
            .iter()
            .map(|e| LEdge {
                from: e.source,
                to: e.target,
                minlen: 2 * e.min_len.max(1),
                label: e.label.map(|(w, h)| frame_size(dir, w, h)),
                groups: (None, None),
            })
            .collect();
        let params = Params {
            node_sep: self.node_sep,
            dummy_sep: self.node_sep / 2.0,
            grid: false,
            order_iters: if nodes.len() > 400 { 8 } else { 24 },
        };
        let lay = super::layout(nodes, &edges, &groups, &params, self.max_nodes)
            .ok_or(LayoutError::TooLarge)?;

        // rank 方向：每层厚度是层里最厚的节点，层与层之间隔半个 rank_sep（真实节点隔两层）。
        let mut start = Vec::with_capacity(lay.layers.len());
        let mut thick = Vec::with_capacity(lay.layers.len());
        let mut r = 0.0;
        for (l, layer) in lay.layers.iter().enumerate() {
            if l > 0 {
                r += self.rank_sep / 2.0;
            }
            let t = layer
                .iter()
                .map(|&v| lay.nodes[v].rank)
                .fold(0.0_f64, f64::max);
            start.push(r);
            thick.push(t);
            r += t;
        }
        let r_total = r;
        // cross 方向：平移到从 0 开始。
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for (v, n) in lay.nodes.iter().enumerate() {
            lo = lo.min(lay.pos[v] - n.cross / 2.0);
            hi = hi.max(lay.pos[v] + n.cross / 2.0);
        }
        for &(l, h) in &lay.group_cross {
            lo = lo.min(l);
            hi = hi.max(h);
        }
        if !lo.is_finite() {
            (lo, hi) = (0.0, 0.0);
        }
        let center_r = |v: usize| start[lay.rank[v]] + thick[lay.rank[v]] / 2.0;
        let rect_of = |v: usize| {
            let n = &lay.nodes[v];
            rect_to_screen(
                dir,
                r_total,
                lay.pos[v] - n.cross / 2.0 - lo,
                center_r(v) - n.rank / 2.0,
                n.cross,
                n.rank,
            )
        };
        let mut out = Positions {
            nodes: (0..graph.nodes.len()).map(rect_of).collect(),
            ..Positions::default()
        };
        for chain in &lay.chains {
            let mut pts: Vec<_> = chain
                .nodes
                .iter()
                .map(|&v| to_screen(dir, r_total, lay.pos[v] - lo, center_r(v)))
                .collect();
            if chain.reversed {
                pts.reverse();
            }
            out.edges.push(pts);
            out.labels.push(chain.label.map(rect_of));
        }
        out.clusters = group_of
            .iter()
            .map(|g| {
                g.map_or(Rect::default(), |g| {
                    let (l, h) = lay.group_cross[g];
                    let (top, bot) = lay.span[g];
                    let r0 = start[top];
                    let r1 = start[bot] + thick[bot];
                    rect_to_screen(dir, r_total, l - lo, r0, h - l, r1 - r0)
                })
            })
            .collect();
        let whole = rect_to_screen(dir, r_total, 0.0, 0.0, hi - lo, r_total);
        out.width = whole.w;
        out.height = whole.h;
        Ok(out)
    }
}
