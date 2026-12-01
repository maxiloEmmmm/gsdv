//! 从边得到树结构（G6 `createTreeStructure`：每条边 `source → target` 把 source 设成 target 的父节点，
//! 后面的边覆盖前面的）。成环的部分断开：从没走到的节点里按下标取一个当根，切掉它的父边。

use crate::graph::Graph;

/// 森林：每个节点的父节点、子节点（按边的顺序）、深度，以及根（按节点下标）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Forest {
    /// 根（没有父节点的节点，按下标升序；成环处断开的节点排在后面）。
    pub roots: Vec<usize>,
    /// 每个节点的子节点（按设成父子的那条边在数据里的顺序）。
    pub children: Vec<Vec<usize>>,
    /// 每个节点的父节点。
    pub parent: Vec<Option<usize>>,
    /// 把节点挂到父节点上的那条边（[`Graph::edges`] 的下标）。
    pub parent_edge: Vec<Option<usize>>,
    /// 深度（根为 0）。
    pub depth: Vec<usize>,
}

impl Forest {
    /// 由 `n` 个节点与边 `(source, target)` 建森林；自环、越界的边忽略。
    ///
    /// 示例：`new(3, &[(0, 1), (0, 2)])` -> 根 `[0]`，`children[0] = [1, 2]`，深度 `[0, 1, 1]`；
    /// `new(2, &[(0, 1), (1, 0)])`（环）-> 后一条边让 1 成了 0 的父节点、0 成了 1 的父节点，
    /// 断开后根 `[0]`，`children[0] = [1]`。
    pub fn new(n: usize, edges: &[(usize, usize)]) -> Forest {
        let mut parent: Vec<Option<usize>> = vec![None; n];
        let mut parent_edge: Vec<Option<usize>> = vec![None; n];
        for (k, &(s, t)) in edges.iter().enumerate() {
            if s != t && s < n && t < n {
                parent[t] = Some(s);
                parent_edge[t] = Some(k);
            }
        }
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (k, &(s, t)) in edges.iter().enumerate() {
            if s < n && t < n && parent_edge[t] == Some(k) {
                children[s].push(t);
            }
        }
        let mut depth = vec![usize::MAX; n];
        let mut roots: Vec<usize> = (0..n).filter(|&i| parent[i].is_none()).collect();
        let mut stack: Vec<usize> = Vec::new();
        let mut visit = |r: usize, depth: &mut Vec<usize>, children: &Vec<Vec<usize>>| {
            depth[r] = 0;
            stack.push(r);
            while let Some(v) = stack.pop() {
                for &c in &children[v] {
                    if depth[c] == usize::MAX {
                        depth[c] = depth[v] + 1;
                        stack.push(c);
                    }
                }
            }
        };
        for &r in &roots {
            visit(r, &mut depth, &children);
        }
        // 环上的节点从根走不到：按下标取一个当根（切掉它的父边），再走一遍。
        for i in 0..n {
            if depth[i] != usize::MAX {
                continue;
            }
            if let Some(p) = parent[i].take() {
                children[p].retain(|&c| c != i);
            }
            parent_edge[i] = None;
            roots.push(i);
            visit(i, &mut depth, &children);
        }
        Forest {
            roots,
            children,
            parent,
            parent_edge,
            depth,
        }
    }

    /// 由布局图的边建森林。示例：见 [`Forest::new`]。
    pub fn from_graph(graph: &Graph) -> Forest {
        let edges: Vec<(usize, usize)> = graph.edges.iter().map(|e| (e.source, e.target)).collect();
        Forest::new(graph.nodes.len(), &edges)
    }

    /// 以 `root` 为根的子树的先序（含根；子节点按顺序）。示例：`0 → [1, 2]`、`1 → [3]` -> `[0, 1, 3, 2]`。
    pub fn preorder(&self, root: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(v) = stack.pop() {
            out.push(v);
            stack.extend(self.children[v].iter().rev());
        }
        out
    }
}
