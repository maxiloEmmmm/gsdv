//! K's `result` on its change's branch: the ledger is checked in the drain, the branch in the
//! background (committed, only its own commits, no force-added ignored files, merges into the
//! trunk, no requirement document changed), and only then is the result recorded and the K
//! answered. A refusal leaves the ledger untouched, so the K fixes what it says and runs
//! `result` again.
//!
//! A result names every case of its step with how it was verified
//! ([`crate::nmk_verify`]); the background part also keeps each `--on` case's evidence. Its
//! `--cmd` cases run after the reply (verify.rs); without any, the delivery is recorded at once.
use super::cmd::{Later, Out, refuse};
use super::*;
use crate::nmk_block::{BlockedAction, Blocks};
use crate::nmk_branch::{self, Checked};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::Ledger;
use crate::nmk_verify::{
    NmkCaseClaim, NmkCaseProof, NmkVerified, NmkVerifyRun, NmkVerifyState, Purpose,
};
use serde_json::json;
use std::collections::BTreeMap;

/// What a result needs checked in the background, e.g. c12's step cases.
#[derive(Debug, Clone)]
struct CaseCheck {
    /// The step's cases on its spec branch (never the candidate); one without an ID, written by
    /// hand since the snapshot, gets it here, so the refusal can name it.
    source: super::case_ids::StepCases,
    /// Stable leaf step ID, e.g. "marjie".
    step: String,
    /// The K's claims as written, e.g. [("55b0", Cmd(…))].
    claims: Vec<(String, NmkCaseClaim)>,
    /// Where this result's evidence is kept, e.g. `<store>/evidence/c12/r1f2e`.
    evidence: PathBuf,
    /// The `## 测试环境` lines that hold for the step, e.g. ["- 测试机：lab2"].
    env: Vec<String>,
    /// Cases an earlier delivery of the change verified on a machine, e.g. {"rt03": "lab1"}.
    on_before: BTreeMap<String, String>,
}

/// The ledger part of a `result`, before the git check, e.g. k3 c84 plan 0 on nmk/main/c84.
struct ResultBegin {
    /// The K label, e.g. "k3".
    k: String,
    /// Change.
    change_id: String,
    /// Result text.
    text: String,
    /// Plan it answers.
    plan: u64,
    /// The change's branch.
    branch: String,
    /// The change's worktree.
    tree: PathBuf,
    /// Trunk branch, e.g. "main".
    trunk: String,
    /// Other in-flight branches of the change's repository, e.g. [("c85", "nmk/main/c85")].
    others: Vec<(String, String)>,
    /// Its cases and machines.
    cases: CaseCheck,
}

/// A `result` after the git check of its branch, back in the drain.
pub struct ResultCheck {
    /// Workspace of the change.
    pub(super) path: PathBuf,
    /// The K label.
    k: String,
    /// Change, e.g. "c84".
    change_id: String,
    /// Result text.
    text: String,
    /// Plan the result answers.
    plan: u64,
    /// The change's branch, e.g. "nmk/main/c84".
    branch: String,
    /// The reply of the K's command.
    later: Later,
    /// What the branch check found, or why the result was refused before it.
    outcome: Result<Checked, String>,
    /// Its proofs by case, or why a case was refused.
    proofs: Result<BTreeMap<String, NmkCaseProof>, String>,
}

/// The step ID of a node, e.g. "shop#p1/t1/marjie" -> "marjie".
fn step_of(node: &str) -> &str {
    node.rsplit('/').next().unwrap_or(node)
}

