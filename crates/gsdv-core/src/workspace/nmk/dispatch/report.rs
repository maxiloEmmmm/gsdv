//! `gsdv nmk report`: M found a defect in another step, or a companion change another
//! repository needs, while working on a change. It goes to that node's N (its intent's N, else
//! the workspace N) as a decision; the change that found it does not carry the fix. The N's
//! answer (a fix change, a new step, or why not) returns to M.
use super::*;
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_journal::{self, NmkEvent};
use serde_json::json;

/// Appended to a report whose target is a task (2.10): the fix is a new step there.
const TASK_STEP_NOTE: &str = "开发：在这个 task 下建 step（`spec add-step`）再提交。";
/// Appended to a report whose target is a repository or project: only a task lists steps.
const ABOVE_TASK_NOTE: &str =
    "开发：step 只能建在 task 下：在合适的 task 下建（没有就 `spec add-task`），再提交。";

impl WorkspaceRuntime {
    /// Record and deliver a report, e.g. m1 `report c86 lpsjl1 'EPERM …'` -> d20 for the N of
    /// step lpsjl1's intent, online now or in its first digest once opened, the text led by
    /// the node it is about. A target that is not a step (`仓库名`, a relative path such as
    /// `infra/orbit-deploy`, `仓库名#pppp/tttt`) gets the same decision with a 开发 note for its
    /// level (2.10, O-34).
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
        let node_id = self.nmk_node_target(index, node)?;
        let about = self
            .nmk_requirement(index, &node_id)
            .filter(|node| {
                !matches!(
                    node.kind,
                    WorkflowAgentTargetKind::Workspace | WorkflowAgentTargetKind::Intent
                )
            })
            .cloned()
            .ok_or("report names a node (step, task, project or repository), not an N")?;
        let target = self.nmk_owner(index, &about);
        let note = match about.kind {
            WorkflowAgentTargetKind::Task => Some(TASK_STEP_NOTE),
            WorkflowAgentTargetKind::Step => None,
            _ => Some(ABOVE_TASK_NOTE),
        };
        let mut text = format!("关于 {}（{}）：{}", about.path, about.spec_id, text.trim());
        if let Some(note) = note {
            text.push('\n');
            text.push_str(note);
        }
        let (id, created) = self.slots[index]
            .data
            .nmk
            .report(actor, change_id, &node_id, &target, &text)?;
        if !created {
            return Ok(json!({"decision_id":id, "source_n":target, "duplicate":true}));
        }
        let running = self.nmk_host_running(index, &target);
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Report,
            json!({"agent": actor, "change": change_id, "node": node_id, "n": target, "decision": id,
                "running": running, "text": text}),
        );
        let mut reply = self.notify_nmk_decision(index, actor, &id);
        reply["running"] = json!(running);
        Ok(reply)
    }
}
