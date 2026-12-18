//! K `result` on its branch (D14, R6): the ledger is checked in the drain, the branch in the
//! background (committed, only its own commits, no force-added ignored files, merges into the
//! trunk), and only then is the result recorded and the caller answered. A refusal leaves
//! the ledger untouched, so the K fixes what it says and runs `result` again.
//!
//! A development result names every case of its step with how it was verified
//! ([`crate::nmk_verify`]); the background part also binds each `--on` case to the machine's
//! deployed build (probe and content check) and keeps its evidence. Its `--cmd` cases run after
//! the reply (verify.rs); without any, the delivery is recorded at once.
use super::*;
use crate::nmk_branch::{self, Checked};
use crate::nmk_journal;
use crate::nmk_journal::NmkEvent;
use crate::nmk_model::{NmkDelivery, NmkMergeStatus, NmkTaskKind};
use crate::nmk_patch::Need;
use crate::nmk_socket::Reply;
use crate::nmk_verify::{
    NmkCaseClaim, NmkCaseProof, NmkVerified, NmkVerifyRun, NmkVerifyState, Purpose,
};
use serde_json::{Value, json};

/// Journal value of a result check's outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ResultOutcome {
    /// Recorded; the branch waits for the trial worktree.
    Queued,
    /// Recorded; the branch changes nothing.
    Empty,
    /// Refused: uncommitted work, another change's commits or ignored files.
    Refused,
    /// Refused: the branch conflicts with the trunk, which gsdv merged into the tree.
    Conflict,
}

impl ResultOutcome {
    /// `merge` row value, e.g. Refused -> "refused".
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Empty => "empty",
            Self::Refused => "refused",
            Self::Conflict => "conflict",
        }
    }
}

/// How a request is answered: now, or once a background check finished.
pub enum Handled {
    /// The reply is ready.
    Now(Reply),
    /// A K's branch in this workspace is checked first; [`WorkspaceRuntime::nmk_result_checked`]
    /// answers.
    Check(PathBuf, ResultBegin),
    /// A test machine is looked at first; [`WorkspaceRuntime::nmk_env_checked`] answers.
    Env(PathBuf, super::env::EnvBegin),
    /// A spec edit is authorized and needs a background Git transaction.
    Spec(super::spec::Job),
    /// Verify the committed cases before creating a development change.
    Submit(super::spec::SubmitJob),
}

/// One component of a machine an `--on` case is bound to, e.g. svc on lab1.
#[derive(Debug, Clone)]
pub(super) struct Bound {
    /// Component, e.g. "svc".
    pub(super) component: String,
    /// Absolute repository of the component.
    pub(super) repo: PathBuf,
    /// The maintainer's probe.
    pub(super) probe: String,
}

/// What a development result needs checked in the background, e.g. c12's step cases and lab1.
#[derive(Debug, Clone)]
pub(super) struct DevCheck {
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
    /// Components each `--on` machine binds, by machine.
    bound: BTreeMap<String, Vec<Bound>>,
    /// Landed squash ranges of the step's prerequisites, latest first.
    prereqs: Vec<crate::nmk_patch::Range>,
    /// Where this result's evidence is kept, e.g. `<store>/evidence/c12/r1f2e`.
    evidence: PathBuf,
    /// Documents of the step and every node above it (absolute, latest checkout), whose
    /// `## 测试环境` name the test machines, e.g. [".../t.md", ".../root.md"].
    docs: Vec<PathBuf>,
    /// Machines gsdv knows (`env`), e.g. ["lab1"].
    known: Vec<String>,
    /// Cases an earlier delivery of the change verified on a machine, e.g. {"rt03": "lab1"}.
    on_before: BTreeMap<String, String>,
}

/// The ledger part of a `result`, before the git check, e.g. k3 c84 plan 0 on nmk/c84.
pub struct ResultBegin {
    /// The K.
    actor: String,
    /// Change.
    change_id: String,
    /// Result text.
    text: String,
    /// Plan.
    plan: u64,
    /// The K's branch.
    branch: String,
    /// The K's tree.
    tree: PathBuf,
    /// Trunk branch, e.g. "main".
    trunk: String,
    /// Other in-flight branches of the change's repository, e.g. [("c85", "nmk/c85")].
    others: Vec<(String, String)>,
    /// A development result's cases and machines; None for other kinds.
    dev: Option<DevCheck>,
}

