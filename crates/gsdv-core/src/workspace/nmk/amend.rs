//! `gsdv nmk amend C --invalidates CASE… TEXT` (the main dialogue or an N): the user's words
//! voided the work done for named cases, so the change starts a new plan. gsdv refuses one
//! without `--invalidates` and checks each named case against the step as the current plan
//! reads it (its last spec snapshot, else the spec branch), off the drain; a case heading without
//! an ID is found by its title. Other document edits need no amend: they reach the M as
//! document changes.
use super::cmd::{Caller, Handled, Later, Out, refuse};
use super::*;
use serde_json::json;

/// Refusal of an amend that names no case.
const NEEDS_CASE: &str = "amend 需要 --invalidates \"<case 标题>\"（可重复）：只有用户的话改变了某条 case 的预期结果、已做的工作作废时才 amend。补充说明、措辞、改文档的其他地方不用 amend：改文档，M 会收到文档变更；测试机、账号、约定用 `gsdv nmk fact`";

/// An amend whose named cases are read off the drain.
pub struct AmendJob {
    /// The caller, e.g. n1.
    caller: Caller,
    /// The change, e.g. "c3".
    change: String,
    /// The caller's text.
    text: String,
    /// Case titles or IDs as written, e.g. ["实测 导出 case"].
    invalidates: Vec<String>,
    /// Where the step is read: (repository directory, `commit:document`, step ID); None when
    /// the change is not on a step: nothing to check then.
    read: Option<(PathBuf, String, String)>,
    /// The plan the cases are read for, e.g. 0.
    plan: u64,
}

/// The read finished: the case titles found, or why the amend is refused.
pub struct AmendChecked {
    /// The amend.
    job: AmendJob,
    /// Case titles in step order for each name, or the refusal.
    outcome: Result<Vec<String>, String>,
    /// The caller waiting for the reply.
    later: Later,
}

