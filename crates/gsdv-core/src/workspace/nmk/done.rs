//! One `done` of an N, carried out draft by draft in the order its drafts run
//! ([`crate::nmk_draft::in_order`]): discards, spec writes (each waits until a workflow load
//! has it, so the plan an amend opens snapshots the new spec), plan changes, then messages and
//! verdicts, each with the semantics of its command. A draft that fails stops the run: it and
//! every later draft stay queued, and the N and the user are told which ran and which did not,
//! each draft that ran with what its command did ([`outcome`]).
mod outcome;

use super::draft::Action;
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
    /// A spec commit the loaded workflow does not have yet: plan snapshots are taken from the
    /// loaded spec heads (`nmk_spec_snapshot`), so nothing after it runs until a load has it.
    Load {
        /// The repository, workspace-relative, e.g. "svc/a".
        repo: PathBuf,
        /// The commit, e.g. "3f2a…".
        commit: String,
        /// A git check of the loaded head against the commit is running.
        checking: bool,
    },
}

/// How the loaded head of a repository stands to a spec commit a `done` made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadVerdict {
    /// The head is the commit or comes after it: the load has it.
    Has,
    /// The head is older (the load read the branch before the commit): wait for the next one.
    Older,
    /// The head is neither: the branch was rewritten after the commit.
    Rewritten,
}

impl LoadVerdict {
    /// The name the journal writes. Example: Older -> "older".
    fn name(self) -> &'static str {
        match self {
            Self::Has => "has",
            Self::Older => "older",
            Self::Rewritten => "rewritten",
        }
    }
}

/// The git check of a loaded head against a `done`'s spec commit finished.
pub struct DoneLoadChecked {
    /// Workspace of the N.
    workspace: PathBuf,
    /// The N whose `done` it is.
    actor: String,
    /// The spec commit.
    commit: String,
    /// The loaded head it was compared with.
    head: String,
    /// The outcome, or why git could not tell.
    verdict: Result<LoadVerdict, String>,
}

/// Where loaded head `head` of `repo` stands to `commit`: one git ancestry check each way.
/// Example: (repo, c2, c3 child of c2) -> Has; (repo, c2, c1 parent of c2) -> Older.
async fn load_verdict(repo: &Path, commit: &str, head: &str) -> Result<LoadVerdict, String> {
    let is_ancestor = |old: String, new: String| {
        let repo = repo.to_path_buf();
        async move {
            let args = ["merge-base", "--is-ancestor", old.as_str(), new.as_str()];
            match crate::nmk_git::git_exit(&repo, &args, &[]).await {
                Ok((true, _, _)) => Ok(true),
                // Exit 1 with nothing printed: not an ancestor.
                Ok((false, _, err)) if err.trim().is_empty() => Ok(false),
                Ok((false, _, err)) => Err(err.trim().to_owned()),
                Err(error) => Err(format!("{error:#}")),
            }
        }
    };
    if is_ancestor(commit.to_owned(), head.to_owned()).await? {
        return Ok(LoadVerdict::Has);
    }
    if is_ancestor(head.to_owned(), commit.to_owned()).await? {
        return Ok(LoadVerdict::Older);
    }
    Ok(LoadVerdict::Rewritten)
}

