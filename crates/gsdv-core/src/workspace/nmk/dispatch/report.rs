//! `gsdv nmk report`: M found a defect in another step, or a companion change another
//! repository needs, while working on a change. It goes to that node's N as a decision; the
//! change that found it does not carry the fix. The N's answer (a fix change, a new step, or
//! why not) returns to M.
use super::*;
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_journal::{self, NmkEvent};
use serde_json::json;

/// Appended to a report whose target is not a step (2.10).
const NEW_STEP_NOTE: &str =
    "与用户确认后在本节点下建 step（`spec add-step`），由新 step 的 N 提交。";

impl<D: Default> WorkspaceRuntime<D> {
    /// Record and deliver a report, e.g. m1 `report c86 lpsjl1 'EPERM …'` -> d20 for the N of
    /// step lpsjl1, online now or in its first digest once opened. A target that is not a step
    /// (`仓库名`, `仓库名#pppp/tttt`, a repo / project / task N) gets the same `report` decision,
    /// asking its N to add a step for it with the user (2.10).
    pub(in crate::workspace::nmk) fn nmk_report(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        node: &str,
        text: &str,
    ) -> Reply {
        if !self.slots[index].data.nmk.managers.contains_key(actor) {
            return Err("only a manager may report to another node".into());
        }
        let target = self.nmk_node_target(index, node)?;
        if target == crate::nmk_model::WORKSPACE_N {
            return Err("the workspace N takes no reports: name the repository or node".into());
        }
        let step = self
            .nmk_requirement(index, &target)
            .is_some_and(|n| n.kind == WorkflowAgentTargetKind::Step);
        let text = if step {
            text.trim().to_owned()
        } else {
            format!("{}\n{NEW_STEP_NOTE}", text.trim())
        };
        let (id, created) = self.slots[index]
            .data
            .nmk
            .report(actor, change_id, &target, &text)?;
        if !created {
            return Ok(json!({"decision_id":id, "source_n":target, "duplicate":true}));
        }
        let running = self.nmk_host_running(index, &target);
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Report,
            json!({"agent": actor, "change": change_id, "node": target, "decision": id,
                "running": running, "text": text}),
        );
        let mut reply = self.notify_nmk_decision(index, actor, &id);
        reply["running"] = json!(running);
        Ok(reply)
    }
}
