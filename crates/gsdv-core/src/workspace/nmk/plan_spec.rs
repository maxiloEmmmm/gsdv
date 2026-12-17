//! The spec a plan works from (O-54): each dispatch records the commit of the step's spec
//! branch that gsdv had loaded (`SpecFacts::spec_heads`), and the commit of every repository
//! holding a coordination node whose References reach the step, walked up (O-59); the K reads
//! the step and those nodes from these commits, never from the latest spec checkout. N's later
//! edits reach the K with its next assignment; standing facts (`gsdv nmk fact`) reach it at
//! once; an amend (a new plan) is only for an edit that voids the expected result of a case. A
//! decision answer the K received with its release joins the basis too (O-58): plan basis =
//! snapshot + amendments sent up to the plan + those answers. The ledger records are the
//! change's `plan_specs` and `plan_answers`; this module derives everything else (show,
//! assignment line, N's hint) from them.
use super::upper::Via;
use super::*;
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

    /// Record the plan's snapshot at each dispatch (O-54): a redispatch of the same plan after
    /// N edited the step carries the edit. A new record also gets its keep-alive refs (O-66),
    /// written in the background: the only writer of `refs/nmk/snap/<change>/<plan>/…`.
    /// Example: c31 plan 0 dispatched at spec 3f2a -> plan_specs {0: 3f2a} and
    /// refs/nmk/snap/c31/0/<repo-key> -> 3f2a; N edits, M redispatches plan 0 -> {0: 9c1d}.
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
            "rule": "This plan works from: the step at this spec commit, the coordination nodes in `references` (each at its own repository's commit), the amendments sent up to it, and the decision answers in `decisions` (they reached you when gsdv released your wait on them; a later amend overrides them). Do not read the latest spec checkout: N's later edits reach you with your next assignment, standing facts as `[约定更新]` lines at once, and an amend (a new plan) only when an edit voids a case.",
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
        line.push_str(" Work from this snapshot, the amendments sent up to this plan and these decision answers, not from the latest spec checkout: edits N makes later reach you with your next assignment, standing facts as `[约定更新]` lines at once, and an amend (a new plan) only when an edit voids a case.");
        line
    }

    /// What N is told when it edits a node that a change in development works from (O-54,
    /// O-59): the changes whose step is the node, below it in its tree, or below it through
    /// References (in any repository), each with its repository and K: the K reads the edit at
    /// its next dispatch. None when no such change is in development.
    /// Example: the bftc task N edits the contract while k2 works on c32 -> "c32（orbit-common）
    /// 正由 k2 开发：这次改动不打断它，K 会在下次派工读到；只有它让某条 case 的预期结果作废时才告诉
    /// c32 的 N（…）…；\nc33（…）…".
    pub(super) fn nmk_spec_edit_note(&self, index: usize, node: &NmkRequirement) -> Option<String> {
        let state = &self.slots[index].data.nmk;
        let notes: Vec<String> = state
            .changes
            .iter()
            .filter(|(_, change)| change.open())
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

    /// One change of [`Self::nmk_spec_edit_note`]: its repository and K, that the edit does not
    /// interrupt the K (it reads it with its next assignment, whose dispatch records the spec
    /// anew), and the one case for an amend: the edit voids the expected result of a case. The
    /// editing N sends it for its own change, else the change's N after a `notify`.
    /// Example: c3 of the editing step N, k1 on it -> "c3（shop-api）正由 k1 开发：这次改动不打断
    /// 它，K 会在下次派工读到；只有它让某条 case 的预期结果作废时才 `gsdv nmk amend c3
    /// --invalidates \"<case 标题>\" TEXT`；测试机、账号、临时配置、授权用 `gsdv nmk fact`".
    fn nmk_spec_edit_line(
        &self,
        index: usize,
        node: &NmkRequirement,
        id: &str,
        change: &NmkChange,
        _plan: u64,
    ) -> String {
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
        let amend = format!("`gsdv nmk amend {id} --invalidates \"<case 标题>\" TEXT`");
        let who = if change.source_n == node.id {
            amend
        } else {
            let owner = self
                .nmk_requirement(index, &change.source_n)
                .map_or(change.source_n.as_str(), |owner| owner.path.as_str());
            format!("告诉 {id} 的 N（{owner}，`gsdv nmk notify`），由它 {amend}")
        };
        format!(
            "{id}（{repo}）正由 {workers} 开发：这次改动不打断它，K 会在下次派工读到；只有它让某条 case 的预期结果作废时才{who}；测试机、账号、临时配置、授权用 `gsdv nmk fact`（立即送到 K）"
        )
    }
}
