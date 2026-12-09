//! Start a Task's Steps from chat or the workflow tree and deliver the user's development request.
use super::*;
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_canvas::{StepStarts, StepStops};
use crate::nmk_model::NmkAgentAction;

impl<D: Default> WorkspaceRuntime<D> {
    /// Choose direct children by their Workflow checkbox, e.g. unchecked Steps of task A.
    fn nmk_task_steps(
        &self,
        index: usize,
        task: &str,
        completed: bool,
    ) -> Result<Vec<String>, String> {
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
                    && row.completed == completed
            })
            .map(|row| row.id.clone())
            .collect())
    }

    /// Request this Step's own development change, starting its N only when there is
    /// something to send. Example: a Step already developing -> Ok(false), no process starts.
    pub(in crate::workspace::nmk) fn nmk_request_step(
        &mut self,
        index: usize,
        id: &str,
        skip_active_change: bool,
    ) -> Result<bool, String> {
        let ws = &self.slots[index].data;
        if *self.workspace_store_paused.borrow() {
            return Err(crate::nmk_native_delivery::STORAGE_PAUSED.into());
        }
        if ws.nmk.environment_pause.is_some() {
            return Err("NMK is paused pending workspace environment confirmation".into());
        }
        if !self
            .nmk_requirements(index)
            .iter()
            .any(|row| row.id == id && row.kind == WorkflowAgentTargetKind::Step)
        {
            return Err("Select a Step to submit development".into());
        }
        let developing = skip_active_change
            && ws.nmk.changes.iter().any(|(change_id, change)| {
                change.source_n == id
                    && change.kind == NmkTaskKind::Development
                    && (!change.accepted() || ws.nmk.landing(change_id))
            });
        let entry = MailEntry::development_request();
        let requested = self.nmk_view(&ws.path).is_some_and(|view| {
            view.live
                .get(id)
                .is_some_and(|live| live.development_requested)
                || view
                    .mailboxes
                    .get(id)
                    .is_some_and(|mailbox| mailbox.contains(entry.hash))
        });
        if developing || requested {
            return Ok(false);
        }
        if !self.nmk_host_running(index, id) {
            self.nmk_agent_action(index, id, NmkAgentAction::Start)?;
        }
        self.nmk_notify(index, id, None, entry);
        Ok(true)
    }

    /// Start each unfinished Step independently, e.g. a retry skips queued and existing development.
    pub(in crate::workspace::nmk) fn nmk_start_task_steps(
        &mut self,
        index: usize,
        task: &str,
    ) -> Result<StepStarts, String> {
        let mut result = StepStarts::default();
        for id in self.nmk_task_steps(index, task, false)? {
            match self.nmk_request_step(index, &id, true) {
                Ok(true) => result.queued.push(id),
                Ok(false) => result.active.push(id),
                Err(error) => {
                    result.failed.insert(id, error);
                }
            }
        }
        Ok(result)
    }

    /// Stop the live Ns of checked Steps; one failure does not keep the others running.
    /// Example: three completed siblings, one fails -> two stopped, one listed with its error.
    pub(in crate::workspace::nmk) fn nmk_stop_done_steps(
        &mut self,
        index: usize,
        task: &str,
    ) -> Result<StepStops, String> {
        let mut result = StepStops::default();
        for id in self.nmk_task_steps(index, task, true)? {
            if self.nmk_host_running(index, &id) {
                match self.nmk_agent_action(index, &id, NmkAgentAction::Stop) {
                    Ok(()) => result.stopped += 1,
                    Err(error) => {
                        result.failed.insert(id, error);
                    }
                }
            }
        }
        Ok(result)
    }
}
