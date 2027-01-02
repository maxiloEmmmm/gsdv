//! K's `result` on its change's branch: the ledger is checked in the drain, the branch in the
//! background (its K has no test machine any more, committed, only its own commits, no force-added ignored files, merges into the
//! trunk, no requirement document changed), and only then is the result recorded and the K
//! answered. A refusal leaves the ledger untouched, so the K fixes what it says and runs
//! `result` again.
//!
//! A result names every case of its step with how it was verified
//! ([`crate::nmk_verify`]); the background part also keeps each `--ui` case's evidence. Its
//! tests run after the reply (verify.rs), except those an agent ran on exactly this code already
//! ([`crate::nmk_verify::ran`]); with none left, the delivery is recorded at once.
use super::cmd::{Later, Out, refuse};
use super::*;
use crate::nmk_block::{BlockedAction, Blocks};
use crate::nmk_branch::{self, Checked};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::Ledger;
use crate::nmk_verify::{
    NmkCaseClaim, NmkCaseProof, NmkVerified, NmkVerifyRun, NmkVerifyState, Purpose, Ran,
};
use crate::verify::leases::Leases;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// What a result needs checked in the background, e.g. c12's step cases.
#[derive(Debug, Clone)]
struct CaseCheck {
    /// The step's cases on its spec branch (never the candidate); one without an ID, written by
    /// hand since the snapshot, gets it here, so the refusal can name it.
    source: super::case_ids::StepCases,
    /// Stable leaf step ID, e.g. "marjie".
    step: String,
    /// The K's claims as written, e.g. [("55b0", Run {…})].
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
    proofs: Result<Proofs, String>,
}

/// The proofs of a result, e.g. {55b0: Run, passed on 4be1…}.
#[derive(Default)]
struct Proofs {
    /// By case.
    cases: BTreeMap<String, NmkCaseProof>,
    /// The delivered code as a tree when tests among them ran on it already.
    tree: Option<String>,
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
    // The delivery would not know what comes of them.
    if let Some(job) = ledger.jobs_of(change_id).find(|job| job.tests().is_some()) {
        let id = &job.id;
        return Err(format!(
            "{id}（{}）还没结束：等它的 [测试结束] 来信再 result；不要它了就先 `gsdv verify --as kNN return {id}`",
            job.tests()
                .map(|tests| tests.tests.join("、"))
                .unwrap_or_default()
        ));
    }
    Ok(())
}

/// What the M should mind when it reads the code of a delivery, or None: only tests (or other
/// non-product paths) changed, or the step has no cases at all, so nothing was verified.
/// Example: (["tests/e2e/a.sh"], {a1: …}) -> Some("改动全在测试路径（tests/e2e/a.sh）").
fn review_reason(files: &[String], cases: &BTreeMap<String, NmkCaseProof>) -> Option<String> {
    let mut why = Vec::new();
    if cases.is_empty() {
        why.push("这个 step 没有写 case，没有验证过".to_owned());
    }
    if crate::nmk_test_paths::test_only(files) {
        why.push(format!("改动全在测试路径（{}）", nmk_branch::sample(files)));
    }
    (!why.is_empty()).then(|| why.join("；"))
}

/// Read the step's committed cases on the spec branch and match the K's claims to them; a
/// `--note` for a machine case is refused ([`crate::nmk_note_guard`]).
/// Example: step marjie with cases {55b0, fe85}, claims [55b0 run, fe85 ui] -> resolved by ID.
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
                "case {id} 是联合验收，不能用 --note：要真的装到一起跑过，用 --run 测试 [--machine 机器]，UI 用例用 --ui"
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

/// Turn resolved claims into proofs: `--ui` cases keep their evidence, the others are recorded as
/// they are. Example: [55b0 run, fe85 ui] -> {55b0: Run without a result, fe85: Ui}.
async fn prove(
    check: &CaseCheck,
    claims: Vec<(String, NmkCaseClaim)>,
) -> Result<BTreeMap<String, NmkCaseProof>, String> {
    let mut proofs = BTreeMap::new();
    for (case, claim) in claims {
        let proof = match claim {
            NmkCaseClaim::Run { test, machine } => NmkCaseProof::Run(Ran {
                test,
                machine,
                result: None,
            }),
            NmkCaseClaim::Note(text) => NmkCaseProof::Note(text),
            NmkCaseClaim::Ui { text, evidence } if evidence.is_empty() => NmkCaseProof::Ui {
                text,
                evidence: Vec::new(),
            },
            NmkCaseClaim::Ui { text, evidence } => {
                let evidence =
                    crate::nmk_verify::keep_evidence(&check.evidence.join(&case), &evidence)
                        .await
                        .map_err(|error| format!("case {case}：{error}"))?;
                NmkCaseProof::Ui { text, evidence }
            }
        };
        proofs.insert(case, proof);
    }
    Ok(proofs)
}

