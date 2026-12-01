//! 只算节点中心的布局（网格、环形、同心圆、径向、预设坐标）共用的收尾：中心 → [`Positions`]。
//!
//! 这些布局不走线：边是两个中心之间的直线（自环为空），由前端按边的类型重新算路径；
//! 子图框是成员框的并再加 `padding`（由内向外，嵌套的子图包住子子图），与 G6 对不感知 combo 的
//! 布局的做法一致。最后整体平移到 `(0, 0)` 起。

use crate::geom::{Point, Rect};
use crate::graph::{Graph, Positions};

/// 由每个节点的中心得到完整的位置。
///
/// 示例：两个 10×10 的节点，中心 `(5, 5)` 与 `(45, 5)`，一条边 -> 节点框 `(0,0,10,10)` 与
/// `(40,0,10,10)`，边 `[(5,5), (45,5)]`，总宽 50、高 10。
pub fn from_centers(graph: &Graph, centers: &[Point]) -> Positions {
    let mut nodes: Vec<Rect> = graph
        .nodes
        .iter()
        .zip(centers)
        .map(|(n, c)| {
            let (w, h) = (finite(n.width), finite(n.height));
            Rect::new(finite(c.x) - w / 2.0, finite(c.y) - h / 2.0, w, h)
        })
        .collect();
    nodes.resize(graph.nodes.len(), Rect::default());
    let clusters = cluster_boxes(graph, &nodes);
    let mut bounds: Option<Rect> = None;
    for r in nodes.iter().chain(clusters.iter().filter(|r| r.w > 0.0)) {
        bounds = Some(bounds.map_or(*r, |b| b.union(r)));
    }
    let b = bounds.unwrap_or_default();
    let (dx, dy) = (-b.x, -b.y);
    let shift = |r: Rect| Rect::new(r.x + dx, r.y + dy, r.w, r.h);
    let nodes: Vec<Rect> = nodes.into_iter().map(shift).collect();
    let clusters = clusters
        .into_iter()
        .map(|r| if r.w > 0.0 { shift(r) } else { r })
        .collect();
    let edges = graph
        .edges
        .iter()
        .map(|e| match (nodes.get(e.source), nodes.get(e.target)) {
            (Some(a), Some(b)) if e.source != e.target => vec![a.center(), b.center()],
            _ => Vec::new(),
        })
        .collect();
    Positions {
        labels: vec![None; graph.edges.len()],
        nodes,
        edges,
        clusters,
        width: b.w,
        height: b.h,
    }
}

/// 子图框：直接成员（节点与子子图）框的并，四周加 `padding`；没有成员的是空矩形。
///
/// 示例：子图 0 含两个节点 `(0,0,10,10)`、`(20,0,10,10)`，padding 5 -> `(-5,-5,40,20)`。
pub fn cluster_boxes(graph: &Graph, nodes: &[Rect]) -> Vec<Rect> {
    let nc = graph.clusters.len();
    let mut boxes: Vec<Option<Rect>> = vec![None; nc];
    let add = |boxes: &mut Vec<Option<Rect>>, c: usize, r: Rect| {
        boxes[c] = Some(boxes[c].map_or(r, |b| b.union(&r)));
    };
    for (n, r) in graph.nodes.iter().zip(nodes) {
        if let Some(c) = n.cluster.filter(|&c| c < nc) {
            add(&mut boxes, c, *r);
        }
    }
    // 深的先收尾，再并进父子图。
    let depth = |mut c: usize| {
        let mut d = 0;
        while let Some(p) = graph.clusters[c].parent.filter(|&p| p < nc) {
            d += 1;
            c = p;
            if d > nc {
                break;
            }
        }
        d
    };
    let mut order: Vec<usize> = (0..nc).collect();
    order.sort_by_key(|&c| std::cmp::Reverse(depth(c)));
    let mut done: Vec<Rect> = vec![Rect::default(); nc];
    for c in order {
        let Some(inner) = boxes[c] else { continue };
        let p = finite(graph.clusters[c].padding).max(0.0);
        let r = Rect::new(
            inner.x - p,
            inner.y - p,
            inner.w + 2.0 * p,
            inner.h + 2.0 * p,
        );
        done[c] = r;
        if let Some(parent) = graph.clusters[c].parent.filter(|&p| p < nc) {
            add(&mut boxes, parent, r);
        }
    }
    done
}

/// 非有限值换成 0（不可信输入里的 NaN / 无穷不扩散到坐标）。示例：`NaN -> 0`；`3.5 -> 3.5`。
pub(crate) fn finite(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}
