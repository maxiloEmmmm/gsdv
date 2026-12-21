//! K's `result` on its change's branch: the ledger is checked in the drain, the branch in the
//! background (committed, only its own commits, no force-added ignored files, merges into the
//! trunk, no requirement document changed), and only then is the result recorded and the K
//! answered. A refusal leaves the ledger untouched, so the K fixes what it says and runs
//! `result` again.
//!
//! A development result names every case of its step with how it was verified
//! ([`crate::nmk_verify`]); the background part also keeps each `--on` case's evidence. Its
//! `--cmd` cases run after the reply (verify.rs); without any, the delivery is recorded at once.
use super::cmd::{Later, Out, refuse};
use super::*;
use crate::nmk_block::BlockedAction;
use crate::nmk_branch::{self, Checked};
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_ledger::Delivery;
use crate::nmk_model::NmkTaskKind;
use crate::nmk_verify::{
    NmkCaseClaim, NmkCaseProof, NmkVerified, NmkVerifyRun, NmkVerifyState, Purpose,
};
use serde_json::json;
use std::collections::BTreeMap;

/// What a development result needs checked in the background, e.g. c12's step cases.
#[derive(Debug, Clone)]
struct DevCheck {
    /// Repository of the change (absolute).
    repo: PathBuf,
    /// Spec branch the step's cases are read from (never the candidate), e.g. "main".
    spec_branch: String,
    /// Step document relative to the repository root, e.g. "gsdv-spec/ps/p/t.md".
    document: String,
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
    /// A development result's cases and machines; None for other kinds.
    dev: Option<DevCheck>,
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
    /// A development result's proofs by case (None for other kinds), or why a case was refused.
    proofs: Result<Option<BTreeMap<String, NmkCaseProof>>, String>,
}

/// The step ID of a node, e.g. "shop#p1/t1/marjie" -> "marjie".
fn step_of(node: &str) -> &str {
    node.rsplit('/').next().unwrap_or(node)
}

