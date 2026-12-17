//! `gsdv nmk spec drop NODE --why …` in the runtime: who may delete a node (the N of its tree
//! parent: a task N its steps, a project N its tasks; the workspace N what it still owns),
//! which open changes go with it, and their cancellation through the cancel path once the
//! deletion committed. Removing a cut scope is one action: no request to the node's own N.
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_model::{NmkRequirement, WORKSPACE_N};
use serde_json::{Value, json};

impl WorkspaceRuntime {
    /// The node `actor` deletes, and the open changes on it or below it in the tree; refused
    /// for anyone but the N of its parent (or the workspace N on what it owns), for a
    /// repository, and for a node a coordination item still lists in its References.
    /// Example: (task N t5s6, "st1sss") -> (step st1sss, ["c9"]); (step N, its own step) ->
    /// Err("只有 … 的 N 能删 …").
    pub(super) fn nmk_drop_target(
        &self,
        index: usize,
        actor: &str,
        target: &str,
    ) -> Result<(NmkRequirement, Vec<String>), String> {
        let nodes = self.nmk_requirements(index);
        // A bare step ID names a step of the caller's task first, then the one step with it.
        let bare = |node: &&NmkRequirement| {
            node.kind == Kind::Step && node.id.rsplit('-').next() == Some(target)
        };
        let mine = nodes
            .iter()
            .filter(bare)
            .find(|node| node.parent.as_deref() == Some(actor));
        let only = match nodes.iter().filter(bare).collect::<Vec<_>>().as_slice() {
            [one] => Some(*one),
            _ => None,
        };
        let node = match mine.or(only) {
            Some(node) => node.clone(),
            None => self.nmk_spec_target(index, target)?,
        };
        if matches!(node.kind, Kind::Repo | Kind::Workspace) {
            return Err(format!("{} 是仓库：仓库规格不能 drop", node.spec_id));
        }
        let parent = node.parent.clone().unwrap_or_default();
        let owned = actor == WORKSPACE_N && self.slots[index].data.nmk.ws_owns(&node.spec_id);
        if parent != actor && !owned {
            return Err(format!(
                "只有 {} 的上一级（{parent}）的 N 能删 {}：把用户的话 `request` 给那个 N",
                node.spec_id, node.spec_id
            ));
        }
        // A part a coordination item lists would leave a dangling reference.
        let facts = self.nmk_facts(index);
        let graph = &facts.graph;
        let listed: Vec<String> = graph
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, at)| {
                at.id == node.spec_id || at.id.starts_with(&format!("{}/", node.spec_id))
            })
            .flat_map(|(at, _)| graph.referrers(at))
            .map(|&from| graph.nodes[from].id.clone())
            .collect();
        if !listed.is_empty() {
            return Err(format!(
                "{} 还被 {} 的 References 列为部分：先从那里去掉（那是它的 N 的文档：request 它），再 drop",
                node.spec_id,
                listed.join("、")
            ));
        }
        let state = &self.slots[index].data.nmk;
        let changes = state
            .changes
            .iter()
            .filter(|(_, change)| change.open())
            .filter(|(_, change)| self.nmk_tree_below(index, change.target(), &node.id))
            .map(|(id, _)| id.clone())
            .collect();
        Ok((node, changes))
    }

    /// Whether node `n` is `top` or below it in the tree (parents only, no References).
    /// Example: (step st1sss, its task t5s6) -> true; (another task's step, t5s6) -> false.
    fn nmk_tree_below(&self, index: usize, n: &str, top: &str) -> bool {
        let mut current = Some(n.to_owned());
        while let Some(id) = current {
            if id == top {
                return true;
            }
            current = self
                .nmk_requirement(index, &id)
                .and_then(|node| node.parent.clone());
        }
        false
    }

    /// Cancel the open `changes` of a node `by` deleted with the user's words `why`, through the
    /// cancel path; one entry per change: its cancel reply, or why it could not be cancelled.
    /// Example: (n-t5s6, "用户：store 不做了", ["c9"]) -> [{"change_id":"c9","cancelled":{…},…}].
    pub(super) fn nmk_cancel_dropped(
        &mut self,
        index: usize,
        by: &str,
        why: &str,
        changes: &[String],
    ) -> Vec<Value> {
        let reason = format!("{why}（文档里已删除）");
        changes
            .iter()
            .map(
                |change| match self.nmk_cancel_open(index, by, change, &reason) {
                    Ok(reply) => reply,
                    Err(error) => json!({"change_id": change, "error": error}),
                },
            )
            .collect()
    }
}
