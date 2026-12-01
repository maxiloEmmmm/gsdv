//! 组合布局（G6 `combo-combined`）：由内向外，每个子图（combo）里用内层布局排它的直接成员
//! （节点与已经排好的子子图，子子图当成一个与它的框同大的节点），顶层用外层布局排顶层成员；
//! 再由外向内把相对位置累加成全局坐标。
//!
//! 成员之间的边按"提升到同一层"处理：边的两端各自往上找到属于当前这一层成员的祖先，
//! 两端相同（都在同一个子子图里）的边不参与这一层。默认内层同心圆、外层 force，都开防重叠（G6 默认）。

use crate::concentric::ConcentricLayout;
use crate::force::{D3ForceLayout, ForceAtlas2Layout, ForceLayout, FruchtermanLayout};
use crate::geom::Point;
use crate::graph::{Edge, Graph, Layout, LayoutError, Node, Positions};
use crate::mds::MdsLayout;
use crate::place::{finite, from_centers};
use crate::{CircularLayout, GridLayout, RadialLayout};

/// 组合布局里的一层可以用的布局。
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    /// 同心圆。
    Concentric(ConcentricLayout),
    /// G6 force。
    Force(ForceLayout),
    /// d3-force。
    D3Force(D3ForceLayout),
    /// fruchterman。
    Fruchterman(FruchtermanLayout),
    /// force-atlas2。
    Atlas2(ForceAtlas2Layout),
    /// mds。
    Mds(MdsLayout),
    /// 环形。
    Circular(CircularLayout),
    /// 网格。
    Grid(GridLayout),
    /// 径向。
    Radial(RadialLayout),
}

impl Part {
    /// 当成 [`Layout`] 用。示例：`Part::Grid(g).layout()` -> `&g`。
    pub fn layout(&self) -> &dyn Layout {
        match self {
            Part::Concentric(l) => l,
            Part::Force(l) => l,
            Part::D3Force(l) => l,
            Part::Fruchterman(l) => l,
            Part::Atlas2(l) => l,
            Part::Mds(l) => l,
            Part::Circular(l) => l,
            Part::Grid(l) => l,
            Part::Radial(l) => l,
        }
    }
}

/// `combo-combined` 的参数。
#[derive(Debug, Clone, PartialEq)]
pub struct ComboCombinedLayout {
    /// 视口宽（顶层的中心、内外层布局的视口）。
    pub width: f64,
    /// 视口高。
    pub height: f64,
    /// 中心（`center`）；`None` 是视口中心。
    pub center: Option<Point>,
    /// 子图里的布局（`innerLayout`，默认同心圆 + 防重叠）。
    pub inner: Part,
    /// 顶层的布局（`outerLayout`，默认 force + 防重叠）。
    pub outer: Part,
    /// 节点间距（`nodeSpacing`），加在节点尺寸上。
    pub node_spacing: f64,
    /// 子图内边距（`comboPadding`）；`None` 用子图自己的 `padding`。
    pub combo_padding: Option<f64>,
    /// 子图之间的间距（`comboSpacing`，G6 加一半在子图尺寸上）。
    pub combo_spacing: f64,
}

/// G6 默认：内层同心圆、外层 force，都防重叠；视口 300×300。
impl Default for ComboCombinedLayout {
    fn default() -> ComboCombinedLayout {
        ComboCombinedLayout {
            width: 300.0,
            height: 300.0,
            center: None,
            inner: Part::Concentric(ConcentricLayout {
                prevent_overlap: true,
                ..ConcentricLayout::default()
            }),
            outer: Part::Force(ForceLayout {
                prevent_overlap: true,
                max_iteration: 300,
                ..ForceLayout::default()
            }),
            node_spacing: 0.0,
            combo_padding: None,
            combo_spacing: 0.0,
        }
    }
}

/// 一层里的成员：节点或子图。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Unit {
    /// 节点（[`Graph::nodes`] 的下标）。
    Node(usize),
    /// 子图（[`Graph::clusters`] 的下标）。
    Cluster(usize),
}

