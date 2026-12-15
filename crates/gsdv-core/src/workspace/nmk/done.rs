//! One `done` of an N, carried out draft by draft in the order its drafts run
//! ([`crate::nmk_draft::in_order`]): discards, spec writes (each waits until a workflow load
//! has it, so the plan an amend opens snapshots the new spec), plan changes, then messages and
//! verdicts, each with the semantics of its command. A draft that fails stops the run: it and
//! every later draft stay queued, and the N and the user are told which ran and which did not.
use super::draft::Action;
use super::spec::SpecActor;
use super::*;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::NmkTaskKind;
use serde_json::json;

/// What a running `done` waits for before its next draft.
enum Waiting {
    /// A draft running in the background (a spec commit, a development submit's case check).
    Step {
        /// The draft's ID.
        id: u64,
        /// Its headline, taken before it ran.
        label: String,
    },
    /// A spec commit that the loaded workflow does not show yet.
    Load {
        /// The commit, e.g. "3f2a…".
        commit: String,
        /// Workflow loads installed since it committed.
        loads: u8,
    },
}

/// One `done` being carried out for an N.
pub struct DoneRun {
    /// Drafts still to run, in run order, with the headline the user saw at the Enter.
    queue: VecDeque<(u64, String)>,
    /// One line per finished item in run order, e.g. "已发出 改规格 Echo：…".
    results: Vec<String>,
    /// What the run waits for; None while it may go on.
    waiting: Option<Waiting>,
}

/// A background step of a `done` finished: (workspace, N, draft, outcome).
pub struct DoneStep {
    /// Workspace of the N.
    workspace: PathBuf,
    /// The N whose `done` it is.
    actor: String,
    /// The draft that ran.
    draft: u64,
    /// The spec command's reply, or the case check of a development submit (Ok(null)).
    result: Result<serde_json::Value, String>,
}

/// How running one draft went.
enum Ran {
    /// Finished now.
    Now(Result<(), String>),
    /// Runs in the background; a [`DoneStep`] follows.
    Later,
}

impl WorkspaceRuntime {
    /// Start the user's `done` for `actor`: `ids` are its drafts present at the Enter in run
    /// order; `results` already holds the continued holds.
    /// Example: [spec edit, amend c4, answer d3] -> the spec commit starts, the rest wait.
    pub(super) fn nmk_done_start(
        &mut self,
        index: usize,
        actor: &str,
        ids: Vec<u64>,
        results: Vec<String>,
    ) {
        let path = self.slots[index].data.path.clone();
        let state = &self.slots[index].data.nmk;
        let nodes = self.nmk_requirements(index);
        let queue = crate::nmk_replies::drafts_of(state, actor)
            .into_iter()
            .filter(|draft| ids.contains(&draft.id))
            .map(|draft| (draft.id, draft.headline(state, nodes)))
            .collect();
        let Some(view) = self.nmk_view_mut(&path) else {
            return;
        };
        view.done_runs.insert(
            actor.to_owned(),
            DoneRun {
                queue,
                results,
                waiting: None,
            },
        );
        self.nmk_done_next(index, actor);
    }

    /// Run `actor`'s next drafts until one runs in the background, one fails, or none is left.
    /// A draft gone since the Enter (replaced, discarded, no longer valid) is reported and
    /// passed over. Example: queue [amend c4, answer d3] -> both run now, then the run ends.
    fn nmk_done_next(&mut self, index: usize, actor: &str) {
        let path = self.slots[index].data.path.clone();
        loop {
            let Some(run) = self
                .nmk_view_mut(&path)
                .and_then(|view| view.done_runs.get_mut(actor))
            else {
                return;
            };
            if run.waiting.is_some() {
                return;
            }
            let Some((id, label)) = run.queue.pop_front() else {
                self.nmk_done_finish(index, actor);
                return;
            };
            let draft = self.slots[index]
                .data
                .nmk
                .drafts
                .get(actor)
                .and_then(|rows| rows.iter().find(|draft| draft.id == id))
                .cloned();
            let Some(draft) = draft else {
                if let Some(run) = self
                    .nmk_view_mut(&path)
                    .and_then(|view| view.done_runs.get_mut(actor))
                {
                    run.results.push(format!(
                        "跳过 {label}（已不在待发出：被替换、放弃或已失效）"
                    ));
                }
                continue;
            };
            match self.nmk_run_draft(index, actor, id, draft.action) {
                Ran::Now(Ok(())) => self.nmk_done_ran(index, actor, id, &label),
                Ran::Now(Err(error)) => {
                    self.nmk_done_failed(index, actor, &label, &error);
                    return;
                }
                Ran::Later => {
                    if let Some(run) = self
                        .nmk_view_mut(&path)
                        .and_then(|view| view.done_runs.get_mut(actor))
                    {
                        run.waiting = Some(Waiting::Step { id, label });
                    }
                    return;
                }
            }
        }
    }