/// What the background part found besides the branch: the proofs of a development result
/// (Cmd ones still to run), and every component a probe saw.
#[derive(Debug, Default)]
pub(super) struct Proofs {
    /// Proof by case ID.
    cases: BTreeMap<String, NmkCaseProof>,
    /// (machine, component, fingerprint) of each probe run, for the machine lines.
    seen: Vec<(String, String, crate::nmk_env::NmkFingerprint)>,
}

/// A `result` waiting for the git check of its branch.
pub struct ResultCheck {
    /// Workspace of the K.
    path: PathBuf,
    /// The K, e.g. "k3".
    actor: String,
    /// Change, e.g. "c84".
    change_id: String,
    /// Result text.
    text: String,
    /// Plan the result answers.
    plan: u64,
    /// The K's branch, e.g. "nmk/c84".
    branch: String,
    /// The command as journaled.
    command: Value,
    /// The caller waiting for the reply.
    reply: Option<tokio::sync::oneshot::Sender<Reply>>,
    /// What the branch check found, or why the result was refused before it.
    outcome: Result<Checked, String>,
    /// A development result's proofs (None for other kinds), or why a case was refused.
    proofs: Result<Option<Proofs>, String>,
}

impl std::fmt::Debug for ResultCheck {
    /// Show what is checked, not the reply channel, e.g. "ResultCheck(k3 c84 nmk/c84)".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ResultCheck({} {} {})",
            self.actor, self.change_id, self.branch
        )
    }
}

/// The step ID of a change target, e.g. "r001-p001-t001-marjie" -> "marjie".
fn step_of(target: &str) -> &str {
    target.rsplit('-').next().unwrap_or(target)
}

