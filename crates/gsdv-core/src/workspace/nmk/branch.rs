//! Target branches in the runtime: gsdv owns each repository's target branch (also its spec
//! branch) and a step's own one (`NmkState::branches`); documents do not hold them. Writers:
//! `gsdv nmk branch` (an N, when the user asks) and the import of `目标分支：` lines left in
//! older documents, which fills only what is not set. Once the git check passed, gsdv removes
//! those lines with one spec commit per repository, shown in the doc-change feed.
use super::result::Handled;
use super::*;
use crate::nmk_doc_change::{Growth, NewDocChange, chars};
use crate::nmk_journal::{NmkEvent, record};
use crate::nmk_model::{NmkRole, WORKSPACE_N};
use crate::nmk_socket::Reply;
use crate::spec_graph::NodeKind;
use crate::spec_source::Checkout;
use crate::workflow_load::SpecSource;
use crate::workspace_repos::RepoLookupError;
use serde_json::{Value, json};

/// Author of the feed row of gsdv's own spec commit.
const GSDV: &str = "gsdv";

/// Subject of the commit removing `目标分支：` lines.
const STRIP_MESSAGE: &str = "spec(gsdv): 目标分支改由 gsdv 设置";

/// A target branch an N sets, captured for the lookup in its repository.
pub struct BranchJob {
    /// Workspace of the setting.
    workspace: PathBuf,
    /// The N that asked, e.g. "n-root-r001".
    actor: String,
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
    /// Base a missing branch is created from (`--from`), e.g. "wycx/main".
    from: Option<String>,
}

/// The lookup of a [`BranchJob`], handed back to the drain.
pub struct BranchChecked {
    /// The setting asked for.
    job: BranchJob,
    /// Whether the branch is there, locally or on origin; Err when git failed.
    found: Result<bool, String>,
    /// The base it was just created from (`--from`), e.g. Some("wycx/main").
    created: Option<String>,
    /// The command as journaled.
    command: Value,
    /// The caller waiting for the answer.
    reply: tokio::sync::oneshot::Sender<Reply>,
}

/// gsdv's commit removing a repository's `目标分支：` lines, handed back to the drain.
pub struct BranchStripped {
    /// Workspace of the repository.
    workspace: PathBuf,
    /// The repository, workspace-relative.
    rel: PathBuf,
    /// Its name, the feed row's label.
    name: String,
    /// The commit; None when no line was left; Err why it could not be made.
    result: Result<Option<Stripped>, String>,
}

/// A commit that removed `目标分支：` lines.
struct Stripped {
    /// The spec commit, e.g. "3f2a…".
    commit: String,
    /// Documents it rewrote, repository-relative.
    paths: Vec<String>,
    /// Characters it added (negative: removed), e.g. -12.
    added: i64,
}

