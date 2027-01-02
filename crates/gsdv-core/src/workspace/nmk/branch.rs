//! `gsdv nmk branch [NODE [BRANCH [--from BASE] | --unset]]` (the main dialogue or an N, when
//! the user asks): gsdv owns each repository's branch, which has its documents and its code, and a
//! step's own one for its code ([`crate::nmk_target::TargetBranches`] in the ledger); documents do not hold
//! them. Setting one looks the branch up in its repository first, off the drain.
use super::cmd::{Caller, Later, Out, refuse};
use super::*;
use crate::spec_graph::NodeKind;
use serde_json::{Value, json};

/// A target branch to set, captured for the lookup in its repository.
pub struct BranchJob {
    /// Who asked, e.g. "n1".
    by: String,
    /// Absolute repository path, e.g. /w/svc/a.
    repo: PathBuf,
    /// The repository, workspace-relative, e.g. "svc/a" ("" for the root repository).
    rel: PathBuf,
    /// Repository name for the reply, e.g. "a".
    name: String,
    /// The step's graph ID when the setting is the step's own.
    step: Option<String>,
    /// The branch, e.g. "release/1.0".
    branch: String,
    /// Base a missing branch is created from (`--from`), e.g. "main".
    from: Option<String>,
}

/// The lookup of a [`BranchJob`], handed back to the drain.
pub struct BranchChecked {
    /// The setting asked for.
    job: BranchJob,
    /// Whether the branch is there, locally or on origin; Err when the lookup failed.
    found: Result<bool, String>,
    /// The base it was just created from (`--from`), e.g. Some("main").
    created: Option<String>,
    /// The caller waiting for the answer.
    later: Later,
}

impl WorkspaceRuntime {
    /// What `branch NODE` names: (repository, its name, the step's graph ID for a step).
    /// Example: "shop" -> ("", "shop", None); "shop#aaaaaa" -> ("", "shop", Some("shop#p001/
    /// t001/aaaaaa")); "shop#p001" -> Err (a project has no target branch of its own).
    fn nmk_branch_node(
        &self,
        index: usize,
        text: &str,
    ) -> Result<(PathBuf, String, Option<String>), String> {
        let facts = self.nmk_facts(index);
        if text.contains('#') {
            let at = facts
                .graph
                .resolve(&facts.repos, text)
                .map_err(|error| format!("{text}：{error}"))?;
            let node = &facts.graph.nodes[at];
            if node.kind != NodeKind::Step {
                return Err(format!(
                    "{text} 不是 step：目标分支按仓库设（`branch 仓库名 分支`），单个 step 可以另设（`branch 仓库名#stepid 分支`）"
                ));
            }
            let name = facts
                .repos
                .by_rel(&node.repo)
                .map(|repo| repo.name.clone())
                .unwrap_or_default();
            return Ok((node.repo.clone(), name, Some(node.id.clone())));
        }
        let repo = facts
            .repos
            .by_name(text)
            .map_err(|error| error.to_string())?;
        Ok((repo.rel.clone(), repo.name.clone(), None))
    }

    /// The branch work on a repository (or a step of it) lands in now, and gsdv's own setting.
    /// Example: ("svc/a", None) set to release/1.0 -> {"branch": "release/1.0", "set":
    /// "release/1.0"}; not set -> {"branch": null, "set": null}.
    fn nmk_branch_json(&self, index: usize, rel: &Path, name: &str, step: Option<&str>) -> Value {
        let facts = self.nmk_facts(index);
        let repo_branch = facts.spec_branches.get(rel).cloned();
        let Ok(ledger) = self.nmk_ledger(index) else {
            return json!({"repo": name});
        };
        let branches = &ledger.branches;
        match step {
            Some(step) => {
                let set = branches.steps.get(step);
                let repo_set = branches.repos.get(rel).cloned().or(repo_branch);
                json!({"repo": name, "step": step, "branch": set.cloned().or(repo_set), "set": set})
            }
            None => {
                let set = branches.repos.get(rel);
                json!({"repo": name, "rel": rel, "branch": set.cloned().or(repo_branch), "set": set})
            }
        }
    }