/// One `done` being carried out for an N.
pub struct DoneRun {
    /// Drafts still to run, in run order, with the headline the user saw at the Enter.
    queue: VecDeque<(u64, String)>,
    /// One line per finished item in run order, e.g. "已发出 改规格 Echo：… → 3f2a1b0c".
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
    /// Finished now, with what its command did when that says more than its headline.
    Now(Result<Option<String>, String>),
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
                Ran::Now(Ok(outcome)) => self.nmk_done_ran(index, actor, id, &label, outcome),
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
    /// Example: Amend c4 -> Now(Ok(None)); request -> Now(Ok(Some("d40"))); Spec -> the commit
    /// starts in the background -> Later.
    fn nmk_run_draft(&mut self, index: usize, actor: &str, id: u64, action: Action) -> Ran {
        if let Err(error) = action.validate(&self.slots[index].data.nmk, actor) {
            return Ran::Now(Err(error));
        }
        let ignore = |reply: crate::nmk_socket::Reply| reply.map(|_| None);
        Ran::Now(match action {
            Action::Review {
                change,
                round,
                feedback,
            } => self
                .resolve_nmk_review(index, actor, &change, round, feedback.as_deref())
                .map(|_| None),
            Action::Amend { change, text, .. } => {
                ignore(self.nmk_amend(index, actor, &change, &text))
            }
            Action::Answer { decision, text } => self
                .answer_nmk_decision(index, actor, &decision, &text)
                .map(|()| None),
            Action::Request { node, text } => self
                .nmk_request(index, actor, &node, &text)
                .map(|reply| outcome::request(&reply)),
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
                .map(|starts| Some(self.nmk_step_starts_line(index, &starts))),
            Action::Discard { target } => ignore(self.nmk_discard(index, actor, &target)),
            Action::Depend { decision, waits } => {
                ignore(self.nmk_depend_decision(index, actor, &decision, &waits))
            }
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
            Action::Submit { kind, text } => self
                .nmk_submit(index, actor, kind, &text, true)
                .map(|reply| outcome::submit(&reply)),
            Action::Spec {
                target,
                edit,
                created,
            } => {
                // The node gets the ID its draft took; later drafts still queued may name nodes
                // this one's predecessors created (loaded by now) or their own.
                let planned = crate::nmk_draft::planned(
                    &self.slots[index].data.nmk,
                    actor,
                    self.nmk_requirements(index),
                );
                let job = match self.nmk_spec_draft_job(
                    index,
                    actor,
                    &target,
                    &edit,
                    created.as_ref(),
                    &planned,
                ) {
                    Ok(job) => job,
                    Err(error) => return Ran::Now(Err(error)),
                };
                // Journaled like the command (`cmd`, `spec`, `spec_untick` rows); the N owns
                // what it creates.
                let draft = Action::Spec {
                    target,
                    edit,
                    created,
                };
                let command = json!({"op": "done", "draft": draft});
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

    /// What `start-steps` did, one line naming each step by its title and a step at work by
    /// its open change. Example: "启动 3 个 step：已排队 Lima、Mike；已有变更 Alpha（c10）".
    fn nmk_step_starts_line(&self, index: usize, starts: &crate::nmk_canvas::StepStarts) -> String {
        outcome::start_steps(
            starts,
            |id| {
                self.nmk_requirement(index, id)
                    .map_or_else(|| id.to_owned(), |node| node.label.clone())
            },
            |id| self.nmk_open_development(index, id).map(str::to_owned),
        )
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
    /// opened now; after a spec commit the run goes on only once the loaded workflow has it
    /// ([`Self::nmk_done_check_load`]). A failure stops it. Example: spec edit committed 3f2a,
    /// loaded head older -> waits; "old text not found" -> the run stops at it.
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
        // What the command did, and the spec commit the later drafts wait for.
        let ran = result.and_then(|value| match action {
            Some(Action::Submit { kind, text }) => self
                .nmk_submit(index, &actor, kind, &text, true)
                .map(|reply| (outcome::submit(&reply), None)),
            _ => Ok((
                outcome::spec(&value),
                value["commit"].as_str().map(|commit| {
                    let repo = value["repo_rel"].as_str().unwrap_or_default();
                    (PathBuf::from(repo), commit.to_owned())
                }),
            )),
        });
        match ran {
            Ok((outcome, written)) => {
                self.nmk_done_ran(index, &actor, draft, &label, outcome);
                match written {
                    Some((repo, commit)) => {
                        if let Some(run) = self
                            .nmk_view_mut(&workspace)
                            .and_then(|view| view.done_runs.get_mut(&actor))
                        {
                            run.waiting = Some(Waiting::Load {
                                repo,
                                commit,
                                checking: false,
                            });
                        }
                        self.nmk_done_check_load(index, &actor);
                    }
                    None => self.nmk_done_next(index, &actor),
                }
            }
            Err(error) => self.nmk_done_failed(index, &actor, &label, &error),
        }
    }

    /// Does the loaded workflow have the spec commit `actor`'s run waits for? The repository's
    /// loaded spec head decides, never a count of loads: the commit itself or a later one -> go
    /// on; no spec checkout for that repository (no plan snapshot is taken from it) -> go on;
    /// an older head (a load that read the branch before the commit; the commit's own refresh
    /// is queued behind it) -> wait for the next install; a head that is neither, or a load
    /// without that repository -> stop the run there with the reason. Heads that differ are
    /// compared by git in the background ([`DoneLoadChecked`]).
    /// Example: commit 3f2a, loaded head 3f2a -> the amend runs; loaded head 1b0c (its parent)
    /// -> waits.
    fn nmk_done_check_load(&mut self, index: usize, actor: &str) {
        let path = self.slots[index].data.path.clone();
        let Some(view) = self.nmk_view_mut(&path) else {
            return;
        };
        let facts = (view.facts.repos.clone(), view.facts.spec_heads.clone());
        let Some(run) = view.done_runs.get_mut(actor) else {
            return;
        };
        let Some(Waiting::Load {
            repo,
            commit,
            checking,
        }) = &mut run.waiting
        else {
            return;
        };
        if *checking {
            return;
        }
        let (repos, heads) = facts;
        let (repo, commit) = (repo.clone(), commit.clone());
        let head = heads.get(&repo).cloned();
        let row = |verdict: &str, head: Option<&str>| json!({"agent": actor, "commit": commit, "repo": repo, "loaded": head, "verdict": verdict});
        if repos.by_rel(&repo).is_none() {
            crate::nmk_journal::record(
                &path,
                crate::nmk_journal::NmkEvent::DoneLoad,
                row("missing", None),
            );
            run.waiting = None;
            let reason = format!(
                "规格已提交 {}，但工作流加载结果里没有仓库 {}：后面的项没有执行，加载恢复后再输入 done",
                &commit[..commit.len().min(8)],
                repo.display()
            );
            return self.nmk_done_failed(index, actor, "等待规格加载", &reason);
        }
        let Some(head) = head.filter(|head| *head != commit) else {
            // The load has the commit, or this repository has no spec checkout.
            crate::nmk_journal::record(
                &path,
                crate::nmk_journal::NmkEvent::DoneLoad,
                row("has", heads.get(&repo).map(String::as_str)),
            );
            run.waiting = None;
            return self.nmk_done_next(index, actor);
        };
        *checking = true;
        let tx = self.app_event_tx.clone();
        let absolute = self.nmk_repo_path(index, &repo);
        let actor = actor.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            let verdict = load_verdict(&absolute, &commit, &head).await;
            (tx)(RuntimeEvent::DoneLoadChecked(Box::new(DoneLoadChecked {
                workspace: path,
                actor,
                commit,
                head,
                verdict,
            })));
        });
    }

    /// The git check of a loaded head finished: the load has the commit -> the run goes on;
    /// older -> it waits for the next install (or checks again when one came meanwhile); the
    /// branch was rewritten, or git could not tell -> the run stops there with the reason.
    /// Example: head c3 after commit c2 -> Has -> the amend runs.
    pub(super) fn nmk_done_load_checked(&mut self, checked: DoneLoadChecked) {
        let DoneLoadChecked {
            workspace,
            actor,
            commit,
            head,
            verdict,
        } = checked;
        let Some(index) = self.slot_index_by_path(&workspace) else {
            return;
        };
        let Some(view) = self.nmk_view_mut(&workspace) else {
            return;
        };
        let current = view.facts.spec_heads.clone();
        let Some(run) = view.done_runs.get_mut(&actor) else {
            return;
        };
        let Some(Waiting::Load {
            repo,
            commit: waited,
            checking,
        }) = &mut run.waiting
        else {
            return;
        };
        if *waited != commit {
            return;
        }
        *checking = false;
        let repo = repo.clone();
        let name = verdict.as_ref().map_or("error", |verdict| verdict.name());
        crate::nmk_journal::record(
            &workspace,
            crate::nmk_journal::NmkEvent::DoneLoad,
            json!({"agent": actor, "commit": commit, "repo": repo, "loaded": head, "verdict": name}),
        );
        match verdict {
            Ok(LoadVerdict::Has) => {
                run.waiting = None;
                self.nmk_done_next(index, &actor);
            }
            // A newer load came while git looked: judge that one.
            Ok(LoadVerdict::Older) if current.get(&repo) != Some(&head) => {
                self.nmk_done_check_load(index, &actor);
            }
            Ok(LoadVerdict::Older) => {}
            Ok(LoadVerdict::Rewritten) => {
                run.waiting = None;
                let reason = format!(
                    "规格已提交 {}，但加载到的 {} 规格分支头 {} 不含它（提交之后分支被改写）：后面的项没有执行，确认规格后再输入 done",
                    &commit[..commit.len().min(8)],
                    repo.display(),
                    &head[..head.len().min(8)]
                );
                self.nmk_done_failed(index, &actor, "等待规格加载", &reason);
            }
            Err(error) => {
                run.waiting = None;
                let reason = format!("无法判断加载到的规格是否含提交 {commit}：{error}");
                self.nmk_done_failed(index, &actor, "等待规格加载", &reason);
            }
        }
    }

    /// A workflow load was installed: every run waiting for its spec commit judges it.
    /// Example: n-e's spec commit 3f2a is in the new load -> its amend runs now.
    pub(super) fn nmk_done_loaded(&mut self, path: &Path) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let waiting: Vec<String> = self
            .nmk_view(path)
            .map(|view| {
                view.done_runs
                    .iter()
                    .filter(|(_, run)| matches!(run.waiting, Some(Waiting::Load { .. })))
                    .map(|(actor, _)| actor.clone())
                    .collect()
            })
            .unwrap_or_default();
        for actor in waiting {
            self.nmk_done_check_load(index, &actor);
        }
    }

    /// Draft `id` ran: it leaves the queue and the receipt says so, with what its command did.
    /// Example: amend c4 -> "已发出 修订 c4：…"; request -> "已发出 请求 flow 修改：… → d40".
    fn nmk_done_ran(
        &mut self,
        index: usize,
        actor: &str,
        id: u64,
        label: &str,
        outcome: Option<String>,
    ) {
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
            run.results.push(match outcome {
                Some(outcome) => format!("已发出 {label} → {outcome}"),
                None => format!("已发出 {label}"),
            });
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
    /// Example: "[NMK done] 已发出 改规格 Echo：… → 3f2a1b0c。已发出 修订 c3：…。已发出 回答 d1（…）：…".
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