/// Why `change` takes no `result` now, checked before and after the branch check: its delivery
/// is settled, its work waits, or it has no worktree. Example: c34 held by `depend c7` ->
/// Err("c34 的工作在等 c7：…").
fn refuse_result(ledger: &Ledger, change_id: &str) -> Result<(), String> {
    ledger.refuse_settled(change_id)?;
    let blocks = &ledger.changes[change_id].blocks;
    if let Some(hold) = blocks.held(&BlockedAction::Work) {
        let waits: Vec<&str> = hold.waits_for.iter().map(|wait| wait.id()).collect();
        return Err(format!(
            "{change_id} 的工作在等 {}：都完成后 gsdv 通知你，再 result",
            waits.join("、")
        ));
    }
    if let Some(hold) = blocks.held(&BlockedAction::Worktree) {
        return Err(format!(
            "{change_id} 的工作被挡住：{}。修好后再跑 `worktree {change_id}`",
            hold.reason
        ));
    }
    Ok(())
}

/// Why M reads the diff of a delivery before it merges, or None: only tests (or other
/// non-product paths) changed, a case was declared with `--on` or `--note`, or the step has no
/// cases at all, so nothing was verified.
/// Example: (["tests/e2e/a.sh"], {}) -> Some("改动全在测试路径（tests/e2e/a.sh）").
fn review_reason(files: &[String], cases: &BTreeMap<String, NmkCaseProof>) -> Option<String> {
    let mut why = Vec::new();
    if cases.is_empty() {
        why.push("这个 step 没有写 case，没有验证过".to_owned());
    }
    if crate::nmk_test_paths::test_only(files) {
        why.push(format!("改动全在测试路径（{}）", nmk_branch::sample(files)));
    }
    let on: Vec<String> = cases
        .iter()
        .filter_map(|(id, proof)| match proof {
            NmkCaseProof::On { machine, evidence } => {
                Some(format!("{id}（{machine}，证据 {}）", evidence.join(" ")))
            }
            _ => None,
        })
        .collect();
    if !on.is_empty() {
        why.push(format!("有 --on 的 case：{}", on.join("、")));
    }
    let notes: Vec<&str> = cases
        .iter()
        .filter(|(_, proof)| matches!(proof, NmkCaseProof::Note(_)))
        .map(|(id, _)| id.as_str())
        .collect();
    if !notes.is_empty() {
        why.push(format!("有 --note 的 case：{}", notes.join("、")));
    }
    (!why.is_empty()).then(|| why.join("；"))
}

/// Read the step's committed cases on the spec branch and match the K's claims to them; a
/// `--note` for a machine case is refused ([`crate::nmk_note_guard`]).
/// Example: step marjie with cases {55b0, fe85}, claims [55b0 cmd, fe85 on] -> resolved by ID.
async fn read_claims(check: &CaseCheck) -> Result<Vec<(String, NmkCaseClaim)>, String> {
    let document = check
        .source
        .number()
        .await
        .map_err(|error| format!("cannot read the step's cases: {error}"))?;
    let cases = crate::nmk_spec::cases(&document.text, &check.step)
        .map_err(|error| format!("cannot read the step's cases: {error:#}"))?;
    let resolved = crate::nmk_verify::resolve(&cases, &check.step, check.claims.clone())?;
    let lines: Vec<&str> = check.env.iter().map(String::as_str).collect();
    let machines = crate::nmk_note_guard::machines(&lines);
    for (id, claim) in &resolved {
        if !matches!(claim, NmkCaseClaim::Note(_)) {
            continue;
        }
        let Some(case) = cases.iter().find(|case| case.id == *id) else {
            continue;
        };
        if crate::nmk_spec::is_joint_case(&case.title) {
            return Err(format!(
                "case {id} 是联合验收，不能用 --note：要真的装到一起跑过，用 --on 机器 --evidence 文件，或 --cmd"
            ));
        }
        let text = format!("{}\n{}", case.title, case.body);
        let before = check.on_before.get(&case.id).map(String::as_str);
        if let Some(refusal) = crate::nmk_note_guard::refusal(&case.id, &text, &machines, before) {
            return Err(refusal);
        }
    }
    Ok(resolved)
}

