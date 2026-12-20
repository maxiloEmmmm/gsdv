//! `gsdv nmk spec drop NODE --why …` in the runtime: which node is deleted (any N may delete a
//! step, task or project no References list), which open changes go with it, and their
//! cancellation through the cancel path once the deletion committed.
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_model::NmkRequirement;
use serde_json::{Value, json};

impl WorkspaceRuntime {
    /// The node to delete, and the open changes on it or below it in the tree; refused for a
    /// repository and for a node a coordination item still lists in its References.
    /// Example: "st1sss" -> (step st1sss, ["c9"]); "shop" -> Err("… 仓库规格不能 drop").
    pub(super) fn nmk_drop_target(
        &self,
        index: usize,
        target: &str,
    ) -> Result<(NmkRequirement, Vec<String>), String> {
        let id = self.nmk_node_target(index, target)?;
        let node = self
            .nmk_requirement(index, &id)
            .cloned()
            .ok_or_else(|| format!("{target}: the node is not in the loaded workflow"))?;
        if !matches!(node.kind, Kind::Step | Kind::Task | Kind::Project) {
            return Err(format!("{} 是仓库：仓库规格不能 drop", node.spec_id));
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
                "{} 还被 {} 的 References 列为部分：先从那里去掉，再 drop",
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

    /// Cancel every open change whose node a load no longer has while an ancestor of it is still
    /// loaded (the step was deleted from the document by a plain commit, not `spec drop`), as
    /// `spec drop` would; the owner of that ancestor cancels it and is told.
    /// Example: step 11d67a gone from task qkm7, c6 on it -> c6 cancelled by n-i-download, which
    /// hears "c6 的 step 已从规格中删除"; a node whose whole repository failed to load -> kept.
    pub(super) fn nmk_cancel_vanished(&mut self, index: usize) {
        let state = &self.slots[index].data.nmk;
        let vanished: Vec<(String, String)> = state
            .changes
            .iter()
            .filter(|(_, change)| change.open())
            .filter_map(|(id, change)| {
                let target = change.target();
                if self.nmk_requirement(index, target).is_some() {
                    return None;
                }
                // The closest ancestor still loaded proves the document was read without it.
                let mut at = target;
                let owner = loop {
                    let (head, _) = at.rsplit_once('-')?;
                    if let Some(node) = self.nmk_requirement(index, head) {
                        break self.nmk_owner(index, node);
                    }
                    at = head;
                };
                Some((id.clone(), owner))
            })
            .collect();
        for (change, owner) in vanished {
            match self.nmk_cancel_open(index, &owner, &change, "step 已从规格中删除") {
                Ok(_) => self.nmk_notify_news(
                    index,
                    &owner,
                    format!("[NMK] {change} 的 step 已从规格中删除，gsdv 已取消 {change}。"),
                ),
                Err(error) => {
                    log::warn!("NMK could not cancel {change} of a deleted step: {error}")
                }
            }
        }
    }
}
