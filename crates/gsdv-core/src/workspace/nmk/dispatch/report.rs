//! `gsdv nmk report`: M found a defect in another step while working on a change. The
//! defect goes to that step's N as a decision; the change that found it does not carry the
//! fix. The N's answer (a fix change or why not) returns to M.
use super::*;
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_journal::{self, NmkEvent};
use serde_json::json;

impl<D: Default> WorkspaceRuntime<D> {
    /// Record and deliver a report, e.g. m1 `report c86 lpsjl1 'EPERM …'` -> d20 for the N of
    /// step lpsjl1, online now or in its first digest once opened.
    pub(in crate::workspace::nmk) fn nmk_report(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        step: &str,
        text: &str,
    ) -> Reply {
        if !self.slots[index].data.nmk.managers.contains_key(actor) {
            return Err("only a manager may report a defect to another step".into());
        }
        let target = self.nmk_step_target(index, step)?;
        let (id, created) = self.slots[index]
            .data
            .nmk
            .report(actor, change_id, &target, text)?;
        if !created {
            return Ok(json!({"decision_id":id, "source_n":target, "duplicate":true}));
        }
        let running = self.nmk_host_running(index, &target);
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Report,
            json!({"agent": actor, "change": change_id, "step": target, "decision": id,
                "running": running, "text": text}),
        );
        let mut reply = self.notify_nmk_decision(index, actor, &id);
        reply["running"] = json!(running);
        Ok(reply)
    }

    /// Resolve a step by its own ID or its N's ID, e.g. "lpsjl1" -> "n-…-qeyi-lpsjl1".
    /// Step IDs are unique only within a task, so a bare ID matching two steps is refused.
    fn nmk_step_target(&self, index: usize, step: &str) -> Result<String, String> {
        let suffix = format!("-{step}");
        let matches: Vec<&str> = self
            .nmk_requirements(index)
            .iter()
            .filter(|n| n.kind == WorkflowAgentTargetKind::Step)
            .filter(|n| n.id == step || n.id.ends_with(&suffix))
            .map(|n| n.id.as_str())
            .collect();
        match matches.as_slice() {
            [one] => Ok((*one).to_owned()),
            [] => Err(format!(
                "no step {step}: give the step's 6-character ID or its N's ID (repo, project and task Ns take no reports)"
            )),
            several => Err(format!(
                "step {step} exists in several tasks; use the N's ID: {}",
                several.join(", ")
            )),
        }
    }
}