/// Why M reads the diff of a development delivery before it merges, or None: only tests (or
/// other non-product paths) changed, or a case was declared with `--on` or `--note`.
/// Example: (["tests/e2e/a.sh"], {}) -> Some("改动全在测试路径（tests/e2e/a.sh）").
fn review_reason(files: &[String], cases: &BTreeMap<String, NmkCaseProof>) -> Option<String> {
    let mut why = Vec::new();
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
async fn read_claims(dev: &DevCheck) -> Result<Vec<(String, NmkCaseClaim)>, String> {
    let spec = format!("refs/heads/{}:{}", dev.spec_branch, dev.document);
    let document = crate::nmk_git::git_raw(&dev.repo, &["show", &spec], &[])
        .await
        .map_err(|error| format!("cannot read the step's cases: {error:#}"))?;
    let document = String::from_utf8(document).map_err(|error| error.to_string())?;
    let cases = crate::nmk_spec::cases(&document, &dev.step)
        .map_err(|error| format!("cannot read the step's cases: {error:#}"))?;
    let resolved = crate::nmk_verify::resolve(&cases, &dev.step, dev.claims.clone())?;
    let lines: Vec<&str> = dev.env.iter().map(String::as_str).collect();
    let machines = crate::nmk_note_guard::machines(&lines);
    for (id, claim) in &resolved {
        if !matches!(claim, NmkCaseClaim::Note(_)) {
            continue;
        }
        let Some(case) = cases.iter().find(|case| case.id == *id) else {
            continue;
        };
        let text = format!("{}\n{}", case.title, case.body);
        let before = dev.on_before.get(&case.id).map(String::as_str);
        if let Some(refusal) = crate::nmk_note_guard::refusal(&case.id, &text, &machines, before) {
            return Err(refusal);
        }
    }
    Ok(resolved)
}

/// Turn resolved claims into proofs: `--on` cases keep their evidence, `--cmd` and `--note`
/// cases are recorded as they are. Example: [55b0 cmd, fe85 on lab1] -> {55b0: Cmd, fe85: On}.
async fn prove(
    dev: &DevCheck,
    claims: Vec<(String, NmkCaseClaim)>,
) -> Result<BTreeMap<String, NmkCaseProof>, String> {
    let mut proofs = BTreeMap::new();
    for (case, claim) in claims {
        let proof = match claim {
            NmkCaseClaim::Cmd(command) => NmkCaseProof::Cmd(command),
            NmkCaseClaim::Note(text) => NmkCaseProof::Note(text),
            NmkCaseClaim::On { machine, evidence } => {
                let kept = crate::nmk_verify::keep_evidence(&dev.evidence.join(&case), &evidence)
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
    /// K `k` of M `m` delivers `change_id`: refused at once when the ledger says no, answered
    /// at once for a repeat of the recorded result, else checked in the background (the reply
    /// waits). Example: k13 `result c34 "done" --case a1 --cmd "make t"` -> gate queued.
    pub(super) fn nmk_result(
        &mut self,
        index: usize,
        k: &str,
        change_id: &str,
        text: &str,
        claims: Vec<(String, NmkCaseClaim)>,
        later: &mut Option<Later>,
    ) -> Result<Out, Out> {
        let begin = match self.nmk_result_begin(index, k, change_id, text, claims) {
            Ok(Some(begin)) => begin,
            Ok(None) => {
                return Ok(Out {
                    text: format!("{change_id} 的这份 result 已经记下，结束本轮。"),
                    json: json!({"change": change_id, "duplicate": true}),
                });
            }
            Err(error) => return Err(refuse(error)),
        };
        let Some(later) = later.take() else {
            return Err(refuse("this reply cannot wait"));
        };
        let path = self.slots[index].data.path.clone();
        let sink = self.nmk_line_sink();
        crate::task::spawn_on(&self.background_runtime, async move {
            let claims = match &begin.dev {
                Some(dev) => read_claims(dev).await.map(Some),
                None => Ok(None),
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
            let proofs = match (claims, &outcome, &begin.dev) {
                (Ok(Some(claims)), Ok(Checked::Ready(..)), Some(dev)) => {
                    prove(dev, claims).await.map(Some)
                }
                (Err(refusal), _, _) => Err(refusal),
                _ => Ok(None),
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

    /// The ledger checks of a `result`; Ok(None) for a repeat of the recorded one.
    /// Example: k13 on c34 held by `depend c7` -> Err("c34 的工作被挡住：…").
    fn nmk_result_begin(
        &self,
        index: usize,
        k: &str,
        change_id: &str,
        text: &str,
        claims: Vec<(String, NmkCaseClaim)>,
    ) -> Result<Option<ResultBegin>, String> {
        if text.trim().is_empty() {
            return Err("result needs a text".into());
        }
        let ledger = self.nmk_ledger(index)?;
        // An accepted change is settled: a repeat or a new declaration alike is refused.
        ledger.refuse_settled(change_id)?;
        let change = ledger
            .changes
            .get(change_id)
            .ok_or_else(|| format!("no change {change_id}"))?;
        let held = BlockedAction::Work {
            agent: k.to_owned(),
        };
        if let Some(block) = change.blocks.iter().find(|block| block.action == held) {
            let waits: Vec<&str> = block.waits_for.iter().map(|w| w.id()).collect();
            return Err(if waits.is_empty() {
                format!(
                    "{change_id} 的工作被挡住：{}。等 M `continue {change_id}`",
                    block.reason
                )
            } else {
                format!(
                    "{change_id} 的工作在等 {}：都完成后 gsdv 通知你，再 result",
                    waits.join("、")
                )
            });
        }
        let plan = change.plan_round();
        let duplicate = change.results.get(k).is_some_and(|stored| stored == text)
            && change
                .deliveries
                .get(k)
                .filter(|delivery| delivery.plan == plan)
                .and_then(|delivery| delivery.verified.as_ref())
                .map_or(claims.is_empty(), |verified| verified.answers(&claims));
        if duplicate {
            return Ok(None);
        }
        // The `--cmd` run of this result is recorded and queued or running: a repeat is the
        // same result, another text or other claims wait for its outcome.
        if let Some(run) = change
            .verify
            .as_ref()
            .filter(|run| run.purpose == Purpose::Gate && run.worker == k && run.plan == plan)
        {
            if run.text == text && run.verified.answers(&claims) {
                return Ok(None);
            }
            return Err(format!(
                "{change_id} plan {plan} 的 --cmd 还在跑；结果会作为信挂在 {change_id} 上。结束本轮。"
            ));
        }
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
        let dev = if change.kind == NmkTaskKind::Development {
            Some(self.nmk_dev_check(index, change_id, claims)?)
        } else if !claims.is_empty() {
            return Err("--case is for a development step's cases; this result has none".into());
        } else {
            None
        };
        Ok(Some(ResultBegin {
            k: k.to_owned(),
            change_id: change_id.to_owned(),
            text: text.to_owned(),
            plan,
            branch: change.branch.clone(),
            tree,
            trunk,
            others,
            dev,
        }))
    }

    /// Where a development result's cases are read and its evidence kept.
    /// Example: c12 in svc -> cases from gsdv-spec/ps/p/t.md on main, evidence under c12/r….
    fn nmk_dev_check(
        &self,
        index: usize,
        change_id: &str,
        claims: Vec<(String, NmkCaseClaim)>,
    ) -> Result<DevCheck, String> {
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
            .deliveries
            .values()
            .filter_map(|delivery| delivery.verified.as_ref())
            .flat_map(|verified| verified.cases.iter())
            .filter_map(|(case, proof)| match proof {
                NmkCaseProof::On { machine, .. } => Some((case.clone(), machine.clone())),
                _ => None,
            })
            .collect();
        Ok(DevCheck {
            repo: self.nmk_repo_path(index, &node.repo),
            spec_branch: self.nmk_spec_branch(index, &node.repo)?,
            document: node
                .repo_document
                .to_str()
                .ok_or("step document path is not UTF-8")?
                .to_owned(),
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
        proofs: Result<Option<BTreeMap<String, NmkCaseProof>>, String>,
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
        let proofs = proofs?;
        let ledger = self.nmk_ledger(index)?;
        ledger.refuse_settled(change_id)?;
        let change = ledger
            .changes
            .get(change_id)
            .ok_or_else(|| format!("no change {change_id}"))?;
        if change.plan_round() != plan || change.branch != branch {
            return Err(format!(
                "{change_id} moved on while your result was checked; read `inbox` and deliver again"
            ));
        }
        if ledger.change_k(change_id) != Some(k) {
            return Err(format!(
                "{change_id} is no longer declared to you; ask your M"
            ));
        }
        if let Some(cases) = proofs {
            let review = review_reason(&files, &cases);
            let run = NmkVerifyRun {
                purpose: Purpose::Gate,
                worker: k.to_owned(),
                plan,
                head,
                branch: branch.to_owned(),
                text: text.to_owned(),
                empty: files.is_empty(),
                verified: NmkVerified {
                    tree: None,
                    cases,
                    review,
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
            let outcome = self.nmk_delivery_verified(index, change_id, &run)?;
            return Ok(Out {
                text: format!("{change_id} 已交付（{} 个文件）。结束本轮。", files.len()),
                json: json!({"change": change_id, "branch": branch, "files": files.len(),
                    "recorded": outcome, "review": run.verified.review}),
            });
        }
        let empty = files.is_empty();
        let delivery = Delivery {
            plan,
            branch: branch.to_owned(),
            head,
            verified: None,
            conflict: false,
        };
        self.nmk_ledger_mut(index)?
            .record_delivery(change_id, k, text, delivery, empty);
        journal(if empty { "empty" } else { "queued" }, files.len());
        if !empty {
            self.nmk_run_merge(index);
        }
        Ok(Out {
            text: format!(
                "{change_id} 的结果已记下（{} 个文件）；M 用 `review {change_id} 总结` 交给提出它的人。结束本轮。",
                files.len()
            ),
            json: json!({"change": change_id, "branch": branch, "files": files.len()}),
        })
    }
}
