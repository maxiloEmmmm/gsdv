//! Start a Task's Steps from chat or the workflow tree and deliver the user's development request.
use super::*;
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_model::NmkAgentAction;

/// Result of a Task-wide start, e.g. two new requests and one Step already developing.
#[derive(Default, serde::Serialize)]
pub(in crate::workspace::nmk) struct StepStarts {
    /// Steps whose N received a new request in its mailbox.
    queued: Vec<String>,
    /// Steps with an outstanding request or an existing development change.
    active: Vec<String>,
    /// Per-Step launch errors; other Steps can still proceed.
    failed: BTreeMap<String, String>,
}

impl StepStarts {
    /// Summarize a click, including any individual launch failure, e.g. a missing provider.
    pub(in crate::workspace::nmk) fn summary(&self, language: crate::data::AppLanguage) -> String {
        let mut text = format!(
            "{} {} · {} {}",
            crate::i18n::text(language, "Queued"),
            self.queued.len(),
            crate::i18n::text(language, "Already active"),
            self.active.len()
        );
        for (id, reason) in &self.failed {
            text.push_str(&format!("\n{id}: {reason}"));
        }
        text
    }
}

impl WorkspaceRuntime {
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

    /// Start or resume this Step's N and request its own development change, e.g. a closed Step gets one queued message.
    pub(in crate::workspace::nmk) fn nmk_request_step(
        &mut self,
        index: usize,
        id: &str,
        skip_active_change: bool,
    ) -> Result<bool, String> {
        let ws = &self.workspaces[index];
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
        if !self.nmk_host_running(index, id) {
            self.nmk_agent_action(index, id, NmkAgentAction::Start)?;
        }
        let entry = MailEntry::development_request();
        let view = &self.nmk_views[&self.workspaces[index].path];
        if developing
            || view
                .live
                .get(id)
                .is_some_and(|live| live.development_requested)
            || view
                .mailboxes
                .get(id)
                .is_some_and(|mailbox| mailbox.contains(entry.hash))
        {
            return Ok(false);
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

    /// Stop only live Ns of checked Steps, e.g. completed siblings stop while the Task N keeps its session.
    pub(in crate::workspace::nmk) fn nmk_stop_done_steps(
        &mut self,
        index: usize,
        task: &str,
    ) -> Result<usize, String> {
        let mut count = 0;
        for id in self.nmk_task_steps(index, task, true)? {
            if self.nmk_host_running(index, &id) {
                self.nmk_agent_action(index, &id, NmkAgentAction::Stop)?;
                count += 1;
            }
        }
        Ok(count)
    }
}