/// Turn resolved claims into proofs: `--on` cases keep their evidence, `--cmd` and `--note`
/// cases are recorded as they are. Example: [55b0 cmd, fe85 on lab1] -> {55b0: Cmd, fe85: On}.
async fn prove(
    check: &CaseCheck,
    claims: Vec<(String, NmkCaseClaim)>,
) -> Result<BTreeMap<String, NmkCaseProof>, String> {
    let mut proofs = BTreeMap::new();
    for (case, claim) in claims {
        let proof = match claim {
            NmkCaseClaim::Cmd(command) => NmkCaseProof::Cmd(command),
            NmkCaseClaim::Note(text) => NmkCaseProof::Note(text),
            NmkCaseClaim::On { machine, evidence } => {
                let kept = crate::nmk_verify::keep_evidence(&check.evidence.join(&case), &evidence)
                    .await
                    .map_err(|error| format!("case {case}：{error}"))?;
                NmkCaseProof::On {
                    machine,
                    evidence: kept,
                }
            }
        };
        proofs.insert(case, proof);
    }
    Ok(proofs)
}

impl WorkspaceRuntime {
    /// K `k` of M `m` delivers `change_id`: refused at once when the ledger says no, else
    /// checked in the background (the reply waits). Example: k13 `result c34 "done" --case a1
    /// --cmd "make t"` -> gate queued.
    pub(super) fn nmk_result(
        &mut self,
        index: usize,
        k: &str,
        change_id: &str,
        text: &str,
        claims: Vec<(String, NmkCaseClaim)>,
        later: &mut Option<Later>,
    ) -> Result<Out, Out> {
        if let Some(waits) = self.nmk_hold_joint(index, change_id) {
            return Err(refuse(waits));
        }
        let begin = self
            .nmk_result_begin(index, k, change_id, text, claims)
            .map_err(refuse)?;
        let Some(later) = later.take() else {
            return Err(refuse("this reply cannot wait"));
        };
        let path = self.slots[index].data.path.clone();
        let sink = self.nmk_line_sink();
        crate::task::spawn_on(&self.background_runtime, async move {
            let claims = read_claims(&begin.cases).await;
            let outcome = match &claims {
                Ok(_) => nmk_branch::check_result(
                    &begin.tree,
                    &begin.branch,
                    &begin.trunk,
                    &begin.others,
                )
                .await
                .map_err(|error| format!("{error:#}")),
                Err(refusal) => Err(refusal.clone()),
            };
            let proofs = match (claims, &outcome) {
                (Ok(claims), Ok(Checked::Ready(..))) => prove(&begin.cases, claims).await,
                (Err(refusal), _) => Err(refusal),
                // The branch is refused for its own reason: nothing to prove.
                (Ok(_), _) => Ok(BTreeMap::new()),
            };
            sink(line::LineDone::Result(Box::new(ResultCheck {
                path,
                k: begin.k,
                change_id: begin.change_id,
                text: begin.text,
                plan: begin.plan,
                branch: begin.branch,
                later,
                outcome,
                proofs,
            })));
        });
        // The reply was taken; this value is not sent.
        Ok(Out {
            text: String::new(),
            json: json!({}),
        })
    }

