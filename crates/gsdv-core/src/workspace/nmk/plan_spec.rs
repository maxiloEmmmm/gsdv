//! The spec a plan works from (O-54): the first dispatch of a plan records the commit of the
//! step's spec branch that gsdv had loaded (`SpecFacts::spec_heads`), and the commit of every
//! repository holding a coordination node whose References reach the step, walked up (O-59);
//! the K reads the step and those nodes from these commits, never from the latest spec
//! checkout. N's later edits reach the K only as an amend, which starts a new plan with a new
//! snapshot. A decision answer the K received with its release joins the basis too (O-58):
//! plan basis = snapshot + amendments sent up to the plan + those answers. The ledger records
//! are the change's `plan_specs` and `plan_answers`; this module derives everything else
//! (show, assignment line, N's hint) from them.
use super::upper::Via;
use super::*;
use crate::nmk_block::WaitTarget;
use crate::nmk_model::{NmkChange, NmkRequirement, NmkSpecReference, NmkSpecSnapshot};
use serde_json::{Value, json};

impl WorkspaceRuntime {
    /// The snapshot a dispatch of `change_id` would record now: the change's step document at
    /// the commit its repository's spec checkout was loaded from, and each coordination node
    /// above it (reached through References, O-59) at its own repository's loaded commit; None
    /// when the step's repository is read from its directory (no spec checkout) or the step is
    /// not projected. A coordination node in such a repository is left out.
    /// Example: c32 on orbit-common#…/3538f0 listed by orbit-api#cmyr/bftc -> {commit:
    /// "d787581…", repo: "libs/orbit-common", document: "gsdv-spec/…", references: [bftc at
    /// 4034262…]}.
    pub(super) fn nmk_spec_snapshot(
        &self,
        index: usize,
        change_id: &str,
    ) -> Option<NmkSpecSnapshot> {
        let change = self.slots[index].data.nmk.changes.get(change_id)?;
        let node = self.nmk_requirement(index, change.target())?;
        let facts = self.nmk_facts(index);
        let commit = facts.spec_heads.get(&node.repo)?;
        let references = self
            .nmk_upper_walk(index, &node.id)
            .into_iter()
            .filter(|(_, via)| *via == Via::Reference)
            .filter_map(|(id, _)| {
                let above = self.nmk_requirement(index, &id)?;
                Some(NmkSpecReference {
                    node: above.spec_id.clone(),
                    commit: facts.spec_heads.get(&above.repo)?.clone(),
                    repo: above.repo.clone(),
                    document: above.repo_document.clone(),
                })
            })
            .collect();
        Some(NmkSpecSnapshot {
            commit: commit.clone(),
            repo: node.repo.clone(),
            document: node.repo_document.clone(),
            references,
        })
    }

