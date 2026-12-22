//! The order of steps not started yet: the column each stands in right of now. Order only,
//! never time: free steps first, then what waits for them.
use crate::nmk_read::TodoStep;
use crate::spec_graph::{Graph, NodeKind};
use std::collections::HashMap;

/// The column of each step in `steps`, in their order. Example: a1 free, b2 after a1, c3 after
/// b2, d4 after a change under way -> [0, 1, 2, 1].
pub fn columns(steps: &[&TodoStep], graph: &Graph) -> Vec<usize> {
    let at_of: HashMap<&str, usize> = steps
        .iter()
        .enumerate()
        .map(|(at, step)| (step.node.as_str(), at))
        .collect();
    let after: Vec<Vec<usize>> = steps
        .iter()
        .map(|step| {
            step.waits
                .iter()
                .flat_map(|wait| steps_of(graph, wait))
                .filter_map(|node| at_of.get(graph.nodes[node].id.as_str()).copied())
                .collect()
        })
        .collect();
    // Each round settles one more link of the longest chain; a circle stops at the bound.
    let mut columns: Vec<usize> = steps
        .iter()
        .map(|step| usize::from(!step.waits.is_empty()))
        .collect();
    for _ in 0..steps.len() {
        let mut moved = false;
        for at in 0..steps.len() {
            let least = after[at]
                .iter()
                .filter(|other| **other != at)
                .map(|&other| columns[other] + 1)
                .max()
                .unwrap_or(0);
            if least > columns[at] && least < steps.len() {
                columns[at] = least;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    columns
}

/// The steps of graph node `id`: itself, or every step under it and its parts. Example: task
/// "shop#p1/t1" with a1 and b2 -> [a1, b2]; unknown -> [].
fn steps_of(graph: &Graph, id: &str) -> Vec<usize> {
    let mut seen = vec![false; graph.nodes.len()];
    let mut stack: Vec<usize> = graph.find(id).into_iter().collect();
    let mut steps = Vec::new();
    while let Some(node) = stack.pop() {
        if std::mem::replace(&mut seen[node], true) {
            continue;
        }
        if graph.nodes[node].kind == NodeKind::Step {
            steps.push(node);
        }
        stack.extend(graph.children(node).iter().chain(graph.parts(node)));
    }
    steps
}