/// Give back every machine `holder` took itself with the lease commands. A lease service that does not
/// answer holds no delivery up. Example: ws/m1/k13 holds lab1 -> released; holds none -> Ok.
async fn give_back(events: &EventSink, workspace: &Path, holder: &str) -> Result<(), String> {
    let Ok(leases) = Leases::of(events, workspace).await else {
        return Ok(());
    };
    let Ok(machines) = leases.machines().await else {
        return Ok(());
    };
    for (machine, taken) in &machines {
        if taken.held.iter().any(|(who, _)| who == holder) {
            leases.release(machine, holder).await?;
        }
    }
    Ok(())
}

impl WorkspaceRuntime {
    /// K `k` of M `m` delivers `change_id`: refused at once when the ledger says no, else
    /// checked in the background (the reply waits). Example: k13 `result c34 "done" --case a1
    /// --run tasks` -> gate queued.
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
        let events = self.app_event_tx.clone();
        let m = self.nmk_ledger(index).map_err(refuse)?.changes[change_id]
            .m
            .clone();
        // It works on the machines itself no more.
        let borrowed: Vec<String> = self
            .nmk_ledger(index)
            .map_err(refuse)?
            .jobs_of(change_id)
            .map(|job| job.id.clone())
            .collect();
        for id in borrowed {
            self.nmk_queue_withdraw(index, &id);
        }
        // As `gsdv lease --as kNN` names it.
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let holder = format!("{name}/{m}/{k}");
        crate::task::spawn_on(&self.background_runtime, async move {
            // The next one on the machine would wait for a K that is gone.
            let claims = match give_back(&events, &path, &holder).await {
                Ok(()) => read_claims(&begin.cases).await,
                Err(why) => Err(format!("你（{holder}）还占着测试机，gsdv 也还不掉：{why}")),
            };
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
                (Ok(claims), Ok(Checked::Ready(head, _))) => {
                    match prove(&begin.cases, claims).await {
                        Ok(mut cases) => {
                            let ran = crate::nmk_verify::ran::take_over(
                                &path,
                                &begin.tree,
                                head,
                                &mut cases,
                            );
                            let tree = ran.await;
                            Ok(Proofs { cases, tree })
                        }
                        Err(refusal) => Err(refusal),
                    }
                }
                (Err(refusal), _) => Err(refusal),
                // The branch is refused for its own reason: nothing to prove.
                (Ok(_), _) => Ok(Proofs::default()),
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
                NmkCaseProof::Run(ran) => Some((case.clone(), ran.machine.clone()?)),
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
    /// moved meanwhile), queue the run of its tests, or refuse with what to fix; answer the K.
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
        proofs: Result<Proofs, String>,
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
        let Proofs { cases, tree } = proofs?;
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
                tree,
                shown: None,
                asked: Vec::new(),
                cases,
                review,
                joint,
            },
            state: NmkVerifyState::Queued,
            attempt: 0,
            errors: 0,
        };
        let runs = run.verified.runs();
        let run_before = run.verified.tree.is_some();
        if !runs.is_empty() {
            // The run is in the ledger before it starts; the result is recorded once it passes.
            self.nmk_verify_queue(index, change_id, run);
            let machines: BTreeSet<&str> = runs
                .iter()
                .filter_map(|case| case.machine.as_deref())
                .collect();
            let taken = if run_before {
                "其余的用你在这份代码上跑过的结果。"
            } else {
                ""
            };
            let held = if machines.is_empty() {
                String::new()
            } else {
                let names = machines.into_iter().collect::<Vec<_>>().join("、");
                format!("{names} 由 gsdv 排队、占用、归还。")
            };
            return Ok(Out {
                text: format!(
                    "gsdv 正在跑 {change_id} 的 {} 条测试；{taken}没通过会作为信挂在 {change_id} 上，所有结果一次给全。{held}结束本轮。",
                    runs.len()
                ),
                json: json!({"change": change_id, "branch": branch, "verify": "running"}),
            });
        }
        let recorded = if run.empty { "empty" } else { "queued" };
        let review = run.verified.review.clone();
        self.nmk_delivery_verified(index, change_id, run);
        self.nmk_run_merge(index);
        Ok(Out {
            text: format!(
                "{change_id} 已交付（{} 个文件）。{}结束本轮。",
                files.len(),
                if run_before {
                    "测试用你在这份代码上跑过的结果，gsdv 不再跑。"
                } else {
                    ""
                }
            ),
            json: json!({"change": change_id, "branch": branch, "files": files.len(),
                    "recorded": recorded, "review": review}),
        })
    }
}
