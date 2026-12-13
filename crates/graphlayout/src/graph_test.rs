use super::*;
use std::collections::VecDeque;

/// `n` 个空节点与给定的边。
fn graph(n: usize, edges: &[(usize, usize)]) -> Graph {
    Graph {
        nodes: vec![Node::default(); n],
        edges: edges.iter().map(|&(s, t)| Edge::new(s, t)).collect(),
        clusters: Vec::new(),
    }
}

#[test]
fn degrees_skip_self_loops_like_antv_layout() {
    // @antv/layout 2.x `buildDegreeCache` 跳过自环；多重边各算一次。
    let g = graph(3, &[(0, 1), (0, 2), (1, 1), (0, 1)]);
    assert_eq!(g.degrees(), vec![3, 2, 1]);
}

#[test]
fn adjacency_and_bfs_ignore_self_loops() {
    let g = graph(4, &[(0, 1), (1, 2), (2, 2)]);
    let adj = g.adjacency();
    assert_eq!(adj, vec![vec![1], vec![0, 2], vec![1], vec![]]);
    let mut dist = vec![0; 4];
    bfs(&adj, 0, &mut dist, &mut VecDeque::new());
    assert_eq!(dist, vec![0, 1, 2, usize::MAX]);
}
