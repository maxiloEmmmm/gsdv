//! `gsdv nmk spec drop NODE --why …` in the runtime: which node is deleted (a step, task or
//! project no References list), which open changes go with it, and their cancellation once
//! the deletion committed.
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_model::NmkRequirement;
use serde_json::{Value, json};

impl WorkspaceRuntime {
    /// The node to delete, and the open changes on it or below it; refused for a repository
    /// and for a node a coordination item still lists in its References.
    /// Example: "st1sss" -> (step st1sss, ["c9"]); "shop" -> Err("… 仓库规格不能 drop").
    pub(super) fn nmk_drop_target(
        &self,
        index: usize,
        target: &str,
    ) -> Result<(NmkRequirement, Vec<String>), String> {
        let node = self.nmk_spec_target(index, target)?;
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
            .filter(|(_, at)| super::doc_route::at_or_below(&at.id, &node.spec_id))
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
        let changes = self
            .nmk_ledger(index)?
            .changes
            .iter()
            .filter(|(_, change)| change.is_open())
            .filter(|(_, change)| super::doc_route::at_or_below(&change.node, &node.spec_id))
            .map(|(id, _)| id.clone())
            .collect();
        Ok((node, changes))
    }

    /// Cancel the open `changes` of a node `by` deleted with the words `why`; one entry per
    /// change: what the cancellation took, or why it could not be cancelled.
    /// Example: ("n1", "store 不做了", ["c9"]) -> [{"change": "c9", "withdrawn": ["d5"]}].
    pub(super) fn nmk_cancel_dropped(
        &mut self,
        index: usize,
        by: &str,
        why: &str,
        changes: &[String],
    ) -> Vec<Value> {
        let reason = format!("{why}（文档里已删除）");
        let at = crate::file_sink::now_ms();
        changes
            .iter()
            .map(|change| {
                let cancelled = self.nmk_ledger_mut(index).and_then(|ledger| {
                    ledger
                        .cancel_change(change, by, &reason, at)
                        .map_err(|error| error.to_string())
                });
                match cancelled {
                    Ok(done) => json!({"change": change, "m": done.m, "withdrawn": done.withdrawn}),
                    Err(error) => json!({"change": change, "error": error}),
                }
            })
            .collect()
    }
}