    /// `branch …`: list every repository's target branch and the steps set on their own, show
    /// one, drop one setting, or set one (looked up in its repository first).
    /// Example: (n1, "shop", "release/1.0") -> looked up, then set; (n1, None) -> the list.
    pub(super) fn nmk_branch(
        &mut self,
        caller: &Caller,
        node: Option<&str>,
        branch: Option<&str>,
        unset: bool,
        from: Option<&str>,
        later: Later,
    ) {
        let index = caller.index;
        let Some(text) = node else {
            let facts = self.nmk_facts(index);
            let repos: Vec<Value> = facts
                .repos
                .list
                .iter()
                .map(|repo| self.nmk_branch_json(index, &repo.rel, &repo.name, None))
                .collect();
            let steps = self
                .nmk_ledger(index)
                .map(|ledger| ledger.branches.steps.clone())
                .unwrap_or_default();
            return self.nmk_finish(
                later,
                Ok(branch_out(json!({"repos": repos, "steps": steps}))),
            );
        };
        let (rel, name, step) = match self.nmk_branch_node(index, text) {
            Ok(found) => found,
            Err(error) => return self.nmk_finish(later, Err(refuse(error))),
        };
        if unset {
            let handled = self
                .nmk_ledger_mut(index)
                .map_err(refuse)
                .map(|ledger| match &step {
                    Some(step) => ledger.branches.steps.remove(step),
                    None => ledger.unset_branch(&rel),
                });
            let handled = handled.map(|dropped| {
                (self.present)(Presentation::Refresh(self.slots[index].data.path.clone()));
                let mut value = self.nmk_branch_json(index, &rel, &name, step.as_deref());
                value["unset"] = json!(dropped);
                branch_out(value)
            });
            return self.nmk_finish(later, handled);
        }
        let Some(branch) = branch else {
            let value = self.nmk_branch_json(index, &rel, &name, step.as_deref());
            return self.nmk_finish(later, Ok(branch_out(value)));
        };
        if !crate::nmk_target::valid_name(branch) {
            return self.nmk_finish(later, Err(refuse(format!("{branch} 不是合法的分支名"))));
        }
        // A step's own branch says nothing about its documents: those need the repository's.
        if step.is_some()
            && let Err(error) = self.nmk_spec_branch(index, &rel)
        {
            return self.nmk_finish(later, Err(refuse(error)));
        }
        let job = BranchJob {
            by: caller.agent.clone(),
            repo: self.nmk_repo_path(index, &rel),
            rel,
            name,
            step,
            branch: branch.to_owned(),
            from: from.map(str::to_owned),
        };
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let mut created = None;
            let mut found = crate::nmk_target::exists(&job.repo, &job.branch)
                .await
                .map_err(|error| error.to_string());
            // A new branch the user named: created from its base, nothing checked out.
            if let (Ok(false), Some(base)) = (&found, &job.from) {
                found = match crate::nmk_target::create_from(&job.repo, &job.branch, base).await {
                    Ok(_) => {
                        created = Some(base.clone());
                        Ok(true)
                    }
                    Err(error) => Err(error.to_string()),
                };
            }
            (tx)(RuntimeEvent::Spec(
                super::spec_event::SpecEvent::BranchChecked(Box::new(BranchChecked {
                    job,
                    found,
                    created,
                    later,
                })),
            ));
        });
    }

    /// Set a looked-up branch, reload the specs (the repository's spec branch follows it) and
    /// answer. Example: shop -> release/1.0 found -> {"repo": "shop", "branch": "release/1.0",
    /// "previous": "main", …}; not found -> "shop 里本地和 origin 都没有分支 release/9 …".
    pub(super) fn nmk_branch_checked(&mut self, checked: BranchChecked) {
        let BranchChecked {
            job,
            found,
            created,
            later,
        } = checked;
        let handled = self
            .nmk_branch_apply(later.path(), &job, found)
            .map(|mut value| {
                if let Some(base) = created {
                    value["created_from"] = json!(base);
                }
                branch_out(value)
            });
        self.nmk_finish(later, handled.map_err(refuse));
    }

    /// The setting part of [`Self::nmk_branch_checked`].
    fn nmk_branch_apply(
        &mut self,
        workspace: &Path,
        job: &BranchJob,
        found: Result<bool, String>,
    ) -> Result<Value, String> {
        match found {
            Ok(true) => {}
            Ok(false) => {
                return Err(format!(
                    "{} 里本地和 origin 都没有分支 {}；用户要新开这个分支时加 `--from <基线>`（如 main）",
                    job.name, job.branch
                ));
            }
            Err(error) => return Err(error),
        }
        let index = self
            .slot_index_by_path(workspace)
            .ok_or("the workspace is closed")?;
        let before = self.nmk_branch_json(index, &job.rel, &job.name, job.step.as_deref());
        let home = self.nmk_spec_branch(index, &job.rel).unwrap_or_default();
        let branches = &mut self.nmk_ledger_mut(index)?.branches;
        match &job.step {
            Some(step) => branches.steps.insert(step.clone(), job.branch.clone()),
            None => branches.repos.insert(job.rel.clone(), job.branch.clone()),
        };
        (self.present)(Presentation::Refresh(workspace.to_path_buf()));
        let next = match &job.step {
            Some(_) if home != job.branch => format!(
                "只有这个 step 的代码从 {0} 切出、合入 {0}；它的文档仍写在 {1} 的分支 {home} 上。文档也该在 {0} 上就改设仓库：`gsdv nmk branch {1} {0}`。已切出的变更不变",
                job.branch, job.name
            ),
            Some(_) => format!(
                "这个 step 之后切出的变更从 {0} 切出、合入 {0}；已切出的变更不变",
                job.branch
            ),
            None => {
                let mut next = format!(
                    "{} 的文档从现在起写在 {1} 上，之后切出的变更从 {1} 切出、合入 {1}（单独设过的 step 除外）；已切出的变更不变",
                    job.name, job.branch
                );
                if !home.is_empty() && home != job.branch {
                    next.push_str(&format!(
                        "。{home} 上的文档不会自己搬过来：{} 上没有的，先搬过去",
                        job.branch
                    ));
                }
                next
            }
        };
        Ok(
            json!({"repo": job.name, "step": job.step, "branch": job.branch,
            "previous": before["branch"], "by": job.by, "next": next}),
        )
    }
}