/// Remove every `目标分支：` line from the spec documents on `branch` in one commit, moving the
/// branch (the directory follows when it is on it) and the spec checkout; None when there was
/// none; one spec write at a time with the Ns' ([`super::spec::SPEC_WRITES`]).
/// Example: main whose root.md has `目标分支：main` -> Some(commit rewriting that file).
async fn strip(repo: &Path, branch: &str, checkout: &Checkout) -> anyhow::Result<Option<Stripped>> {
    let _writing = super::spec::SPEC_WRITES.lock().await;
    let docs = format!("{}/", crate::workflow::GSDV_SPEC_DIR);
    for _ in 0..4 {
        let Some(old) = crate::nmk_trunk::branch_head(repo, branch).await? else {
            return Ok(None);
        };
        let mut files = Vec::new();
        let mut added = 0;
        for path in super::spec::tree_paths(repo, &old).await? {
            if !path.starts_with(&docs) || !path.ends_with(".md") {
                continue;
            }
            let text = super::spec::blob(repo, &old, &path).await;
            if let Some(next) = crate::spec_branch_line::strip(&text) {
                added += chars(&next) - chars(&text);
                files.push((path, next.into_bytes()));
            }
        }
        if files.is_empty() {
            return Ok(None);
        }
        let new = crate::spec_source::commit_files(repo, &old, &files, &[], STRIP_MESSAGE).await?;
        match crate::nmk_trunk::advance(repo, branch, &old, &new).await? {
            crate::nmk_trunk::Advanced::Done => {
                if checkout.current().await.is_some()
                    && let Err(error) = crate::spec_source::sync(repo, checkout, branch).await
                {
                    log::warn!("spec checkout sync after {new} failed: {error:#}");
                }
                return Ok(Some(Stripped {
                    commit: new,
                    paths: files.into_iter().map(|(path, _)| path).collect(),
                    added,
                }));
            }
            crate::nmk_trunk::Advanced::Overlap { checkout, paths } => anyhow::bail!(
                "uncommitted edits in {} block removing the 目标分支 lines: {}",
                checkout.display(),
                paths.join(", ")
            ),
            crate::nmk_trunk::Advanced::Moved(_) => continue,
        }
    }
    anyhow::bail!("{branch} kept moving while removing the 目标分支 lines")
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
        let repo = facts.repos.by_name(text).map_err(|error| match error {
            RepoLookupError::Unknown(_) => {
                (self.present)(Presentation::Rescan(self.slots[index].data.path.clone()));
                format!("{error}：已重新扫描仓库，扫描完成后重试")
            }
            other => other.to_string(),
        })?;
        Ok((repo.rel.clone(), repo.name.clone(), None))
    }

    /// The branch work on a repository (or a step of it) lands in now, and gsdv's own setting
    /// for it. Example: ("svc/a", None) set to release/1.0 -> {"branch": "release/1.0", "set":
    /// "release/1.0"}; not set, origin/HEAD main -> {"branch": "main", "set": null}.
    fn nmk_branch_json(&self, index: usize, rel: &Path, name: &str, step: Option<&str>) -> Value {
        let branches = &self.slots[index].data.nmk.branches;
        let facts = self.nmk_facts(index);
        let repo_branch = facts.spec_branches.get(rel);
        match step {
            Some(step) => {
                let set = branches.steps.get(step);
                json!({"repo": name, "step": step, "branch": set.or(repo_branch), "set": set})
            }
            None => json!({"repo": name, "rel": rel, "branch": repo_branch,
                "set": branches.repos.get(rel), "origin_head": facts.origin_heads.get(rel)}),
        }
    }

    /// `gsdv nmk branch [NODE [BRANCH | --unset]]` (an N): list every repository's target
    /// branch and the steps set on their own, show one, drop one setting, or set one (looked up
    /// in its repository first, [`Self::nmk_branch_spawn`]).
    /// Example: (n-ws, "shop", "release/1.0") -> Handled::Branch; (k1, …) -> Err.
    pub(super) fn nmk_branch_command(
        &mut self,
        index: usize,
        actor: &str,
        node: Option<&str>,
        branch: Option<&str>,
        unset: bool,
        from: Option<&str>,
    ) -> Result<Handled, String> {
        if actor != WORKSPACE_N && NmkRole::of(actor) != Some(NmkRole::N) {
            return Err("only an N changes a target branch, when the user asks".into());
        }
        let Some(text) = node else {
            let facts = self.nmk_facts(index);
            let repos: Vec<Value> = facts
                .repos
                .list
                .iter()
                .map(|repo| self.nmk_branch_json(index, &repo.rel, &repo.name, None))
                .collect();
            let steps = &self.slots[index].data.nmk.branches.steps;
            return Ok(Handled::Now(Ok(json!({"repos": repos, "steps": steps}))));
        };
        let (rel, name, step) = self.nmk_branch_node(index, text)?;
        if unset {
            let branches = &mut self.slots[index].data.nmk.branches;
            let dropped = match &step {
                Some(step) => branches.steps.remove(step),
                None => branches.repos.remove(&rel),
            };
            if dropped.is_some() {
                self.mark_workspace_store_dirty();
                let path = self.slots[index].data.path.clone();
                record(
                    &path,
                    NmkEvent::Branch,
                    json!({"op": "unset", "by": actor, "repo": rel, "step": step, "was": dropped}),
                );
                (self.present)(Presentation::Refresh(path));
            }
            let mut reply = self.nmk_branch_json(index, &rel, &name, step.as_deref());
            reply["unset"] = json!(dropped);
            return Ok(Handled::Now(Ok(reply)));
        }
        let Some(branch) = branch else {
            return Ok(Handled::Now(Ok(self.nmk_branch_json(
                index,
                &rel,
                &name,
                step.as_deref(),
            ))));
        };
        if !crate::nmk_target::valid_name(branch) {
            return Err(format!("{branch} 不是合法的分支名"));
        }
        Ok(Handled::Branch(BranchJob {
            workspace: self.slots[index].data.path.clone(),
            actor: actor.to_owned(),
            repo: self.nmk_repo_path(index, &rel),
            rel,
            name,
            step,
            branch: branch.to_owned(),
            from: from.map(str::to_owned),
        }))
    }

    /// Look the branch up in its repository in the background; [`Self::nmk_branch_checked`]
    /// answers. Example: release/1.0 only on origin -> found.
    pub(super) fn nmk_branch_spawn(
        &self,
        job: BranchJob,
        command: Value,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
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
            (tx)(RuntimeEvent::BranchChecked(Box::new(BranchChecked {
                job,
                found,
                created,
                command,
                reply,
            })));
        });
    }

    /// Set a looked-up branch (the only writer besides the import), reload the specs (the
    /// repository's spec branch follows it) and answer; journaled like any command.
    /// Example: shop -> release/1.0 found -> {"repo":"shop","branch":"release/1.0","previous":
    /// "main",…}; not found -> Err("shop 里本地和 origin 都没有分支 release/9").
    pub(super) fn nmk_branch_checked(&mut self, checked: BranchChecked) {
        let BranchChecked {
            job,
            found,
            created,
            command,
            reply,
        } = checked;
        let result = self.nmk_branch_apply(&job, found).map(|mut reply| {
            if let Some(base) = created {
                reply["created_from"] = json!(base);
            }
            reply
        });
        record(
            &job.workspace,
            NmkEvent::Cmd,
            json!({"agent": job.actor, "command": command, "ok": result.is_ok(),
                "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
        );
        let _ = reply.send(result);
    }

    /// The setting part of [`Self::nmk_branch_checked`].
    fn nmk_branch_apply(&mut self, job: &BranchJob, found: Result<bool, String>) -> Reply {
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
            .slot_index_by_path(&job.workspace)
            .ok_or("the workspace is closed")?;
        let before = self.nmk_branch_json(index, &job.rel, &job.name, job.step.as_deref());
        let branches = &mut self.slots[index].data.nmk.branches;
        match &job.step {
            Some(step) => branches.steps.insert(step.clone(), job.branch.clone()),
            None => branches.repos.insert(job.rel.clone(), job.branch.clone()),
        };
        self.mark_workspace_store_dirty();
        record(
            &job.workspace,
            NmkEvent::Branch,
            json!({"op": "set", "by": job.actor, "repo": job.rel, "step": job.step,
                "branch": job.branch}),
        );
        (self.present)(Presentation::Refresh(job.workspace.clone()));
        let next = match &job.step {
            Some(_) => format!(
                "这个 step 之后切出的变更从 {} 切出、合入 {}；已切出的变更不变",
                job.branch, job.branch
            ),
            None => format!(
                "{} 之后切出的变更从 {} 切出、合入 {}（单独设过的 step 除外），它的规格分支也是 {}；已切出的变更不变",
                job.name, job.branch, job.branch, job.branch
            ),
        };
        Ok(
            json!({"repo": job.name, "step": job.step, "branch": job.branch,
            "previous": before["branch"], "next": next}),
        )
    }

    /// After a workflow load (and once the git check passed): import the `目标分支：` lines left
    /// in the documents into gsdv's settings where nothing is set, then remove them with one
    /// spec commit per repository read from its spec branch (once per process each).
    /// Example: shop's root.md says `目标分支：release/1.0`, nothing set -> set shop to
    /// release/1.0 and commit the root.md without the line on release/1.0.
    pub fn nmk_branch_migrate(&mut self, path: &Path) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let facts = self.nmk_facts(index);
        if !facts.loaded {
            return;
        }
        let branches = &mut self.slots[index].data.nmk.branches;
        let before = branches.clone();
        if branches.import(
            &facts.graph.legacy_repo_branches,
            &facts.graph.legacy_step_branches,
        ) > 0
        {
            let repos: BTreeMap<_, _> = branches
                .repos
                .iter()
                .filter(|(rel, _)| !before.repos.contains_key(*rel))
                .collect();
            let steps: BTreeMap<_, _> = branches
                .steps
                .iter()
                .filter(|(step, _)| !before.steps.contains_key(*step))
                .collect();
            record(
                path,
                NmkEvent::Branch,
                json!({"op": "import", "repos": repos, "steps": steps}),
            );
            self.mark_workspace_store_dirty();
        }
        // The documents are rewritten only in a workspace whose NMK engine passed its git check.
        let Some(view) = self.slots[index].nmk.as_mut().filter(|view| view.git_ready) else {
            return;
        };
        let mut jobs = Vec::new();
        for rel in &facts.graph.legacy_repos {
            let Some(SpecSource::Checkout { checkout, branch }) = facts.sources.get(rel) else {
                continue;
            };
            if !view.branch_strips.insert(rel.clone()) {
                continue;
            }
            let name = facts
                .repos
                .by_rel(rel)
                .map(|repo| repo.name.clone())
                .unwrap_or_default();
            jobs.push((rel.clone(), name, checkout.clone(), branch.clone()));
        }
        for (rel, name, checkout, branch) in jobs {
            let repo = self.nmk_repo_path(index, &rel);
            let tx = self.app_event_tx.clone();
            let workspace = path.to_path_buf();
            crate::task::spawn_on(&self.background_runtime, async move {
                let result = strip(&repo, &branch, &checkout)
                    .await
                    .map_err(|error| format!("{error:#}"));
                (tx)(RuntimeEvent::BranchStripped(Box::new(BranchStripped {
                    workspace,
                    rel,
                    name,
                    result,
                })));
            });
        }
    }

    /// gsdv's removal commit finished: a feed row (author gsdv, the fixed reason) and a reload;
    /// a failure is logged and not retried until gsdv restarts.
    /// Example: shop root.md rewritten at 3f2a -> feed row 「shop：目标分支改由 gsdv 设置，不再写在
    /// 文档里」.
    pub(super) fn nmk_branch_stripped(&mut self, stripped: BranchStripped) {
        let BranchStripped {
            workspace,
            rel,
            name,
            result,
        } = stripped;
        let Some(index) = self.slot_index_by_path(&workspace) else {
            return;
        };
        let done = match result {
            Ok(done) => done,
            Err(error) => {
                log::warn!(
                    "NMK could not remove the 目标分支 lines of {}: {error}",
                    rel.display()
                );
                record(
                    &workspace,
                    NmkEvent::Branch,
                    json!({"op": "strip", "repo": rel, "error": error}),
                );
                return;
            }
        };
        if let Some(view) = self.slots[index].nmk.as_mut() {
            view.branch_strips.remove(&rel);
        }
        let Some(done) = done else {
            return;
        };
        record(
            &workspace,
            NmkEvent::Branch,
            json!({"op": "strip", "repo": rel, "commit": done.commit, "paths": done.paths}),
        );
        let row = NewDocChange {
            n: GSDV.to_owned(),
            label: name,
            repo: rel,
            commit: done.commit,
            paths: done.paths,
            why: crate::spec_branch_line::STRIP_WHY.to_owned(),
            growth: Growth {
                said: 0,
                added: done.added,
                steps: 0,
            },
        };
        self.slots[index]
            .data
            .nmk
            .record_doc_change(row, crate::file_sink::now_ms());
        self.mark_nmk_topology_dirty(index);
        (self.present)(Presentation::Refresh(workspace));
    }
}