    /// Run one draft with its command's semantics; the user's `done` is the authority a
    /// submit or start-steps otherwise needs from a user-started turn.
    /// Example: Amend c4 -> Now(Ok); Spec -> the commit starts in the background -> Later.
    fn nmk_run_draft(&mut self, index: usize, actor: &str, id: u64, action: Action) -> Ran {
        if let Err(error) = action.validate(&self.slots[index].data.nmk, actor) {
            return Ran::Now(Err(error));
        }
        let ignore = |reply: crate::nmk_socket::Reply| reply.map(|_| ());
        Ran::Now(match action {
            Action::Review {
                change,
                round,
                feedback,
            } => self
                .resolve_nmk_review(index, actor, &change, round, feedback.as_deref())
                .map(|_| ()),
            Action::Amend { change, text, .. } => {
                ignore(self.nmk_amend(index, actor, &change, &text))
            }
            Action::Answer { decision, text } => {
                self.answer_nmk_decision(index, actor, &decision, &text)
            }
            Action::Request { node, text } => ignore(self.nmk_request(index, actor, &node, &text)),
            Action::Notify { text, to } => {
                ignore(self.nmk_notify_descendants(index, actor, &text, &to))
            }
            Action::Handoff { node, text } => ignore(self.nmk_handoff(index, actor, &node, &text)),
            Action::HandoffWithdraw { node } => {
                ignore(self.nmk_handoff_withdraw(index, actor, &node))
            }
            Action::Withdraw { decision, reason } => {
                ignore(self.nmk_withdraw(index, actor, &decision, &reason))
            }
            Action::StartSteps { parts } => self
                .nmk_start_task_steps(index, actor, actor, parts)
                .map(|_| ()),
            Action::Discard { target } => ignore(self.nmk_discard(index, actor, &target)),
            Action::Submit {
                kind: NmkTaskKind::Development,
                ..
            } => {
                // The committed cases are read first, as for a submit from a user's turn.
                let checked = self.nmk_submit_source(index, actor, NmkTaskKind::Development);
                let found = checked.and_then(|node| {
                    let branch = self.nmk_spec_branch(index, &node.repo)?;
                    Ok((self.nmk_repo_path(index, &node.repo), branch, node))
                });
                let (repo, branch, node) = match found {
                    Ok(found) => found,
                    Err(error) => return Ran::Now(Err(error)),
                };
                let step = self.nmk_done_step(index, actor, id);
                crate::task::spawn_on(&self.background_runtime, async move {
                    let result = super::spec::check_cases(&repo, &branch, &node)
                        .await
                        .map(|()| serde_json::Value::Null)
                        .map_err(|error| format!("{error:#}"));
                    step(result);
                });
                return Ran::Later;
            }
            Action::Submit { kind, text } => {
                ignore(self.nmk_submit(index, actor, kind, &text, true))
            }
            Action::Spec { target, edit } => {
                let job =
                    match self.nmk_spec_job(index, SpecActor::Node(actor), &target, edit.clone()) {
                        Ok(job) => job,
                        Err(error) => return Ran::Now(Err(error)),
                    };
                // Journaled like the command (`cmd`, `spec`, `spec_untick` rows); the N owns
                // what it creates.
                let command = json!({"op": "done", "draft": Action::Spec { target, edit }});
                let journal = Some((
                    self.slots[index].data.path.clone(),
                    actor.to_owned(),
                    command,
                ));
                let (reply, replied) = tokio::sync::oneshot::channel();
                self.nmk_execute_spec(job, journal, reply);
                let step = self.nmk_done_step(index, actor, id);
                crate::task::spawn_on(&self.background_runtime, async move {
                    let result = replied
                        .await
                        .unwrap_or_else(|_| Err("the spec commit was dropped".to_owned()));
                    step(result);
                });
                return Ran::Later;
            }
        })
    }

