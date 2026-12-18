//! `gsdv nmk amend CHANGE --invalidates CASE… TEXT`: an amend says the user's words voided the
//! work done for named cases, so it starts a new plan. gsdv refuses one without
//! `--invalidates` and checks each named case against the step as the current plan reads it
//! (its spec snapshot, else the spec branch), off the drain; other document edits need no
//! amend (a standing fact goes through `fact`, which reaches the Ks at once).
use super::*;
use crate::nmk_journal::NmkEvent;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_socket::{Command, Reply, Request};
use serde_json::json;

/// Refusal of an amend that names no case.
const NEEDS_CASE: &str = "amend 需要 --invalidates \"<case 标题>\"（可重复）：只有用户的话改变了某条 case 的预期结果、已做的工作作废时才 amend。补充说明、措辞、改文档的其他地方不用 amend：K 在下次派工读到新文档；测试机、账号、临时配置、授权用 `gsdv nmk fact`（立即送到 K）";

/// An amend whose named cases are read off the drain.
pub struct AmendJob {
    /// Workspace of the change.
    workspace: PathBuf,
    /// The source N, e.g. "n-…-s1aaaa".
    actor: String,
    /// Its capability, checked again when the read is back.
    token: String,
    /// The change, e.g. "c3".
    change_id: String,
    /// The N's text.
    text: String,
    /// Case titles or IDs as the N wrote them, e.g. ["实测 导出 case"].
    invalidates: Vec<String>,
    /// Where the step is read: (repository directory, `commit:document`), None when the change
    /// is not on a step (smoke or research above one): nothing to check then.
    read: Option<(PathBuf, String, String)>,
    /// Plan the cases are read for, e.g. 0.
    plan: u64,
}

/// The read finished: the case titles found, or why the amend is refused.
pub struct AmendChecked {
    /// The amend.
    job: AmendJob,
    /// Case titles in step order for each name, or the refusal.
    outcome: Result<Vec<String>, String>,
    /// The caller waiting for the reply.
    reply: tokio::sync::oneshot::Sender<Reply>,
}

/// The cases of `step` in `spec` (`commit:document`) of `repo` that `names` name, by title;
/// refused naming what is there when one is not found.
/// Example: (["实测 导出 case"]) on a step with it -> Ok(["实测 导出 case"]); (["导出"]) ->
/// Err("c3 plan 0 没有 case「导出」；它的 case：实测 导出 case").
async fn named_cases(
    repo: &Path,
    spec: &str,
    step: &str,
    names: &[String],
    change: &str,
    plan: u64,
) -> Result<Vec<String>, String> {
    let raw = crate::nmk_git::git_raw(repo, &["show", spec], &[])
        .await
        .map_err(|error| format!("{error:#}"))?;
    let text = String::from_utf8_lossy(&raw);
    // Titles also when a heading has no ID yet; IDs and full names where the section has them.
    let titles = crate::nmk_spec::case_titles(&text, step).map_err(|error| format!("{error:#}"))?;
    let cases = crate::nmk_spec::cases(&text, step).unwrap_or_default();
    let mut found = Vec::new();
    for name in names {
        let bare = name
            .trim()
            .rsplit_once(" {#")
            .map_or(name.trim(), |(title, _)| title.trim());
        let title = crate::nmk_spec::find_case(&cases, name)
            .map(|case| case.title.clone())
            .or_else(|| titles.iter().find(|title| *title == bare).cloned());
        match title {
            Some(title) => found.push(title),
            None => {
                return Err(format!(
                    "{change} plan {plan} 没有 case「{name}」；它的 case：{}",
                    titles.join("；")
                ));
            }
        }
    }
    found.dedup();
    Ok(found)
}

impl WorkspaceRuntime {
    /// Take an `amend` off the command path: refuse it now (no case named, not the change's N,
    /// paused), or read its cases in the background and answer from [`Self::nmk_amend_checked`].
    /// Example: amend c3 TEXT without --invalidates -> Err(NEEDS_CASE) at once.
    pub(super) fn nmk_amend_request(
        &mut self,
        request: Request,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        let Command::Amend {
            change_id,
            text,
            invalidates,
        } = &request.command
        else {
            return;
        };
        let command = serde_json::to_value(&request.command).unwrap_or_default();
        let job = self.nmk_amend_job(&request, change_id, text, invalidates);
        match job {
            Ok(job) => self.nmk_check_amend(job, reply),
            Err(error) => {
                let result: Reply = Err(error);
                crate::nmk_journal::record(
                    &request.workspace,
                    NmkEvent::Cmd,
                    json!({"agent": request.agent_id, "command": command, "ok": false,
                        "error": result.as_ref().err()}),
                );
                let _ = reply.send(result);
            }
        }
    }

