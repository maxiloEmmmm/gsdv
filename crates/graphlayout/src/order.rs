//! 节点顺序：按度数、按给定键、按拓扑（对应 @antv/layout 的 `orderByDegree` / `orderBySorter` /
//! `orderByTopology`）。网格、环形、同心圆布局先排好顺序再按顺序放节点。
//!
//! 排序都是稳定的（与 JS 的 `Array.prototype.sort` 一致）：键相同的节点保持输入顺序。

use crate::graph::Graph;
use std::cmp::Ordering;

/// 排序键：数值排在字符串前面，各自按自然顺序比较（NaN 视为相等）。
#[derive(Debug, Clone, PartialEq)]
pub enum SortKey {
    /// 数值。
    Num(f64),
    /// 字符串（按字节序比较）。
    Str(String),
}

impl SortKey {
    /// 两个键的顺序。示例：`Num(1) < Num(2)`；`Num(9) < Str("a")`；`Str("a") < Str("b")`。
    pub fn compare(&self, other: &SortKey) -> Ordering {
        match (self, other) {
            (SortKey::Num(a), SortKey::Num(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
            (SortKey::Num(_), SortKey::Str(_)) => Ordering::Less,
            (SortKey::Str(_), SortKey::Num(_)) => Ordering::Greater,
            (SortKey::Str(a), SortKey::Str(b)) => a.cmp(b),
        }
    }
}

/// 节点顺序。
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Order {
    /// 输入顺序。
    #[default]
    Input,
    /// 度数从大到小（@antv/layout `orderByDegree(model)`，网格 / 同心圆的默认）。
    Degree,
    /// 度数从小到大（环形布局 `ordering: 'degree'`）。
    DegreeAsc,
    /// 按每个节点的键升序（下标同 [`Graph::nodes`]；长度不符时按输入顺序）。
    Keys(Vec<SortKey>),
    /// 按键降序（同心圆的 `sortBy` 字段：值大的在内圈）。
    KeysDesc(Vec<SortKey>),
    /// 按拓扑（环形布局 `ordering: 'topology'` / `'topology-directed'`）：相邻的节点尽量挨着。
    Topology {
        /// 只沿边的方向找下一个（`topology-directed`）。
        directed: bool,
    },
}

/// 每个节点的度数（入 + 出；自环算 2，与 graphlib 一致）。
///
/// 示例：边 `0 → 1`、`0 → 2` -> `[2, 1, 1]`。
pub fn degrees(graph: &Graph) -> Vec<usize> {
    let mut d = vec![0; graph.nodes.len()];
    for e in &graph.edges {
        if e.source < d.len() && e.target < d.len() {
            d[e.source] += 1;
            d[e.target] += 1;
        }
    }
    d
}

/// 按 `order` 排出的节点下标序列（一个排列）。
///
/// 示例：度数 `[1, 3, 2]`，`Order::Degree` -> `[1, 2, 0]`；`Order::Input` -> `[0, 1, 2]`。
pub fn arrange(graph: &Graph, order: &Order) -> Vec<usize> {
    let n = graph.nodes.len();
    let mut idx: Vec<usize> = (0..n).collect();
    match order {
        Order::Input => {}
        Order::Degree => {
            let d = degrees(graph);
            idx.sort_by(|&a, &b| d[b].cmp(&d[a]));
        }
        Order::DegreeAsc => {
            let d = degrees(graph);
            idx.sort_by(|&a, &b| d[a].cmp(&d[b]));
        }
        Order::Keys(keys) if keys.len() == n => {
            idx.sort_by(|&a, &b| keys[a].compare(&keys[b]));
        }
        Order::KeysDesc(keys) if keys.len() == n => {
            idx.sort_by(|&a, &b| keys[b].compare(&keys[a]));
        }
        Order::Keys(_) | Order::KeysDesc(_) => {}
        Order::Topology { directed } => idx = topology(graph, *directed),
    }
    idx
}

/// @antv/layout 的 `orderByTopology`：从第一个节点出发，下一个优先取当前节点的邻居里
/// 与下一个输入节点度数相同的，否则取第一个没用过的节点。
///
/// 示例：链 `0 - 1 - 2`（输入顺序 `[0, 2, 1]` 的下标）-> 相邻节点挨着排。
fn topology(graph: &Graph, directed: bool) -> Vec<usize> {
    let n = graph.nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let deg = degrees(graph);
    let mut both: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut succ: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in &graph.edges {
        if e.source >= n || e.target >= n {
            continue;
        }
        both[e.source].push(e.target);
        both[e.target].push(e.source);
        succ[e.source].push(e.target);
    }
    let mut picked = vec![false; n];
    let mut out = vec![0];
    picked[0] = true;
    for i in 1..n {
        let current = *out.last().unwrap_or(&0);
        let next_deg = if i < n - 1 { deg[i + 1] } else { 0 };
        let neighbor = both[current].contains(&i);
        if (i == n - 1 || deg[i] != next_deg || neighbor) && !picked[i] {
            out.push(i);
            picked[i] = true;
            continue;
        }
        let children = if directed {
            &succ[current]
        } else {
            &both[current]
        };
        let found = children
            .iter()
            .copied()
            .find(|&c| deg[c] == deg[i] && !picked[c]);
        let pick = found.or_else(|| (0..n).find(|&k| !picked[k]));
        if let Some(k) = pick {
            out.push(k);
            picked[k] = true;
        }
    }
    // 循环里每步最多取一个；漏掉的（理论上没有）按输入顺序补上，保证是排列。
    out.extend((0..n).filter(|&k| !picked[k]));
    out.truncate(n);
    out
}
