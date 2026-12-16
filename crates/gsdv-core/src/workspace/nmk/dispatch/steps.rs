//! Start a Task's Steps from chat or the workflow tree and deliver the user's development request.
use super::*;
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_canvas::{StepStarts, StepStops};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_model::{
    GRANT_BY_USER, NmkAgentAction, NmkGrantOutcome, NmkGrantResult, NmkGrantRevoke, NmkSubmitGrant,
};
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
        let developing = skip_active_change && self.nmk_open_development(index, id).is_some();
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
                change.source_n == step
                    && change.kind == NmkTaskKind::Development
                    && (!change.accepted() || state.landing(change_id))
            })
            .map(|(change_id, _)| change_id.as_str())
    }

    /// Use up `step`'s submit permission once its development change `change` exists (O-46);
    /// the N that granted it hears the change number ([`Self::nmk_report_grant`]).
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
        let submitted = NmkGrantOutcome::Submitted {
            change: change.to_owned(),
        };
        self.nmk_report_grant(
            index,
            step,
            &grant.by,
            submitted,
            crate::file_sink::now_ms(),
        );
    }

    /// Results go back to whoever started the work: what became of `step`'s permission is owed
    /// to the N that granted it (a task N's `start-steps`, also `--parts`; the user's own grants
    /// from the tree report to nobody). The ledger keeps it until it reached that N: a running
    /// N reads it in its next digest, a stopped one in its startup backlog, and one with items
    /// awaiting the user becomes a prepare candidate for it (unread backlog).
    /// Example: Lima granted by n-…-t001 submitted c22 -> n-…-t001 gets "[已提交] Lima（…）已提交为
    /// c22（来自你的 start-steps）…"; granted by "user" -> nothing.
    fn nmk_report_grant(
        &mut self,
        index: usize,
        step: &str,
        by: &str,
        outcome: NmkGrantOutcome,
        at: u64,
    ) {
        if by == GRANT_BY_USER {
            return;
        }
        // A step that left the spec is named by its N ID.
        let (label, spec_id) = self
            .nmk_requirement(index, step)
            .map(|node| (node.label.clone(), node.spec_id.clone()))
            .unwrap_or_else(|| (step.to_owned(), String::new()));
        let result = NmkGrantResult {
            step: step.to_owned(),
            label,
            spec_id,
            outcome,
            at,
        };
        let entry = MailEntry::grant_result(&result);
        self.slots[index]
            .data
            .nmk
            .grant_results
            .entry(by.to_owned())
            .or_default()
            .push(result);
        self.mark_workspace_store_dirty();
        self.nmk_notify(index, by, Some(step), entry);
    }

    /// Drop the grant results owed to Ns whose node left the spec: they will never open.
    /// Example: task t001 deleted with "[已提交] Lima …" undelivered -> the result goes.
    pub(in crate::workspace::nmk) fn nmk_drop_stale_grant_results(&mut self, index: usize) {
        let stale = self.nmk_gone_nodes(index, self.slots[index].data.nmk.grant_results.keys());
        for granter in &stale {
            self.slots[index].data.nmk.grant_results.remove(granter);
        }
        if !stale.is_empty() {
            self.mark_workspace_store_dirty();
        }
    }

    /// Withdraw `step`'s submit permission without a submit (O-46, G7): the user stopped its N,
    /// or the step was ticked or removed. Its N hears about it (O-51): a running N now, a
    /// stopped one first thing when its session is resumed (the ledger keeps the withdrawal);
    /// so does the N that granted it, which waits for no change from that start any more.
    /// Example: Stop on n-…-3231bf -> revoked, journaled, "[提交授权已作废] …" on its next start.
    pub(in crate::workspace::nmk) fn nmk_revoke_submit_grant(
        &mut self,
        index: usize,
        step: &str,
        why: NmkGrantRevoke,
    ) {
        let at = crate::file_sink::now_ms();
        let Some(revoked) = self.slots[index]
            .data
            .nmk
            .revoke_submit_grant(step, why, at)
        else {
            return;
        };
        nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::SubmitGrantRevoked,
            json!({"step": step, "by": revoked.grant.by, "why": why.as_str()}),
        );
        self.mark_nmk_topology_dirty(index);
        // nmk_notify leaves a stopped N to its startup backlog, which carries the note.
        if why != NmkGrantRevoke::StepRemoved {
            self.nmk_notify(index, step, None, MailEntry::submit_revoked(step, &revoked));
        }
        let withdrawn = NmkGrantOutcome::Withdrawn { why };
        self.nmk_report_grant(index, step, &revoked.grant.by, withdrawn, at);
    }

    /// Start each unfinished Step independently, each with a submit permission granted `by` the
    /// task N or [`crate::nmk_model::GRANT_BY_USER`], e.g. a retry skips granted and existing
    /// development. `parts` (`start-steps --parts`, O-44) also starts the unfinished Steps of the
    /// task's References parts, each Step N submitting for itself.
    pub(in crate::workspace::nmk) fn nmk_start_task_steps(
        &mut self,
        index: usize,
        task: &str,
        by: &str,
        parts: bool,
    ) -> Result<StepStarts, String> {
        let mut result = StepStarts::default();
        let own = self.nmk_task_steps(index, task, false)?;
        for id in &own {
            match self.nmk_request_step(index, id, true, by) {
                Ok(true) => result.queued.push(id.clone()),
                Ok(false) => result.active.push(id.clone()),
                Err(error) => {
                    result.failed.insert(id.clone(), error);
                }
            }
        }
        if parts {
            result.parts = Some(self.nmk_start_part_steps(index, task, by, &own));
        }
        Ok(result)
    }

    /// Request development of the unfinished direct parts of `task` (O-44): a step part itself,
    /// the unfinished direct steps of a task part (G11=b); a project part or a node outside this
    /// workspace's projection is left to its own N, an unresolved entry fails with its reason.
    /// Steps of the task itself (`own`) and steps reached twice are requested once.
    /// Example: [1] beta#bs0001, [2] beta#pb01/tb01, [3] gamma#pg01 -> queued [bs0001, bs0002]
    /// (by their N IDs), skipped ["gamma#pg01"].
    fn nmk_start_part_steps(
        &mut self,
        index: usize,
        task: &str,
        by: &str,
        own: &[String],
    ) -> crate::nmk_canvas::PartStarts {
        use super::coord::Resolved;
        let mut starts = crate::nmk_canvas::PartStarts::default();
        let mut targets: Vec<String> = Vec::new();
        for row in self.nmk_parts(index, task) {
            if let Resolved::Unresolved(why) = &row.resolved {
                starts.failed.insert(row.target.clone(), why.clone());
                continue;
            }
            if row.done {
                continue;
            }
            let kind = row.n.as_deref().and_then(|n| {
                self.nmk_requirements(index)
                    .iter()
                    .find(|node| node.id == n)
                    .map(|node| node.kind)
            });
            let steps = match (kind, row.n) {
                (Some(WorkflowAgentTargetKind::Step), Some(n)) => vec![n],
                (Some(WorkflowAgentTargetKind::Task), Some(n)) => {
                    self.nmk_task_steps(index, &n, false).unwrap_or_default()
                }
                _ => {
                    starts.skipped.push(row.target);
                    continue;
                }
            };
            for step in steps {
                if !own.contains(&step) && !targets.contains(&step) {
                    targets.push(step);
                }
            }
        }
        for step in targets {
            match self.nmk_request_step(index, &step, true, by) {
                Ok(true) => starts.queued.push(step),
                Ok(false) => starts.active.push(step),
                Err(error) => {
                    starts.failed.insert(step, error);
                }
            }
        }
        starts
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