    /// The checks an amend passes before its cases are read, and where they are read.
    fn nmk_amend_job(
        &self,
        request: &Request,
        change_id: &str,
        text: &str,
        invalidates: &[String],
    ) -> Result<AmendJob, String> {
        let actor = request.agent_id.as_str();
        let index = self.nmk_validate_caller(&request.workspace, actor, &request.token)?;
        if actor == crate::nmk_model::WORKSPACE_N {
            return Err(crate::nmk_model::WORKSPACE_N_NO_NODE.into());
        }
        if *self.workspace_store_paused.borrow() {
            return Err(crate::nmk_native_delivery::STORAGE_PAUSED.into());
        }
        if self.slots[index].data.nmk.environment_pause.is_some() {
            return Err("NMK is paused pending workspace environment confirmation".into());
        }
        if invalidates.iter().all(|case| case.trim().is_empty()) {
            return Err(NEEDS_CASE.into());
        }
        let change = self.slots[index]
            .data
            .nmk
            .changes
            .get(change_id)
            .ok_or("Unknown change")?;
        if change.source_n != actor {
            return Err("Only the originating requirement may amend this change".into());
        }
        let plan = change.plan_round();
        let read = self
            .nmk_requirement(index, change.target())
            .filter(|node| node.kind == data::WorkflowAgentTargetKind::Step)
            .map(|node| {
                let step = node.id.rsplit('-').next().unwrap_or(&node.id).to_owned();
                let spec = match change.plan_specs.get(&plan) {
                    Some(snapshot) => (
                        self.nmk_repo_path(index, &snapshot.repo),
                        format!("{}:{}", snapshot.commit, snapshot.document.display()),
                    ),
                    None => {
                        let branch = self.nmk_spec_branch(index, &node.repo)?;
                        (
                            self.nmk_repo_path(index, &node.repo),
                            format!("refs/heads/{branch}:{}", node.repo_document.display()),
                        )
                    }
                };
                Ok::<_, String>((spec.0, spec.1, step))
            })
            .transpose()?;
        Ok(AmendJob {
            workspace: request.workspace.clone(),
            actor: actor.to_owned(),
            token: request.token.clone(),
            change_id: change_id.to_owned(),
            text: text.to_owned(),
            invalidates: invalidates.to_vec(),
            read,
            plan,
        })
    }

    /// Read the named cases without blocking the drain.
    fn nmk_check_amend(&self, job: AmendJob, reply: tokio::sync::oneshot::Sender<Reply>) {
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let outcome = match &job.read {
                Some((repo, spec, step)) => {
                    named_cases(repo, spec, step, &job.invalidates, &job.change_id, job.plan).await
                }
                None => Ok(job.invalidates.clone()),
            };
            (tx)(RuntimeEvent::AmendChecked(Box::new(AmendChecked {
                job,
                outcome,
                reply,
            })));
        });
    }

    /// The cases were read: amend now while the N is still the live caller, journal and answer.
    pub(super) fn nmk_amend_checked(&mut self, checked: AmendChecked) {
        let AmendChecked {
            job,
            outcome,
            reply,
        } = checked;
        let result = outcome.and_then(|cases| {
            let index = self.nmk_validate_caller(&job.workspace, &job.actor, &job.token)?;
            self.nmk_amend(index, &job.actor, &job.change_id, &job.text, &cases)
        });
        crate::nmk_journal::record(
            &job.workspace,
            NmkEvent::Cmd,
            json!({"agent": job.actor, "command": {"op": "amend", "change_id": job.change_id,
                "text": job.text, "invalidates": job.invalidates},
                "ok": result.is_ok(), "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
        );
        let _ = reply.send(result);
    }

    /// Record an amend that voids the work for `cases` and wake M once, e.g. c4 plan 0 -> plan
    /// 1; M reads 「作废：实测 导出 case」 above the N's text.
    pub(super) fn nmk_amend(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        text: &str,
        cases: &[String],
    ) -> Reply {
        let document = self
            .nmk_requirements(index)
            .iter()
            .find(|n| n.id == actor)
            .ok_or("Only the originating requirement may amend this change")?
            .document
            .display()
            .to_string();
        let text = format!("作废：{}\n{}", cases.join("；"), text.trim());
        let state = &mut self.slots[index].data.nmk;
        let amended = state.amend_change(actor, change_id, &text)?;
        let change = &state.changes[change_id];
        let plan = change.plan_round();
        let manager = change.manager.clone();
        let workers: Vec<String> = change.workers.iter().cloned().collect();
        // A change held for its intent has no M yet: the amend goes with its submit on release.
        if amended && manager.is_empty() {
            self.mark_nmk_topology_dirty(index);
        } else if amended {
            self.mark_nmk_topology_dirty(index);
            // Old-plan work is retired: Ks move on to their next queued work (this change's
            // unfinished work stays on its branch and comes back with the redispatch), and a
            // superseded review leaves the trial worktree.
            for worker in workers {
                self.nmk_advance_queue(index, &worker);
            }
            self.nmk_run_merge(index);
            self.nmk_notify(
                index,
                &manager,
                None,
                MailEntry::new(
                    Some((change_id, plan)),
                    format!("amend {change_id} plan {plan} from {actor}; document={document}\n{text}\nOlder-plan work for these cases is void; dispatch it again with --plan {plan} (gsdv gives it to the K holding its branch)."),
                ),
            );
        }
        Ok(json!({"change_id":change_id, "plan":plan, "amended":amended, "invalidates": cases}))
    }
}
