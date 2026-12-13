//! 与算法无关的输入（[`Graph`]）、输出（[`Positions`]）与 [`Layout`] trait。
//!
//! 每种布局算法是一个实现 [`Layout`] 的配置结构（现在只有 [`crate::LayeredLayout`]；以后的
//! force / radial / circular / concentric / grid / 树布局并列加在这里，对应 @antv/layout）。
//! 输入只有尺寸与拓扑，不含文字或样式；文字度量由调用方先做，换成节点尺寸。

use crate::geom::{Point, Rect};

/// 节点：尺寸与所在的子图。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Node {
    /// 宽。
    pub width: f64,
    /// 高。
    pub height: f64,
    /// 所在的子图（[`Graph::clusters`] 的下标，`None` 是顶层）。
    pub cluster: Option<usize>,
}

/// 边。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    /// 起点（[`Graph::nodes`] 的下标）。
    pub source: usize,
    /// 终点。
    pub target: usize,
    /// 最少跨的层数（分层布局用，至少 1）。
    pub min_len: usize,
    /// 标签尺寸（宽, 高）；分层布局给它在边的中间留位置。
    pub label: Option<(f64, f64)>,
}

impl Edge {
    /// 无标签、跨一层的边。示例：`Edge::new(0, 1)` -> `0 → 1`，`min_len = 1`。
    pub fn new(source: usize, target: usize) -> Edge {
        Edge {
            source,
            target,
            min_len: 1,
            label: None,
        }
    }
}

/// 子图（G6 的 combo）：框住成员，可以嵌套。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Cluster {
    /// 父子图（`None` 是顶层）。
    pub parent: Option<usize>,
    /// 框外沿到内容的距离。
    pub padding: f64,
}

/// 布局输入。
#[derive(Debug, Clone, Default)]
pub struct Graph {
    /// 节点。
    pub nodes: Vec<Node>,
    /// 边。
    pub edges: Vec<Edge>,
    /// 子图。
    pub clusters: Vec<Cluster>,
}

/// 布局输出（坐标从 `(0, 0)` 开始，向右、向下为正）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Positions {
    /// 每个节点的框。
    pub nodes: Vec<Rect>,
    /// 每条边经过的点（起点中心 → 终点中心，中间是拐点）；自环为空。
    pub edges: Vec<Vec<Point>>,
    /// 每条边标签的框。
    pub labels: Vec<Option<Rect>>,
    /// 每个子图的框（没有成员的子图是空矩形）。
    pub clusters: Vec<Rect>,
    /// 总宽。
    pub width: f64,
    /// 总高。
    pub height: f64,
}

/// 布局失败。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    /// 边或子图引用了不存在的下标，或子图的父链有环。
    InvalidIndex,
    /// 中间结构（含长边的虚拟节点）超过了节点上限。
    TooLarge,
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LayoutError::InvalidIndex => f.write_str("graph refers to a missing node or cluster"),
            LayoutError::TooLarge => f.write_str("graph is too large to lay out"),
        }
    }
}

impl std::error::Error for LayoutError {}

/// 布局算法。
pub trait Layout {
    /// 算出 `graph` 的位置。示例：两个节点一条边 -> 两个节点框、一条折线。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError>;
}

impl Graph {
    /// 检查下标与子图父链。示例：节点指向不存在的子图 -> `Err(InvalidIndex)`；正常的图 -> `Ok(())`。
    pub fn validate(&self) -> Result<(), LayoutError> {
        let nc = self.clusters.len();
        let ok_cluster = |c: Option<usize>| c.is_none_or(|c| c < nc);
        if !self.nodes.iter().all(|n| ok_cluster(n.cluster))
            || !self.clusters.iter().all(|c| ok_cluster(c.parent))
            || !self
                .edges
                .iter()
                .all(|e| e.source < self.nodes.len() && e.target < self.nodes.len())
        {
            return Err(LayoutError::InvalidIndex);
        }
        for start in 0..nc {
            let mut c = self.clusters[start].parent;
            let mut steps = 0;
            while let Some(p) = c {
                steps += 1;
                if steps > nc {
                    return Err(LayoutError::InvalidIndex);
                }
                c = self.clusters[p].parent;
            }
        }
        Ok(())
    }

    /// 无向邻接表（去掉自环与越界的边；多重边各记一次）。示例：边 `0 → 1` -> `[[1], [0]]`。
    pub fn adjacency(&self) -> Vec<Vec<usize>> {
        let n = self.nodes.len();
        let mut adj = vec![Vec::new(); n];
        for e in &self.edges {
            if e.source < n && e.target < n && e.source != e.target {
                adj[e.source].push(e.target);
                adj[e.target].push(e.source);
            }
        }
        adj
    }

    /// 每个节点的度数（入 + 出，多重边各算一次，自环不算）。与 @antv/layout 2.x 的 `GraphData.degree`
    /// （`buildDegreeCache` 跳过 `source === target` 的边）一致——G6 v5 的布局（concentric 排序、force 的质量、
    /// force-atlas2）都用它。注意它与两种 graphlib 都不同：@antv/graphlib 2.x 的 `getDegree` 把自环算 1 次，
    /// dagre 的 graphlib（`nodeEdges`）算 2 次。
    ///
    /// 示例：边 `0 → 1`、`0 → 2`、`1 → 1` -> `[2, 1, 1]`。
    pub fn degrees(&self) -> Vec<usize> {
        let n = self.nodes.len();
        let mut d = vec![0; n];
        for e in &self.edges {
            if e.source < n && e.target < n && e.source != e.target {
                d[e.source] += 1;
                d[e.target] += 1;
            }
        }
        d
    }
}

/// 邻接表 `adj` 上从 `src` 出发的 BFS 跳数，写进 `dist`（不可达为 `usize::MAX`）；`queue` 是复用的队列。
///
/// 示例：链 `0-1-2`、`src = 0` -> `dist = [0, 1, 2]`。
pub fn bfs(
    adj: &[Vec<usize>],
    src: usize,
    dist: &mut [usize],
    queue: &mut std::collections::VecDeque<usize>,
) {
    dist.iter_mut().for_each(|d| *d = usize::MAX);
    queue.clear();
    if src >= dist.len() {
        return;
    }
    dist[src] = 0;
    queue.push_back(src);
    while let Some(v) = queue.pop_front() {
        for &u in &adj[v] {
            if dist[u] == usize::MAX {
                dist[u] = dist[v] + 1;
                queue.push_back(u);
            }
        }
    }
}

#[cfg(test)]
#[path = "graph_test.rs"]
mod tests;