    /// The ledger checks of a `result` and what its branch check needs.
    /// Example: k13 on c34 held by `depend c7` -> Err("c34 的工作在等 c7：…").
    fn nmk_result_begin(
        &self,
        index: usize,
        k: &str,
        change_id: &str,
        text: &str,
        claims: Vec<(String, NmkCaseClaim)>,
    ) -> Result<ResultBegin, String> {
        if text.trim().is_empty() {
            return Err("result needs a text".into());
        }
        let ledger = self.nmk_ledger(index)?;
        refuse_result(ledger, change_id)?;
        let change = &ledger.changes[change_id];
        let tree = ledger
            .worktrees
            .get(change_id)
            .ok_or_else(|| {
                format!("{change_id} 还没有 worktree：先 `worktree {change_id}`，在那里提交")
            })?
            .path
            .clone();
        let trunk = change
            .base
            .as_ref()
            .map(|base| base.branch.clone())
            .ok_or_else(|| format!("{change_id} 还没有目标分支：先 `worktree {change_id}`"))?;
        let repo = self.nmk_change_repo(index, change);
        // The branch may not carry commits of another in-flight change of its repository.
        let others = ledger
            .changes
            .iter()
            .filter(|(id, other)| {
                id.as_str() != change_id
                    && (other.is_open() || ledger.landing(id))
                    && self.nmk_change_repo(index, other) == repo
            })
            .map(|(id, other)| (id.clone(), other.branch.clone()))
            .collect();
        let cases = self.nmk_case_check(index, change_id, claims)?;
        Ok(ResultBegin {
            k: k.to_owned(),
            change_id: change_id.to_owned(),
            text: text.to_owned(),
            plan: change.plan_round(),
            branch: change.branch.clone(),
            tree,
            trunk,
            others,
            cases,
        })
    }

    /// Where a result's cases are read and its evidence kept.
    /// Example: c12 in svc -> cases from gsdv-spec/ps/p/t.md on main, evidence under c12/r….
    fn nmk_case_check(
        &self,
        index: usize,
        change_id: &str,
        claims: Vec<(String, NmkCaseClaim)>,
    ) -> Result<CaseCheck, String> {
        let workspace = &self.slots[index].data;
        let ledger = self.nmk_ledger(index)?;
        let change = ledger.changes.get(change_id).ok_or("unknown change")?;
        let node = self
            .nmk_spec_node(index, &change.node)
            .ok_or_else(|| format!("could not find the step {} in the documents", change.node))?;
        let evidence = crate::nmk_worktree::workspace_dir(&workspace.path)
            .ok_or("NMK store directory is unavailable")?
            .join("evidence")
            .join(change_id)
            .join(format!("r{:016x}", rand::random::<u64>()));
        let on_before = change
            .delivery
            .iter()
            .flat_map(|delivery| delivery.verified.cases.iter())
            .filter_map(|(case, proof)| match proof {
                NmkCaseProof::On { machine, .. } => Some((case.clone(), machine.clone())),
                _ => None,
            })
            .collect();
        Ok(CaseCheck {
            source: super::case_ids::StepCases::new(
                self.nmk_spec_document(index, node)?,
                &change.node,
            ),
            step: step_of(&change.node).to_owned(),
            claims,
            evidence,
            env: self.nmk_env_lines(index, &change.node),
            on_before,
        })
    }

    /// Finish a `result` after its checks: record it (the ledger is checked again, it may have
    /// moved meanwhile), queue its `--cmd` run, or refuse with what to fix; answer the K.
    /// Example: k3's branch clean and merging -> queued for the trial worktree.
    pub(super) fn nmk_result_checked(&mut self, check: ResultCheck) {
        let ResultCheck {
            path,
            k,
            change_id,
            text,
            plan,
            branch,
            later,
            outcome,
            proofs,
        } = check;
        let handled = match self.slot_index_by_path(&path) {
            None => Err(refuse("workspace closed before completion")),
            Some(index) => self
                .nmk_result_record(index, &k, &change_id, &text, plan, &branch, proofs, outcome)
                .map_err(refuse),
        };
        self.nmk_finish(later, handled);
    }

