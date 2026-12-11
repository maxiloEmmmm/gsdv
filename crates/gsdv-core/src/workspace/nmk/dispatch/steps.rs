//! Start a Task's Steps from chat or the workflow tree and deliver the user's development request.
use super::*;
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_canvas::{StepStarts, StepStops};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_model::{NmkAgentAction, NmkSubmitGrant};
use serde_json::json;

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

    /// Request this Step's own development change: record a one-time submit permission in the
    /// ledger (O-46), then start its N (the permission leads its startup backlog) or hand the
    /// running N the news. `by` is the grantor, the task N or [`crate::nmk_model::GRANT_BY_USER`]. A failed start
    /// keeps the permission. Example: a Step already developing or granted -> Ok(false), no
    /// process starts.
    pub(in crate::workspace::nmk) fn nmk_request_step(
        &mut self,
        index: usize,
        id: &str,
        skip_active_change: bool,
        by: &str,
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
        if developing || ws.nmk.submit_grant(id).is_some() {
            return Ok(false);
        }
        let path = ws.path.clone();
        let grant = NmkSubmitGrant {
            by: by.to_owned(),
            at: crate::file_sink::now_ms(),
        };
        self.slots[index]
            .data
            .nmk
            .grant_submit(id, &grant.by, grant.at);
        self.mark_nmk_topology_dirty(index);
        nmk_journal::record(&path, NmkEvent::SubmitGrant, json!({"step": id, "by": by}));
        if self.nmk_host_running(index, id) {
            self.nmk_notify(index, id, None, MailEntry::development_request(id, &grant));
        } else {
            self.nmk_agent_action(index, id, NmkAgentAction::Start)
                .map_err(|error| format!("已记授权；打开该 step N 即可提交：{error}"))?;
        }
        Ok(true)
    }

    /// Use up `step`'s submit permission once its development change `change` exists (O-46).
    /// Example: n-…-3231bf submitted c24 -> grant gone, `submit_grant_used` journaled.
    pub(in crate::workspace::nmk) fn nmk_use_submit_grant(
        &mut self,
        index: usize,
        step: &str,
        change: &str,
    ) {
        let Some(grant) = self.slots[index].data.nmk.take_submit_grant(step) else {
            return;
        };
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::SubmitGrantUsed,
            json!({"step": step, "change": change, "by": grant.by}),
        );
        self.mark_nmk_topology_dirty(index);
    }

    /// Withdraw `step`'s submit permission without a submit (O-46, G7): the user stopped its N,
    /// or the step was ticked or removed. Example: Stop on n-…-3231bf -> revoked, journaled.
    pub(in crate::workspace::nmk) fn nmk_revoke_submit_grant(
        &mut self,
        index: usize,
        step: &str,
        why: &str,
    ) {
        let Some(grant) = self.slots[index].data.nmk.revoke_submit_grant(step) else {
            return;
        };
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::SubmitGrantRevoked,
            json!({"step": step, "by": grant.by, "why": why}),
        );
        self.mark_nmk_topology_dirty(index);
    }

    /// Start each unfinished Step independently, each with a submit permission granted `by` the
    /// task N or [`crate::nmk_model::GRANT_BY_USER`], e.g. a retry skips granted and existing development.
    pub(in crate::workspace::nmk) fn nmk_start_task_steps(
        &mut self,
        index: usize,
        task: &str,
        by: &str,
    ) -> Result<StepStarts, String> {
        let mut result = StepStarts::default();
        for id in self.nmk_task_steps(index, task, false)? {
            match self.nmk_request_step(index, &id, true, by) {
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