    /// The sender a background step of `actor`'s `done` reports through.
    /// Example: the spec commit of draft 7 finished -> `DoneStep { draft: 7, … }` to the drain.
    fn nmk_done_step(
        &self,
        index: usize,
        actor: &str,
        id: u64,
    ) -> impl FnOnce(Result<serde_json::Value, String>) + Send + 'static {
        let tx = self.app_event_tx.clone();
        let workspace = self.slots[index].data.path.clone();
        let actor = actor.to_owned();
        move |result| {
            (tx)(RuntimeEvent::DoneStep(Box::new(DoneStep {
                workspace,
                actor,
                draft: id,
                result,
            })));
        }
    }

    /// A background step of a `done` finished: a development submit whose cases are there is
    /// opened now; a spec commit makes the run wait until a load shows it; then the run goes
    /// on. A failure stops it. Example: spec edit committed 3f2a, not loaded -> waits;
    /// "old text not found" -> the run stops at it.
    pub(super) fn nmk_done_stepped(&mut self, step: DoneStep) {
        let DoneStep {
            workspace,
            actor,
            draft,
            result,
        } = step;
        let Some(index) = self.slot_index_by_path(&workspace) else {
            return;
        };
        let Some(run) = self
            .nmk_view_mut(&workspace)
            .and_then(|view| view.done_runs.get_mut(&actor))
        else {
            return;
        };
        let label = match run.waiting.take() {
            Some(Waiting::Step { id, label }) if id == draft => label,
            other => {
                run.waiting = other;
                return;
            }
        };
        let action = self.slots[index]
            .data
            .nmk
            .drafts
            .get(&actor)
            .and_then(|rows| rows.iter().find(|row| row.id == draft))
            .map(|row| row.action.clone());
        let outcome = result.and_then(|value| match action {
            Some(Action::Submit { kind, text }) => self
                .nmk_submit(index, &actor, kind, &text, true)
                .map(|_| None),
            _ => Ok(value["commit"].as_str().map(str::to_owned)),
        });
        match outcome {
            Ok(commit) => {
                self.nmk_done_ran(index, &actor, draft, &label);
                let loaded = |view: &WorkspaceNodes, commit: &str| {
                    view.facts.spec_heads.values().any(|head| head == commit)
                };
                if let Some(commit) = commit
                    && let Some(view) = self.nmk_view_mut(&workspace)
                    && !loaded(view, &commit)
                    && let Some(run) = view.done_runs.get_mut(&actor)
                {
                    run.waiting = Some(Waiting::Load { commit, loads: 0 });
                    return;
                }
                self.nmk_done_next(index, &actor);
            }
            Err(error) => self.nmk_done_failed(index, &actor, &label, &error),
        }
    }

    /// A workflow load was installed: runs waiting for their spec commit go on once a load
    /// shows it, or after [`super::spec::SPEC_REPLY_LOADS`] loads (the second has read it).
    /// Example: n-e's spec commit 3f2a is in the new load -> its amend runs now.
    pub(super) fn nmk_done_loaded(&mut self, path: &Path) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        let heads = view.facts.spec_heads.clone();
        let mut ready = Vec::new();
        for (actor, run) in &mut view.done_runs {
            let Some(Waiting::Load { commit, loads }) = &mut run.waiting else {
                continue;
            };
            *loads += 1;
            if heads.values().any(|head| head == commit) || *loads >= super::spec::SPEC_REPLY_LOADS
            {
                run.waiting = None;
                ready.push(actor.clone());
            }
        }
        for actor in ready {
            self.nmk_done_next(index, &actor);
        }
    }

    /// Draft `id` ran: it leaves the queue and the receipt says so.
    /// Example: amend c4 -> "已发出 修订 c4：…".
    fn nmk_done_ran(&mut self, index: usize, actor: &str, id: u64, label: &str) {
        let state = &mut self.slots[index].data.nmk;
        if let Some(rows) = state.drafts.get_mut(actor) {
            rows.retain(|draft| draft.id != id);
            if rows.is_empty() {
                state.drafts.remove(actor);
            }
        }
        self.mark_nmk_topology_dirty(index);
        let path = self.slots[index].data.path.clone();
        if let Some(run) = self
            .nmk_view_mut(&path)
            .and_then(|view| view.done_runs.get_mut(actor))
        {
            run.results.push(format!("已发出 {label}"));
        }
    }

    /// A draft failed: the run stops there; it and the drafts after it stay queued.
    /// Example: spec edit whose old text changed -> "未执行 改规格 …（…）", the rest kept.
    fn nmk_done_failed(&mut self, index: usize, actor: &str, label: &str, error: &str) {
        let path = self.slots[index].data.path.clone();
        if let Some(run) = self
            .nmk_view_mut(&path)
            .and_then(|view| view.done_runs.get_mut(actor))
        {
            run.results.push(format!("未执行 {label}（{error}）"));
        }
        self.nmk_done_finish(index, actor);
    }

    /// End `actor`'s run: journal `done` with what ran and what is still queued, toast it and
    /// tell the N (`[NMK done] …`).
    /// Example: "[NMK done] 已发出 改规格 Echo：…。已发出 修订 c3：…。已发出 回答 d1（…）：…".
    fn nmk_done_finish(&mut self, index: usize, actor: &str) {
        let path = self.slots[index].data.path.clone();
        let Some(run) = self
            .nmk_view_mut(&path)
            .and_then(|view| view.done_runs.remove(actor))
        else {
            return;
        };
        // The drafts after a failed one, as the user saw them at the Enter.
        let rows = self.slots[index].data.nmk.drafts.get(actor);
        let kept: Vec<String> = run
            .queue
            .into_iter()
            .filter(|(id, _)| rows.is_some_and(|rows| rows.iter().any(|draft| draft.id == *id)))
            .map(|(_, label)| label)
            .collect();
        let mut lines = run.results;
        if !kept.is_empty() {
            lines.push(format!(
                "仍待发出（处理好上面那一项后再输入 done）：{}",
                kept.join("；")
            ));
        }
        crate::nmk_journal::record(
            &path,
            crate::nmk_journal::NmkEvent::Done,
            json!({"agent": actor, "items": lines, "kept": kept}),
        );
        self.mark_nmk_topology_dirty(index);
        // Visible right away, also while the N's turn still runs (O-35).
        let level = if kept.is_empty() {
            ToastLevel::Success
        } else {
            ToastLevel::Warning
        };
        self.push_toast(format!("done：{}", lines.join("；")), level);
        self.nmk_notify(
            index,
            actor,
            None,
            MailEntry::new(None, format!("[NMK done] {}", lines.join("。"))),
        );
    }
}
