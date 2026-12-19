//! Start steps from the workflow tree: the user asks the steps' N (their intent's, else the
//! workspace N) to submit them; that N reads the spec and submits.
use super::*;
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_canvas::StepStarts;
use crate::nmk_journal::{self, NmkEvent};
use serde_json::json;

impl WorkspaceRuntime {
    /// The unchecked steps of a task, e.g. task A -> its two open steps; not a task -> Err.
    fn nmk_unfinished_steps(&self, index: usize, task: &str) -> Result<Vec<String>, String> {
        let rows = self.nmk_requirements(index);
        if !rows
            .iter()
            .any(|row| row.id == task && row.kind == WorkflowAgentTargetKind::Task)
        {
            return Err("Select a Task to manage its Steps".into());
        }
        Ok(rows
            .iter()
            .filter(|row| {
                row.parent.as_deref() == Some(task)
                    && row.kind == WorkflowAgentTargetKind::Step
                    && !row.completed
            })
            .map(|row| row.id.clone())
            .collect())
    }

    /// The step's development change that is still open (not accepted, or accepted and still
    /// landing): the work a new start of that step would duplicate.
    /// Example: Charlie with c1 in review -> Some("c1"); a step never submitted -> None.
    pub(in crate::workspace::nmk) fn nmk_open_development(
        &self,
        index: usize,
        step: &str,
    ) -> Option<&str> {
        let state = &self.slots[index].data.nmk;
        state
            .changes
            .iter()
            .find(|(change_id, change)| {
                change.target() == step
                    && change.kind == NmkTaskKind::Development
                    && (change.open() || state.landing(change_id))
            })
            .map(|(change_id, _)| change_id.as_str())
    }

    /// The user starts steps from the tree (one step, or a task's unfinished ones): each N that
    /// owns some of them gets one note listing them and is started for the user; a step that
    /// already develops is skipped. Example: task t1 with a1 (c1 open) and a2 -> {queued: [a2],
    /// active: [a1]}, n-i-export reads "[开工] 用户从树上开始了：a2 …".
    pub(in crate::workspace::nmk) fn nmk_start_steps(
        &mut self,
        index: usize,
        id: &str,
    ) -> Result<StepStarts, String> {
        if *self.workspace_store_paused.borrow() {
            return Err(crate::nmk_native_delivery::STORAGE_PAUSED.into());
        }
        if self.slots[index].data.nmk.environment_pause.is_some() {
            return Err("NMK is paused pending workspace environment confirmation".into());
        }
        let node = self
            .nmk_requirement(index, id)
            .ok_or("Select a Step or Task to start")?;
        let steps = match node.kind {
            WorkflowAgentTargetKind::Step => vec![id.to_owned()],
            WorkflowAgentTargetKind::Task => self.nmk_unfinished_steps(index, id)?,
            _ => return Err("Select a Step or Task to start".into()),
        };
        let mut result = StepStarts::default();
        let mut by_owner: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for step in steps {
            if self.nmk_open_development(index, &step).is_some() {
                result.active.push(step);
                continue;
            }
            let Some(node) = self.nmk_requirement(index, &step) else {
                continue;
            };
            let owner = self.nmk_owner(index, node);
            by_owner
                .entry(owner)
                .or_default()
                .push(format!("{}（{}）", node.label, node.spec_id));
            result.queued.push(step);
        }
        let at = crate::file_sink::now_ms();
        for (owner, steps) in by_owner {
            nmk_journal::record(
                &self.slots[index].data.path,
                NmkEvent::StartSteps,
                json!({"n": owner, "steps": steps}),
            );
            self.nmk_notify(index, &owner, None, MailEntry::start_steps(&steps, at));
            if let Err(error) = self.start_nmk_node(index, &owner) {
                result.failed.insert(owner, error);
            }
        }
        Ok(result)
    }
}