    /// The drain half of [`Self::nmk_result_checked`]; a refused case refuses the result
    /// before the branch outcome counts.
    #[allow(clippy::too_many_arguments)]
    fn nmk_result_record(
        &mut self,
        index: usize,
        k: &str,
        change_id: &str,
        text: &str,
        plan: u64,
        branch: &str,
        proofs: Result<BTreeMap<String, NmkCaseProof>, String>,
        outcome: Result<Checked, String>,
    ) -> Result<Out, String> {
        let path = self.slots[index].data.path.clone();
        let journal = |outcome: &str, files: usize| {
            nmk_journal::record(
                &path,
                NmkEvent::Merge,
                json!({"agent": k, "change": change_id, "plan": plan, "branch": branch,
                    "outcome": outcome, "files": files}),
            );
        };
        let checked = match outcome {
            Ok(checked) => checked,
            Err(error) if proofs.is_err() => return Err(error),
            Err(error) => return Err(format!("gsdv could not check {branch}: {error}")),
        };
        let (head, files) = match checked {
            Checked::Refused(reason) => {
                journal("refused", 0);
                return Err(reason);
            }
            Checked::Conflict(markers) => {
                journal("conflict", markers.len());
                let trunk = self
                    .nmk_ledger(index)?
                    .changes
                    .get(change_id)
                    .and_then(|change| change.base.as_ref())
                    .map(|base| base.branch.clone())
                    .unwrap_or_default();
                let documents = nmk_branch::spec_conflict_note(&trunk, &markers);
                return Err(format!(
                    "{branch} conflicts with the trunk {trunk}: gsdv merged {trunk} into your worktree and left conflict markers in {}. Resolve them, commit the merge, then run result again.{documents}",
                    nmk_branch::sample(&markers)
                ));
            }
            Checked::Ready(head, files) => (head, files),
        };
        let cases = proofs?;
        // A part may have been taken up again meanwhile.
        if let Some(waits) = self.nmk_hold_joint(index, change_id) {
            return Err(waits);
        }
        let ledger = self.nmk_ledger(index)?;
        refuse_result(ledger, change_id)?;
        let change = &ledger.changes[change_id];
        if change.plan_round() != plan {
            return Err(format!(
                "{change_id} moved on while your result was checked; read `inbox` and deliver again"
            ));
        }
        if ledger.change_k(change_id) != Some(k) {
            return Err(format!(
                "{change_id} is no longer declared to you; ask your M"
            ));
        }
        // The same commit delivered the same way again, its run queued or its delivery in play.
        // Anything else is a newer version: it takes the place of the one before.
        let known = change
            .verify
            .as_ref()
            .map(|run| (&run.head, &run.text, &run.verified))
            .or_else(|| {
                let now = change.current()?;
                Some((&now.head, &now.text, &now.verified))
            });
        if known.is_some_and(|(at, said, verified)| {
            *at == head && said == text && verified.repeats(&cases)
        }) {
            return Ok(Out {
                text: format!("{change_id} 的这份 result 已经记下，结束本轮。"),
                json: json!({"change": change_id, "duplicate": true}),
            });
        }
        let review = review_reason(&files, &cases);
        let joint = Some(ledger.joint_landings(&change.node));
        let run = NmkVerifyRun {
            purpose: Purpose::Gate,
            plan,
            head,
            text: text.to_owned(),
            empty: files.is_empty(),
            verified: NmkVerified {
                tree: None,
                cases,
                review,
                joint,
            },
            state: NmkVerifyState::Queued,
            attempt: 0,
            errors: 0,
        };
        if !run.verified.commands().is_empty() {
            // The run is in the ledger before it starts; the result is recorded once it passes.
            self.nmk_verify_queue(index, change_id, run);
            return Ok(Out {
                text: format!(
                    "gsdv 正在跑 {change_id} 的 --cmd；没通过会作为信挂在 {change_id} 上。结束本轮。"
                ),
                json: json!({"change": change_id, "branch": branch, "verify": "running"}),
            });
        }
        let recorded = if run.empty { "empty" } else { "queued" };
        let review = run.verified.review.clone();
        self.nmk_delivery_verified(index, change_id, run);
        self.nmk_run_merge(index);
        Ok(Out {
            text: format!("{change_id} 已交付（{} 个文件）。结束本轮。", files.len()),
            json: json!({"change": change_id, "branch": branch, "files": files.len(),
                    "recorded": recorded, "review": review}),
        })
    }
}