    /// Record the plan's snapshot at its first dispatch (O-54); a later dispatch of the same
    /// plan keeps the first one. A new record also gets its keep-alive refs (O-66), written in
    /// the background: the only writer of `refs/nmk/snap/<change>/<plan>/…`.
    /// Example: c31 plan 0 dispatched at spec 3f2a -> plan_specs {0: 3f2a} and
    /// refs/nmk/snap/c31/0/<repo-key> -> 3f2a.
    pub(super) fn nmk_record_plan_spec(&mut self, index: usize, change_id: &str, plan: u64) {
        let Some(spec) = self.nmk_spec_snapshot(index, change_id) else {
            return;
        };
        // One commit per repository: the step and the coordination nodes it reaches.
        let mut keeps: Vec<(PathBuf, String, String)> = Vec::new();
        for (repo, commit) in std::iter::once((&spec.repo, &spec.commit)).chain(
            spec.references
                .iter()
                .map(|reference| (&reference.repo, &reference.commit)),
        ) {
            let key = self.nmk_repo_key(index, repo);
            if keeps.iter().all(|(_, _, seen)| *seen != key) {
                keeps.push((self.nmk_repo_path(index, repo), commit.clone(), key));
            }
        }
        if !self.slots[index]
            .data
            .nmk
            .record_plan_spec(change_id, plan, spec)
        {
            return;
        }
        self.mark_workspace_store_dirty();
        let change = change_id.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            for (repo, commit, key) in keeps {
                if let Err(error) =
                    crate::nmk_snapshot_ref::keep(&repo, &change, plan, &key, &commit).await
                {
                    log::warn!(
                        "NMK could not keep the spec snapshot {commit} of {change} plan {plan} in {}: {error:#}",
                        repo.display()
                    );
                }
            }
        });
    }

    /// Repositories holding the snapshot refs of a change (O-66): the step's and those of its
    /// coordination nodes, over every plan, as absolute paths.
    /// Example: c36 (orbit-common, reference in orbit-api) -> [/w/libs/orbit-common, /w/core/orbit-api].
    pub(super) fn nmk_snapshot_repos(&self, index: usize, change_id: &str) -> Vec<PathBuf> {
        let Some(change) = self.slots[index].data.nmk.changes.get(change_id) else {
            return Vec::new();
        };
        let mut repos: Vec<PathBuf> = Vec::new();
        for spec in change.plan_specs.values() {
            for repo in std::iter::once(&spec.repo)
                .chain(spec.references.iter().map(|reference| &reference.repo))
            {
                let path = self.nmk_repo_path(index, repo);
                if !repos.contains(&path) {
                    repos.push(path);
                }
            }
        }
        repos
    }

    /// The shell command that prints `document` of `repo` at `commit`, e.g. ("core/orbit-api",
    /// "3f2a…", "gsdv-spec/ps/…/daux.md") -> "git -C /w/core/orbit-api show 3f2a…:gsdv-spec/ps/…/daux.md".
    fn nmk_spec_read(&self, index: usize, repo: &Path, commit: &str, document: &Path) -> String {
        let repo = self.nmk_repo_path(index, repo);
        format!(
            "git -C {} show {commit}:{}",
            crate::shell::shell_quote(&repo.display().to_string()),
            crate::shell::shell_quote(&document.display().to_string())
        )
    }

    /// The shell command that lists the spec files of `repo` at `commit`, e.g. ("core/orbit-api",
    /// "3f2a…") -> "git -C /w/core/orbit-api ls-tree -r --name-only 3f2a… gsdv-spec".
    fn nmk_spec_files(&self, index: usize, repo: &Path, commit: &str) -> String {
        let repo = self.nmk_repo_path(index, repo);
        format!(
            "git -C {} ls-tree -r --name-only {commit} gsdv-spec",
            crate::shell::shell_quote(&repo.display().to_string())
        )
    }

    /// `show`'s view of the spec basis of `plan` for a K (and anyone reading `show CHANGE`):
    /// where the step is and the commands that read it and the other spec files at that commit,
    /// the same for each coordination node above it (`references`, O-59), and the decision
    /// answers received up to this plan (`decisions`, O-58); Null when the plan has no snapshot
    /// (read `node.document` then). Example: c32 plan 0 -> {"plan":0,"commit":"d787581…",
    /// "read":"git -C … show d787581…:gsdv-spec/…","references":[{"node":"orbit-api#cmyr/bftc",
    /// "read":"git -C …/orbit-api show 4034262…:…",…}],"decisions":[{"decision":"d28",…}],…}.
    pub(super) fn nmk_plan_spec_json(&self, index: usize, change: &NmkChange, plan: u64) -> Value {
        let Some(spec) = change.plan_specs.get(&plan) else {
            return Value::Null;
        };
        let references: Vec<Value> = spec
            .references
            .iter()
            .map(|reference| {
                json!({
                    "node": reference.node,
                    "repo": reference.repo,
                    "commit": reference.commit,
                    "document": reference.document,
                    "read": self.nmk_spec_read(index, &reference.repo, &reference.commit, &reference.document),
                    "files": self.nmk_spec_files(index, &reference.repo, &reference.commit),
                })
            })
            .collect();
        let decisions: Vec<Value> = change
            .plan_basis_answers(plan)
            .into_iter()
            .map(|(at, answer)| {
                json!({"decision": answer.decision, "plan": at, "from": answer.from,
                    "worker": answer.worker, "answer": answer.answer})
            })
            .collect();
        json!({
            "plan": plan,
            "commit": spec.commit,
            "repo": spec.repo,
            "document": spec.document,
            "read": self.nmk_spec_read(index, &spec.repo, &spec.commit, &spec.document),
            "files": self.nmk_spec_files(index, &spec.repo, &spec.commit),
            "references": references,
            "decisions": decisions,
            "rule": "This plan works from: the step at this spec commit, the coordination nodes in `references` (each at its own repository's commit), the amendments sent up to it, and the decision answers in `decisions` (they reached you when gsdv released your wait on them; a later amend overrides them). Do not read the latest spec checkout: N's later edits reach you only as an amend (a new plan).",
        })
    }

    /// The assignment's spec lines (O-54, O-58, O-59): which commits the plan works from, how to
    /// read the step and each coordination node above it, and the decision answers received up
    /// to it; empty when the plan has no snapshot. Example: c32 plan 0 -> "\nSpec of plan 0: the
    /// step as of spec commit d787581…: `git -C … show d787581…:…` … Coordination node
    /// orbit-api#cmyr/bftc … as of spec commit 4034262…: `git -C …/orbit-api show 4034262…:…` …".
    pub(super) fn nmk_plan_spec_line(&self, index: usize, change_id: &str, plan: u64) -> String {
        let Some(change) = self.slots[index].data.nmk.changes.get(change_id) else {
            return String::new();
        };
        let Some(spec) = change.plan_specs.get(&plan) else {
            return String::new();
        };
        let mut line = format!(
            "\nSpec of plan {plan}: the step as of spec commit {}: `{}` (`gsdv nmk show {change_id}` gives the commands for the other spec files at this commit).",
            spec.commit,
            self.nmk_spec_read(index, &spec.repo, &spec.commit, &spec.document)
        );
        for reference in &spec.references {
            line.push_str(&format!(
                " Coordination node {} (its References reach this step) as of spec commit {}: `{}`.",
                reference.node,
                reference.commit,
                self.nmk_spec_read(index, &reference.repo, &reference.commit, &reference.document)
            ));
        }
        for (at, answer) in change.plan_basis_answers(plan) {
            line.push_str(&format!(
                " Decision {} (answered by {}, reached you on plan {at}): {}",
                answer.decision, answer.from, answer.answer
            ));
        }
        line.push_str(" Work from this snapshot, the amendments sent up to this plan and these decision answers, not from the latest spec checkout: edits N makes later reach you only as an amend, which starts a new plan.");
        line
    }

    /// What N is told when it edits a node that a change in development works from (O-54,
    /// O-59): the changes whose step is the node, below it in its tree, or below it through
    /// References (in any repository), each with its repository and K. The edit does not reach
    /// the K; a decision answer does (O-58): one the K already received, or one it waits for,
    /// which comes with its release. None when no such change is in development.
    /// Example: the bftc task N edits the contract while k2 (c32) waits for d28 -> "c32
    /// （orbit-common）正由 k2 按 plan 0 的规格快照开发；d28 的答复将随放行到 K；文档里除这些答复
    /// 之外的改动不会到 K；要 K 按它们做，告诉 c32 的 N（…）…；\nc33（…）…；\nc34（…）…".
    pub(super) fn nmk_spec_edit_note(&self, index: usize, node: &NmkRequirement) -> Option<String> {
        let state = &self.slots[index].data.nmk;
        let notes: Vec<String> = state
            .changes
            .iter()
            .filter(|(_, change)| !change.accepted() && change.landed_at.is_none())
            .filter(|(_, change)| {
                change.target() == node.id
                    || self
                        .nmk_upper_nodes(index, change.target())
                        .contains(&node.id)
            })
            .filter_map(|(id, change)| {
                let plan = change.plan_round();
                change.plan_specs.get(&plan)?;
                Some(self.nmk_spec_edit_line(index, node, id, change, plan))
            })
            .collect();
        (!notes.is_empty()).then(|| notes.join("；\n"))
    }

    /// One change of [`Self::nmk_spec_edit_note`]: its repository and K, the decision answers
    /// that reached (or will reach) its K, and who sends the amend: the editing N when the
    /// change is its own, else the change's N after a `notify`.
    /// Example: c34 of the api step, edited by the bftc task N, k3 has d28 -> "c34（orbit-api）
    /// 正由 k3 按 plan 0 的规格快照开发；d28 的答复已经到 K（plan 0 的规格依据）；文档里除这些答复
    /// 之外的改动不会到 K；要 K 按它们做，告诉 c34 的 N（…）…"; k3 held for d28 and c40 with d28
    /// answered -> "…；d28 的答复将随放行到 K；…" (its hold is not released yet).
    fn nmk_spec_edit_line(
        &self,
        index: usize,
        node: &NmkRequirement,
        id: &str,
        change: &NmkChange,
        plan: u64,
    ) -> String {
        let state = &self.slots[index].data.nmk;
        let workers = change.current_workers().join("、");
        let repo = self
            .nmk_requirement(index, change.target())
            .map(|step| {
                step.spec_id
                    .split('#')
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "工作区仓库".to_owned());
        let mut note = format!("{id}（{repo}）正由 {workers} 按 plan {plan} 的规格快照开发");
        // A decision a live hold waits for reaches its K only with that hold's release, even
        // when it is already answered (and in the plan basis); the others in the basis already
        // reached their K.
        let held: Vec<&str> = change
            .blocks
            .iter()
            .flat_map(|block| &block.waits_for)
            .filter_map(|target| match target {
                WaitTarget::Decision(decision)
                    if state.decisions.get(decision).is_some_and(|decision| {
                        decision.pending() || decision.answer.is_some()
                    }) =>
                {
                    Some(decision.as_str())
                }
                _ => None,
            })
            .collect();
        let received: Vec<&str> = change
            .plan_basis_answers(plan)
            .into_iter()
            .filter(|(_, answer)| {
                // Its K's hold still waits for it: not released, so not received.
                let hold = crate::nmk_block::BlockedAction::Work {
                    agent: answer.worker.clone(),
                };
                let target = WaitTarget::Decision(answer.decision.clone());
                !change
                    .blocks
                    .iter()
                    .any(|block| block.action == hold && block.waits_for.contains(&target))
            })
            .map(|(_, answer)| answer.decision.as_str())
            .collect();
        if !received.is_empty() {
            note.push_str(&format!(
                "；{} 的答复已经到 K（plan {plan} 的规格依据）",
                received.join("、")
            ));
        }
        let mut waiting = held;
        waiting.dedup();
        if !waiting.is_empty() {
            note.push_str(&format!("；{} 的答复将随放行到 K", waiting.join("、")));
        }
        let (others, it) = if received.is_empty() && waiting.is_empty() {
            ("这次改动不会到 K", "它")
        } else {
            ("文档里除这些答复之外的改动不会到 K", "它们")
        };
        let amend = if change.source_n == node.id {
            format!(
                "要 K 按{it}做，和用户确认后发 `gsdv nmk amend {id} TEXT`（开启新 plan，新 plan 带新快照）"
            )
        } else {
            let owner = self
                .nmk_requirement(index, &change.source_n)
                .map_or(change.source_n.as_str(), |owner| owner.path.as_str());
            format!(
                "要 K 按{it}做，告诉 {id} 的 N（{owner}，`gsdv nmk notify`），由它和用户确认后发 `gsdv nmk amend {id} TEXT`（开启新 plan，新 plan 带新快照）"
            )
        };
        note.push_str(&format!("；{others}；{amend}"));
        note
    }
}
