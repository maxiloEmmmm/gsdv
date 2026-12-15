//! `gsdv nmk report`: M found a defect in another step, or a companion change another
//! repository needs, while working on a change. It goes to that node's N as a decision; the
//! change that found it does not carry the fix. The N's answer (a fix change, a new step, or
//! why not) returns to M.
use super::*;
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_journal::{self, NmkEvent};
use serde_json::json;

/// Appended to a report whose target is a task (2.10): the task N lists its steps.
const TASK_STEP_NOTE: &str =
    "开发：与用户确认后在本 task 下建 step（`spec add-step`），由新 step 的 N 提交。";
/// Appended to a report whose target is a repository or project: only a task lists steps
/// (its parent owns the list, O-34), so the N passes the work on instead of adding one.
const ABOVE_TASK_NOTE: &str = "开发：step 只能建在 task 下，由 task 的 N 建。与用户确认后：已有合适的 task 时 `gsdv nmk request` 它的 N 建 step；没有时 `gsdv nmk request n-ws` 写清要建什么、为什么，等工作区 N 答复。";

impl WorkspaceRuntime {
    /// Record and deliver a report, e.g. m1 `report c86 lpsjl1 'EPERM …'` -> d20 for the N of
    /// step lpsjl1, online now or in its first digest once opened. A target that is not a step
    /// (`仓库名`, a relative path such as `infra/orbit-deploy`, `仓库名#pppp/tttt`, a repo /
    /// project / task N) gets the same `report` decision with a 开发 note for its level: a task N
    /// adds the step, a repository / project N passes it to a task (2.10, O-34).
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
        let note = match self.nmk_requirement(index, &target).map(|n| n.kind) {
            Some(WorkflowAgentTargetKind::Task) => Some(TASK_STEP_NOTE),
            Some(WorkflowAgentTargetKind::Step) | None => None,
            Some(_) => Some(ABOVE_TASK_NOTE),
        };
        let text = match note {
            Some(note) => format!("{}\n{note}", text.trim()),
            None => text.trim().to_owned(),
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