/// Why M reads the diff of a development delivery before it merges, or None: only tests (or
/// other non-product paths) changed, or a case was declared with `--note`.
/// Example: (["tests/e2e/a.sh"], {}) -> Some("改动全在测试路径（tests/e2e/a.sh）"); (["src/a.rs"],
/// {0398: Note}) -> Some("有 --note 的 case：0398").
fn review_reason(files: &[String], cases: &BTreeMap<String, NmkCaseProof>) -> Option<String> {
    let mut why = Vec::new();
    if crate::nmk_patch::test_only(files) {
        why.push(format!(
            "改动全在测试路径（{}）",
            crate::nmk_branch::sample(files)
        ));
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

/// Bind one `--on` case: every component of the change's repository on the machine is probed
/// live and must hold the change by content; a dirty build is refused. Evidence is copied.
/// Example: lab1 svc at 283ba1b2 without the change -> Err("lab1 上是 283ba1b2，不含你的改动：先
/// `env use lab1`，部署好后在上面重新验证，再 result").
async fn bind_on(
    dev: &DevCheck,
    case: &str,
    machine: &str,
    evidence: &[PathBuf],
    need: &Need,
    seen: &mut Vec<(String, String, crate::nmk_env::NmkFingerprint)>,
) -> Result<NmkCaseProof, String> {
    let components = dev.bound.get(machine).cloned().unwrap_or_default();
    let mut builds = Vec::new();
    for bound in &components {
        let print = crate::nmk_env::look(&bound.repo, &bound.probe)
            .await
            .map_err(|error| format!("case {case}：{machine} 上的 {} 读不出部署的提交（{error}）：修好登记的探测命令（`env set {machine} {} --probe '…'`）后先 `env use {machine}`，再 result", bound.component, bound.component))?;
        seen.push((machine.to_owned(), bound.component.clone(), print.clone()));
        if print.dirty {
            return Err(crate::nmk_env::not_contained_text(
                machine,
                &print.commit,
                true,
            ));
        }
        match crate::nmk_patch::holds(&bound.repo, &print.commit, need).await {
            Ok(crate::nmk_patch::Containment::Contained) => {}
            Ok(crate::nmk_patch::Containment::Missing(_)) => {
                return Err(crate::nmk_env::not_contained_text(
                    machine,
                    &print.commit,
                    false,
                ));
            }
            Err(error) => {
                return Err(format!(
                    "case {case}：gsdv 没法比较 {machine} 上的 {} 和你的分支：{error:#}",
                    bound.component
                ));
            }
        }
        builds.push((bound.component.clone(), print.commit));
    }
    let kept = crate::nmk_verify::keep_evidence(&dev.evidence.join(case), evidence)
        .await
        .map_err(|error| format!("case {case}：{error}"))?;
    Ok(NmkCaseProof::On {
        machine: machine.to_owned(),
        builds,
        evidence: kept,
    })
}

impl WorkspaceRuntime {
    /// Check a K's `result` against the ledger; Ok(None) for a repeat of the recorded result.
    /// A development result names every case with how it was verified (`cases`); the names are
    /// checked against the step later. A result is its text and its claims: the same text with
    /// other claims is a new result. Every `--on` machine must have a component of the change's
    /// repository with a probe; otherwise the refusal says how to get one.
    /// Example: k3 result c84 on plan 0 with its tree on nmk/c84 -> Check; `--on lab9` without
    /// any deploy recorded there -> Err("lab9 上没有登记 svc 的部署 …").
    pub(super) fn nmk_result(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        text: &str,
        plan: u64,
        claims: Vec<(String, NmkCaseClaim)>,
    ) -> Result<Option<ResultBegin>, String> {
        let state = &self.slots[index].data.nmk;
        // An accepted change is settled: a repeat or a new declaration alike is refused.
        state.refuse_settled(change_id)?;
        if let Some(blocker) = state
            .changes
            .get(change_id)
            .filter(|change| change.workers.contains(actor))
            .and_then(|change| state.blocking_change(change, actor))
        {
            return Err(format!(
                "This assignment is held by M: {blocker}. Wait until the user continues it."
            ));
        }
        let duplicate = state.changes.get(change_id).is_some_and(|change| {
            change.plan_round() == plan
                && change
                    .results
                    .get(actor)
                    .is_some_and(|stored| stored == text)
                && change
                    .deliveries
                    .get(actor)
                    .and_then(|delivery| delivery.verified.as_ref())
                    .map_or(claims.is_empty(), |verified| verified.answers(&claims))
        });
        if duplicate {
            return Ok(None);
        }
        // The `--cmd` run of this result is recorded and queued or running: a repeat is the same
        // result, another text or other claims wait for its outcome (G7).
        if let Some(run) = state.changes.get(change_id).and_then(|change| {
            change.verify.as_ref().filter(|run| {
                run.purpose == Purpose::Gate && run.worker == actor && run.plan == plan
            })
        }) {
            if run.text == text && run.verified.answers(&claims) {
                return Ok(None);
            }
            return Err(format!(
                "The --cmd cases of your result {change_id} plan {plan} are still running; their outcome comes as a digest. End this turn."
            ));
        }
        state.check_result(actor, change_id, text, plan)?;
        let tree = state
            .worktrees
            .get(actor)
            .filter(|tree| tree.change.as_deref() == Some(change_id))
            .ok_or_else(|| {
                format!("your worktree does not hold {change_id} yet; wait for the assignment's worktree, then commit there")
            })?
            .path
            .clone();
        let branch = state
            .changes
            .get(change_id)
            .and_then(|change| change.branches.get(actor))
            .cloned()
            .ok_or("this assignment has no branch yet")?;
        let trunk = state
            .changes
            .get(change_id)
            .and_then(|change| change.base.as_ref())
            .map(|base| base.branch.clone())
            .ok_or("this assignment has no target branch yet; wait for its worktree")?;
        // The branch may not carry commits of another change of its own repository; other
        // repositories reuse the name for the same intent (2.9), so they are not compared.
        // The change has a lane here, so its repository is known.
        let others = self
            .nmk_change_repo(index, &state.changes[change_id])
            .map(|repo| {
                self.nmk_repo_branches(index, repo)
                    .into_iter()
                    .filter(|(change, worker, _)| !(*change == change_id && *worker == actor))
                    .map(|(change, _, branch)| (change.to_owned(), branch.to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        let dev = if state.changes[change_id].kind == NmkTaskKind::Development {
            Some(self.nmk_dev_check(index, change_id, claims)?)
        } else if !claims.is_empty() {
            return Err("--case is for a development step's cases; this result has none".into());
        } else {
            None
        };
        Ok(Some(ResultBegin {
            actor: actor.to_owned(),
            change_id: change_id.to_owned(),
            text: text.to_owned(),
            plan,
            others,
            branch,
            tree,
            trunk,
            dev,
        }))
    }

    /// Where a development result's cases are read, which components its `--on` machines bind
    /// and what its prerequisites landed. Refuses at once an `--on` machine with no component of
    /// the change's repository, with what to do instead.
    /// Example: c12 in svc with `--on lab1`, lab1 has svc (probe) -> bound {lab1: [svc]}.
    fn nmk_dev_check(
        &self,
        index: usize,
        change_id: &str,
        claims: Vec<(String, NmkCaseClaim)>,
    ) -> Result<DevCheck, String> {
        let workspace = &self.slots[index].data;
        let change = workspace
            .nmk
            .changes
            .get(change_id)
            .ok_or("unknown change")?;
        let target = change.target();
        let node = self
            .nmk_requirements(index)
            .iter()
            .find(|node| node.id == target)
            .ok_or("could not find the step document")?;
        let repo = self.nmk_repo_path(index, &node.repo);
        let mut bound: BTreeMap<String, Vec<Bound>> = BTreeMap::new();
        for (_, claim) in &claims {
            let NmkCaseClaim::On { machine, .. } = claim else {
                continue;
            };
            let components: Vec<Bound> = workspace
                .nmk
                .envs
                .machines
                .get(machine)
                .map(|m| {
                    m.components
                        .iter()
                        .filter(|(_, component)| component.repo == node.repo)
                        .map(|(name, component)| Bound {
                            component: name.clone(),
                            repo: repo.clone(),
                            probe: component.probe.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            if components.is_empty() {
                return Err(super::env::no_component_text(machine, &node.repo));
            }
            bound.insert(machine.clone(), components);
        }
        let evidence = crate::nmk_worktree::workspace_dir(&workspace.path)
            .ok_or("NMK store directory is unavailable")?
            .join("evidence")
            .join(change_id)
            .join(format!("r{:016x}", rand::random::<u64>()));
        // The step's document and those of every node above it (task, project, repository,
        // coordination nodes): where `## 测试环境` names the machines.
        let mut docs: Vec<PathBuf> = Vec::new();
        let above = self.nmk_upper_walk(index, &node.id);
        let nodes = std::iter::once(node.id.clone()).chain(above.into_iter().map(|(id, _)| id));
        for id in nodes {
            let Some(doc) = self
                .nmk_requirement(index, &id)
                .map(|n| n.document.clone())
                .filter(|doc| !doc.as_os_str().is_empty())
            else {
                continue;
            };
            let doc = workspace.path.join(doc);
            if !docs.contains(&doc) {
                docs.push(doc);
            }
        }
        Ok(DevCheck {
            repo,
            spec_branch: self.nmk_spec_branch(index, &node.repo)?,
            document: node
                .repo_document
                .to_str()
                .ok_or("step document path is not UTF-8")?
                .to_owned(),
            step: step_of(target).to_owned(),
            claims,
            bound,
            prereqs: self.nmk_prereq_ranges(index, change_id),
            evidence,
            docs,
            known: workspace.nmk.envs.machines.keys().cloned().collect(),
            on_before: change.machine_cases.clone(),
        })
    }

    /// Run the checks of a `result` in the background (case names against the step, the
    /// branch, the `--on` machines); the reply waits for them. A refused case name skips the
    /// rest. Example: k3's branch clean, `--on lab1` holding it -> proofs {fe85: On lab1}.
    pub(super) fn nmk_result_spawn(
        &mut self,
        path: PathBuf,
        begin: ResultBegin,
        command: Value,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        let tx = self.app_event_tx.clone();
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
                (Ok(Some(claims)), Ok(Checked::Ready(head, _)), Some(dev)) => {
                    let need = Need::Change {
                        trunk: begin.trunk.clone(),
                        head: head.clone(),
                        prereqs: dev.prereqs.clone(),
                    };
                    prove(dev, claims, &need).await.map(Some)
                }
                (Err(refusal), _, _) => Err(refusal),
                _ => Ok(None),
            };
            let check = ResultCheck {
                path,
                actor: begin.actor,
                change_id: begin.change_id,
                text: begin.text,
                plan: begin.plan,
                branch: begin.branch,
                command,
                reply: Some(reply),
                outcome,
                proofs,
            };
            (tx)(RuntimeEvent::ResultChecked(Box::new(check)));
        });
    }

    /// Finish a `result` after its checks: record it (the ledger is checked again, it may have
    /// moved meanwhile), queue its `--cmd` run, or refuse with what to fix; answer the K.
    /// Example: k3's branch clean and merging -> queued for the trial worktree.
    pub(super) fn nmk_result_checked(&mut self, check: ResultCheck) {
        let ResultCheck {
            path,
            actor,
            change_id,
            text,
            plan,
            branch,
            command,
            reply,
            outcome,
            proofs,
        } = check;
        let result = match self.slot_index_by_path(&path) {
            None => Err("workspace closed before completion".to_owned()),
            Some(index) => self.nmk_result_record(
                index, &actor, &change_id, &text, plan, &branch, proofs, outcome,
            ),
        };
        nmk_journal::record(
            &path,
            NmkEvent::Cmd,
            json!({"agent": actor, "command": command, "ok": result.is_ok(),
                "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
        );
        if let Some(reply) = reply {
            let _ = reply.send(result);
        }
    }

    /// The drain half of [`Self::nmk_result_checked`] for a live workspace; a refused case
    /// refuses the result before the branch outcome counts.
    #[allow(clippy::too_many_arguments)]
    fn nmk_result_record(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        text: &str,
        plan: u64,
        branch: &str,
        proofs: Result<Option<Proofs>, String>,
        outcome: Result<Checked, String>,
    ) -> Reply {
        let path = self.slots[index].data.path.clone();
        let journal = |outcome: ResultOutcome, files: usize| {
            nmk_journal::record(
                &path,
                NmkEvent::Merge,
                json!({"agent": actor, "change": change_id, "plan": plan, "branch": branch,
                    "outcome": outcome.as_str(), "files": files}),
            );
        };
        let checked = match outcome {
            Ok(checked) => checked,
            Err(error) if proofs.is_err() => return Err(error),
            Err(error) => {
                self.pause_nmk_for_delivery_failure(&path, actor, &error);
                return Err(format!("gsdv could not check {branch}: {error}"));
            }
        };
        let (head, files) = match checked {
            Checked::Refused(reason) => {
                journal(ResultOutcome::Refused, 0);
                return Err(reason);
            }
            Checked::Conflict(markers) => {
                journal(ResultOutcome::Conflict, markers.len());
                let trunk = self.slots[index]
                    .data
                    .nmk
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
        // Whatever the probes saw is what is on the machines now, passed or not.
        let proofs = match proofs {
            Ok(proofs) => proofs,
            Err(refusal) => return Err(refusal),
        };
        if let Some(proofs) = &proofs {
            for (machine, component, print) in &proofs.seen {
                self.nmk_env_seen(index, machine, &[(component.clone(), print.clone())]);
            }
        }
        let state = &mut self.slots[index].data.nmk;
        state.check_result(actor, change_id, text, plan)?;
        let change = state.changes.get(change_id).expect("checked change");
        if change.branches.get(actor).map(String::as_str) != Some(branch) {
            return Err("assignment branch changed while result was checked".into());
        }
        if let Some(proofs) = proofs {
            let review = review_reason(&files, &proofs.cases);
            let run = NmkVerifyRun {
                purpose: Purpose::Gate,
                worker: actor.to_owned(),
                plan,
                head,
                branch: branch.to_owned(),
                text: text.to_owned(),
                empty: files.is_empty(),
                verified: NmkVerified {
                    tree: None,
                    cases: proofs.cases,
                    review,
                },
                state: NmkVerifyState::Queued,
                attempt: 0,
                errors: 0,
            };
            if !run.verified.commands().is_empty() {
                // The run is in the ledger before it starts; the result is recorded once it passes.
                self.nmk_verify_queue(index, change_id, run);
                return Ok(
                    json!({"change_id":change_id,"branch":branch,"verify":"running",
                    "next":"gsdv runs your --cmd cases on the trunk plus your branch. A failure comes back as a digest; a pass records the result. End this turn."}),
                );
            }
            let outcome = self.nmk_delivery_verified(index, change_id, &run)?;
            return Ok(
                json!({"change_id":change_id,"branch":branch,"files":files.len(),
                "recorded": outcome.as_str(), "review": run.verified.review,
                "next":"Recorded. Your next queued assignment (if any) follows. End this turn."}),
            );
        }
        state.result(actor, change_id, text, Some(plan))?;
        let change = state.changes.get_mut(change_id).expect("checked change");
        change.deliveries.insert(
            actor.to_owned(),
            NmkDelivery {
                plan,
                branch: branch.to_owned(),
                head,
                verified: None,
                conflict: false,
            },
        );
        let empty = files.is_empty();
        change.merges.insert(
            actor.to_owned(),
            if empty {
                NmkMergeStatus::Empty
            } else {
                NmkMergeStatus::Queued
            },
        );
        self.mark_nmk_topology_dirty(index);
        if empty {
            journal(ResultOutcome::Empty, 0);
            let route = self.nmk_route_result(index, change_id, actor);
            self.nmk_advance_queue(index, actor);
            return Ok(json!({"change_id":change_id,"branch":branch,"route":route,
                "note":"the branch changes nothing against the trunk"}));
        }
        journal(ResultOutcome::Queued, files.len());
        self.nmk_run_merge(index);
        self.nmk_advance_queue(index, actor);
        Ok(
            json!({"change_id":change_id,"branch":branch,"files":files.len(),"merge":"queued",
            "next":"gsdv puts your branch in the trial worktree for the user; the trunk gets it once the user accepts. Your next queued assignment (if any) follows. End this turn."}),
        )
    }
}

/// Read the step's committed cases on the spec branch and match the K's claims to them; a
/// `--note` for a machine case is refused ([`crate::nmk_note_guard`]).
/// Example: step marjie with cases {55b0, fe85}, claims [55b0 cmd, fe85 on] -> resolved by ID;
/// fe85 "在 lab1 上打开…" claimed `--note` -> Err("case fe85 写的是测试机 lab1 上的行为…").
async fn read_claims(dev: &DevCheck) -> Result<Vec<(String, NmkCaseClaim)>, String> {
    let spec = format!("refs/heads/{}:{}", dev.spec_branch, dev.document);
    let document = crate::nmk_git::git_raw(&dev.repo, &["show", &spec], &[])
        .await
        .map_err(|error| format!("cannot read the step's cases: {error:#}"))?;
    let document = String::from_utf8(document).map_err(|error| error.to_string())?;
    let cases = crate::nmk_spec::cases(&document, &dev.step)
        .map_err(|error| format!("cannot read the step's cases: {error:#}"))?;
    let resolved = crate::nmk_verify::resolve(&cases, &dev.step, dev.claims.clone())?;
    let notes: Vec<&crate::nmk_spec::Case> = resolved
        .iter()
        .filter(|(_, claim)| matches!(claim, NmkCaseClaim::Note(_)))
        .filter_map(|(id, _)| cases.iter().find(|case| case.id == *id))
        .collect();
    if notes.is_empty() {
        return Ok(resolved);
    }
    // The machines: what the documents' `## 测试环境` name (an unreadable one names none)
    // and what gsdv knows.
    let mut lines = Vec::new();
    for doc in &dev.docs {
        if let Ok(text) = tokio::fs::read_to_string(doc).await {
            lines.extend(
                crate::nmk_fact::env_lines(&text)
                    .into_iter()
                    .map(str::to_owned),
            );
        }
    }
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let machines = crate::nmk_note_guard::machines(&lines, dev.known.iter().cloned());
    for case in notes {
        let text = format!("{}\n{}", case.title, case.body);
        let before = dev.on_before.get(&case.id).map(String::as_str);
        if let Some(refusal) = crate::nmk_note_guard::refusal(&case.id, &text, &machines, before) {
            return Err(refusal);
        }
    }
    Ok(resolved)
}

/// Turn resolved claims into proofs: `--on` cases are bound (see [`bind_on`]), `--cmd` and
/// `--note` cases are recorded as they are (the commands run after the reply).
/// Example: [55b0 cmd, fe85 on lab1 holding the change] -> {55b0: Cmd, fe85: On lab1}.
async fn prove(
    dev: &DevCheck,
    claims: Vec<(String, NmkCaseClaim)>,
    need: &Need,
) -> Result<Proofs, String> {
    let mut proofs = Proofs::default();
    for (case, claim) in claims {
        let proof = match claim {
            NmkCaseClaim::Cmd(command) => NmkCaseProof::Cmd(command),
            NmkCaseClaim::Note(text) => NmkCaseProof::Note(text),
            NmkCaseClaim::On { machine, evidence } => {
                bind_on(dev, &case, &machine, &evidence, need, &mut proofs.seen).await?
            }
        };
        proofs.cases.insert(case, proof);
    }
    Ok(proofs)
}