impl Layout for ComboCombinedLayout {
    /// 组合布局。示例：两个子图各含两个节点 -> 每个子图里的节点挨着，两个子图互不重叠。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        graph.validate()?;
        let n = graph.nodes.len();
        let nc = graph.clusters.len();
        let root = nc; // 顶层的编号
        let mut units: Vec<Vec<Unit>> = vec![Vec::new(); nc + 1];
        for (c, cl) in graph.clusters.iter().enumerate() {
            units[cl.parent.unwrap_or(root)].push(Unit::Cluster(c));
        }
        for (i, nd) in graph.nodes.iter().enumerate() {
            units[nd.cluster.unwrap_or(root)].push(Unit::Node(i));
        }
        // 每个节点 / 子图属于哪个子图（顶层是 root），提升边用。
        let parent_of = |u: Unit| match u {
            Unit::Node(i) => graph.nodes[i].cluster.unwrap_or(root),
            Unit::Cluster(c) => graph.clusters[c].parent.unwrap_or(root),
        };
        let depth = |mut c: usize| {
            let mut d = 0;
            while let Some(p) = graph.clusters[c].parent {
                d += 1;
                c = p;
            }
            d
        };
        let mut order: Vec<usize> = (0..nc).collect();
        order.sort_by_key(|&c| std::cmp::Reverse(depth(c)));
        order.push(root);
        let spacing = finite(self.node_spacing).max(0.0);
        let node_size = |i: usize| {
            let nd = &graph.nodes[i];
            (finite(nd.width) + spacing, finite(nd.height) + spacing)
        };
        // 子图排好后的尺寸（含内边距）与成员相对子图中心的位置。
        let mut cluster_size = vec![(0.0f64, 0.0f64); nc];
        let mut rel: Vec<Point> = vec![Point::default(); n];
        let mut rel_cluster: Vec<Point> = vec![Point::default(); nc];
        let (mut node_slot, mut cluster_slot) = (vec![0usize; n], vec![0usize; nc]);
        for &c in &order {
            let members = &units[c];
            if members.is_empty() {
                continue;
            }
            let half_spacing = finite(self.combo_spacing).max(0.0) / 2.0;
            let size_of = |u: Unit| match u {
                Unit::Node(i) => node_size(i),
                Unit::Cluster(k) => (
                    cluster_size[k].0 + half_spacing,
                    cluster_size[k].1 + half_spacing,
                ),
            };
            let sub_nodes: Vec<Node> = members
                .iter()
                .map(|&u| {
                    let (w, h) = size_of(u);
                    Node {
                        width: w,
                        height: h,
                        cluster: None,
                    }
                })
                .collect();
            // 边：两端提升到这一层的成员（成员在这一层里的序号先记下，查找 O(1)）。
            for (k, &u) in members.iter().enumerate() {
                match u {
                    Unit::Node(i) => node_slot[i] = k,
                    Unit::Cluster(q) => cluster_slot[q] = k,
                }
            }
            let index_of = |mut u: Unit| -> Option<usize> {
                for _ in 0..=nc + 1 {
                    if parent_of(u) == c {
                        return Some(match u {
                            Unit::Node(i) => node_slot[i],
                            Unit::Cluster(q) => cluster_slot[q],
                        });
                    }
                    let p = parent_of(u);
                    if p == root {
                        return None;
                    }
                    u = Unit::Cluster(p);
                }
                None
            };
            let sub_edges: Vec<Edge> = graph
                .edges
                .iter()
                .filter_map(|e| {
                    let s = index_of(Unit::Node(e.source))?;
                    let t = index_of(Unit::Node(e.target))?;
                    (s != t).then(|| Edge::new(s, t))
                })
                .collect();
            let sub = Graph {
                nodes: sub_nodes,
                edges: sub_edges,
                clusters: Vec::new(),
            };
            let part = if c == root { &self.outer } else { &self.inner };
            let laid = part.layout().layout(&sub)?;
            // 相对于成员外接框中心的位置。
            let mut b: Option<(f64, f64, f64, f64)> = None;
            for (k, r) in laid.nodes.iter().enumerate() {
                let (w, h) = (sub.nodes[k].width, sub.nodes[k].height);
                let cc = r.center();
                let bb = (
                    cc.x - w / 2.0,
                    cc.y - h / 2.0,
                    cc.x + w / 2.0,
                    cc.y + h / 2.0,
                );
                b = Some(match b {
                    None => bb,
                    Some(o) => (o.0.min(bb.0), o.1.min(bb.1), o.2.max(bb.2), o.3.max(bb.3)),
                });
            }
            let (x0, y0, x1, y1) = b.unwrap_or_default();
            let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            for (k, &u) in members.iter().enumerate() {
                let p = laid.nodes[k].center();
                let p = Point::new(p.x - mx, p.y - my);
                match u {
                    Unit::Node(i) => rel[i] = p,
                    Unit::Cluster(q) => rel_cluster[q] = p,
                }
            }
            if c != root {
                let pad = self
                    .combo_padding
                    .map(finite)
                    .unwrap_or(finite(graph.clusters[c].padding))
                    .max(0.0);
                cluster_size[c] = (x1 - x0 + 2.0 * pad, y1 - y0 + 2.0 * pad);
            }
        }
        // 由外向内累加成全局坐标：子图的中心 = 父中心 + 相对位置。
        let center = self
            .center
            .map(|p| Point::new(finite(p.x), finite(p.y)))
            .unwrap_or(Point::new(
                finite(self.width) / 2.0,
                finite(self.height) / 2.0,
            ));
        let mut abs_cluster = vec![Point::default(); nc];
        let mut top_down: Vec<usize> = (0..nc).collect();
        top_down.sort_by_key(|&c| depth(c));
        for c in top_down {
            let base = graph.clusters[c].parent.map_or(center, |p| abs_cluster[p]);
            abs_cluster[c] = Point::new(base.x + rel_cluster[c].x, base.y + rel_cluster[c].y);
        }
        let centers: Vec<Point> = (0..n)
            .map(|i| {
                let base = graph.nodes[i].cluster.map_or(center, |c| abs_cluster[c]);
                Point::new(base.x + rel[i].x, base.y + rel[i].y)
            })
            .collect();
        Ok(from_centers(graph, &centers))
    }
}
