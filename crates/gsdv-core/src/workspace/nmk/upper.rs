//! The nodes above an N in the requirement graph: tree parents, and the coordination nodes
//! whose References list it (or one of those), walked up to the top over the loaded reference
//! graph. Read by `show` (open decisions above a node, O-57), plan snapshots (the repositories
//! of the reference chain, O-59) and N's edit note (the plans below an edited node, O-59).
use super::*;
use std::collections::BTreeSet;

/// How a node above was reached; a coordination node is one reached through References.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Via {
    /// A tree parent (task above a step, project above a task, …).
    Parent,
    /// A coordination node listing the node (or one above it) in its References.
    Reference,
}

impl WorkspaceRuntime {
    /// Every node above `n`, each once, with how it was first reached; `n` itself is not
    /// included. A node seen before is not walked again, so a reference cycle ends.
    /// Example: step 3538f0 of orbit-common, listed by task bftc of orbit-api ->
    /// [(common task, Parent), (bftc, Reference), (cmyr, Parent), …].
    pub(super) fn nmk_upper_walk(&self, index: usize, n: &str) -> Vec<(String, Via)> {
        let requirements = self.nmk_requirements(index);
        let facts = self.nmk_facts(index);
        let graph = &facts.graph;
        let mut seen = BTreeSet::new();
        let mut found = Vec::new();
        let mut stack = vec![n.to_owned()];
        while let Some(id) = stack.pop() {
            let Some(node) = requirements.iter().find(|node| node.id == id) else {
                continue;
            };
            let referrers = graph
                .find(&node.spec_id)
                .filter(|_| !node.spec_id.is_empty())
                .map(|at| graph.referrers(at))
                .unwrap_or_default()
                .iter()
                .filter_map(|&at| {
                    let spec_id = &graph.nodes[at].id;
                    requirements
                        .iter()
                        .find(|req| &req.spec_id == spec_id)
                        .map(|req| (req.id.clone(), Via::Reference))
                });
            let parent = node.parent.clone().map(|parent| (parent, Via::Parent));
            for (above, via) in parent.into_iter().chain(referrers) {
                if above != n && seen.insert(above.clone()) {
                    found.push((above.clone(), via));
                    stack.push(above);
                }
            }
        }
        found
    }

    /// The Ns above `n` (see [`Self::nmk_upper_walk`]), as a set.
    /// Example: step ea1429 of task bftc (bftc lists it and 3538f0) -> {bftc, cmyr, orbit-api}.
    pub(super) fn nmk_upper_nodes(&self, index: usize, n: &str) -> BTreeSet<String> {
        self.nmk_upper_walk(index, n)
            .into_iter()
            .map(|(id, _)| id)
            .collect()
    }
}