/// A `branch` reply as text and JSON, e.g. {"repo": "shop", "branch": "release/1.0", "next":
/// "…"} -> "shop：release/1.0\n…".
fn branch_out(value: Value) -> Out {
    let line = |value: &Value| {
        let what = match value["step"].as_str() {
            Some(step) => step.to_owned(),
            None => value["repo"].as_str().unwrap_or_default().to_owned(),
        };
        let branch = value["branch"]
            .as_str()
            .unwrap_or("（还没定：不写文档，不开工）");
        let own = if value["set"].is_string() {
            "（gsdv 设置）"
        } else {
            ""
        };
        format!("{what}：{branch}{own}")
    };
    let mut lines = Vec::new();
    match value["repos"].as_array() {
        Some(repos) => {
            lines.extend(repos.iter().map(line));
            for (step, branch) in value["steps"].as_object().into_iter().flatten() {
                lines.push(format!(
                    "{step}：{}（step 单独设置）",
                    branch.as_str().unwrap_or_default()
                ));
            }
        }
        None => {
            lines.push(line(&value));
            if let Some(dropped) = value["unset"].as_str() {
                lines.push(format!("已去掉设置 {dropped}"));
            }
            if let Some(base) = value["created_from"].as_str() {
                lines.push(format!("从 {base} 新建了这个分支"));
            }
            if let Some(next) = value["next"].as_str() {
                lines.push(next.to_owned());
            }
        }
    }
    Out {
        text: lines.join("\n"),
        json: value,
    }
}