/// The cases of `step` in `spec` (`commit:document`) of `repo` that `names` name, by title
/// (also a heading without an ID); refused naming what is there when one is not found.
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
    /// Take an `amend`: refuse it now (no case named, unknown or closed change, another NS),
    /// or read its cases off the drain and answer from [`Self::nmk_amend_checked`].
    /// Example: amend c3 TEXT without --invalidates -> refused at once.
    pub(super) fn nmk_amend(
        &mut self,
        caller: &Caller,
        change: &str,
        text: &str,
        invalidates: &[String],
        later: Later,
    ) {
        match self.nmk_amend_job(caller, change, text, invalidates) {
            Ok(job) => {
                let tx = self.app_event_tx.clone();
                crate::task::spawn_on(&self.background_runtime, async move {
                    let outcome = match &job.read {
                        Some((repo, spec, step)) => {
                            named_cases(repo, spec, step, &job.invalidates, &job.change, job.plan)
                                .await
                        }
                        None => Ok(job.invalidates.clone()),
                    };
                    (tx)(RuntimeEvent::Spec(
                        super::spec_event::SpecEvent::AmendChecked(Box::new(AmendChecked {
                            job,
                            outcome,
                            later,
                        })),
                    ));
                });
            }
            Err(error) => self.nmk_finish(later, Err(refuse(error))),
        }
    }

    /// The checks an amend passes before its cases are read, and where they are read.
    /// Example: c3 on step a1b2c3 at plan 0 without a snapshot -> read
    /// `refs/heads/main:gsdv-spec/…` of its repository.
    fn nmk_amend_job(
        &self,
        caller: &Caller,
        change: &str,
        text: &str,
        invalidates: &[String],
    ) -> Result<AmendJob, String> {
        if invalidates.iter().all(|case| case.trim().is_empty()) {
            return Err(NEEDS_CASE.into());
        }
        let ledger = self.nmk_ledger(caller.index)?;
        let found = ledger
            .changes
            .get(change)
            .ok_or_else(|| format!("no change {change}"))?;
        if found.ns != caller.ns {
            return Err(format!("{change} belongs to NS {}", found.ns));
        }
        let plan = found.plan_round();
        let read = self
            .nmk_spec_node(caller.index, &found.node)
            .filter(|node| node.kind == crate::data::WorkflowAgentTargetKind::Step)
            .map(|node| {
                let step = node.id.rsplit('-').next().unwrap_or(&node.id).to_owned();
                let (repo, spec) = match found.snapshot() {
                    Some(snapshot) => (
                        self.nmk_repo_path(caller.index, &snapshot.repo),
                        format!("{}:{}", snapshot.commit, snapshot.document.display()),
                    ),
                    None => {
                        let branch = self.nmk_spec_branch(caller.index, &node.repo)?;
                        (
                            self.nmk_repo_path(caller.index, &node.repo),
                            format!("refs/heads/{branch}:{}", node.repo_document.display()),
                        )
                    }
                };
                Ok::<_, String>((repo, spec, step))
            })
            .transpose()?;
        Ok(AmendJob {
            caller: caller.clone(),
            change: change.to_owned(),
            text: text.to_owned(),
            invalidates: invalidates.to_vec(),
            read,
            plan,
        })
    }

    /// The cases were read: give the step's cases their IDs, then record the amendment
    /// ([`Self::nmk_amend_record`]). Example: "没有 case「导出」" -> refused.
    pub(super) fn nmk_amend_checked(&mut self, checked: AmendChecked) {
        let AmendChecked {
            job,
            outcome,
            later,
        } = checked;
        let Some(index) = self.slot_index_by_path(later.path()) else {
            return self.nmk_finish(later, Err(refuse("the workspace is closed")));
        };
        let cases = match outcome {
            Ok(cases) => cases,
            Err(refusal) => return self.nmk_finish(later, Err(refuse(refusal))),
        };
        let mut caller = job.caller.clone();
        caller.index = index;
        let node = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.changes.get(&job.change))
            .map(|change| change.node.clone());
        let mut later = Some(later);
        // The reply is there to take: nothing to answer here.
        let _ = self.nmk_number_cases(
            &caller,
            node.into_iter().collect(),
            &mut later,
            Box::new(move |rt, caller, numbered, _| {
                rt.nmk_amend_record(caller.index, &job, &cases, numbered)
            }),
        );
    }

    /// Record an amendment (a new plan) and mail it on the change. A change already handed to a K
    /// gets the new plan's document snapshot at once: the K redoes the cases by it. What it
    /// delivered is void, so the lanes run: the trial worktree drops it.
    /// Example: c4 plan 0, "实测 导出" -> plan 1; m1 (and k13) read "amend c4 plan 1 …".
    fn nmk_amend_record(
        &mut self,
        index: usize,
        job: &AmendJob,
        cases: &[String],
        numbered: &super::case_ids::Numbered,
    ) -> Handled {
        let text = format!("作废：{}\n{}", cases.join("；"), job.text.trim());
        let at = crate::file_sink::now_ms();
        let ledger = self.nmk_ledger_mut(index).map_err(refuse)?;
        let (plan, seq) = ledger
            .amend_change(&job.change, &job.caller.agent, &text, at)
            .map_err(|error| refuse(error.to_string()))?;
        let record = &ledger.changes[&job.change];
        let (m, handed) = (record.m.clone(), !record.plan_specs.is_empty());
        if handed {
            self.nmk_record_plan_spec(index, &job.change, numbered);
        }
        self.nmk_run_merge(index);
        Ok(Out {
            text: format!(
                "{} 进入 plan {plan}，作废：{}；{m} 已收到信（挂在 {} 上，它的 K 也读得到）",
                job.change,
                cases.join("；"),
                job.change
            ),
            json: json!({"change": job.change, "plan": plan, "invalidates": cases,
                "m": m, "mail": seq}),
        })
    }
}
