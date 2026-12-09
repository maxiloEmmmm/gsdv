//! Apply scoped requirement changes on the Git trunk.

use super::*;
use crate::nmk_socket::Reply;
use crate::{nmk_git, nmk_spec, nmk_trunk, nmk_worktree};
use serde_json::json;

/// Inputs captured before dispatching a spec edit to the background runtime.
pub struct Job {
    /// Shared workspace.
    workspace: PathBuf,
    /// Main branch selected by NMK.
    trunk: String,
    /// Authorized requirement document and scope.
    node: crate::nmk_model::NmkRequirement,
    /// Existing ledger IDs reserved in document fragments.
    ids: BTreeSet<String>,
    /// Requested document operation.
    edit: nmk_spec::Edit,
}

/// Update one document against the latest trunk, e.g. return a commit and generated step ID.
async fn commit(job: Job) -> anyhow::Result<serde_json::Value> {
    let repo = nmk_worktree::repo_root(&job.workspace)
        .await
        .ok_or_else(|| anyhow::anyhow!("workspace repository disappeared"))?;
    let prefix = job.workspace.strip_prefix(&repo)?;
    let document = prefix.join(&job.node.document);
    let document_arg = document
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("document path is not UTF-8"))?;
    for _ in 0..4 {
        let old = nmk_trunk::branch_head(&repo, &job.trunk)
            .await?
            .ok_or_else(|| anyhow::anyhow!("missing NMK trunk"))?;
        let names =
            nmk_git::git_raw(&repo, &["ls-tree", "-r", "--name-only", "-z", &old], &[]).await?;
        let paths: BTreeSet<String> = names
            .split(|byte| *byte == 0)
            .filter_map(|name| std::str::from_utf8(name).ok())
            .map(str::to_owned)
            .collect();
        let text = if !paths.contains(document_arg)
            && job.node.kind == data::WorkflowAgentTargetKind::Repo
            && job.node.document == crate::workflow::new_workflow_root(&job.workspace).root_path
        {
            // A concurrent init, including an uncommitted root, owns the sole root slot.
            let (spec_dir, _) = document_arg
                .rsplit_once('/')
                .expect("workspace-relative root document");
            let local = nmk_git::git_raw(
                &repo,
                &[
                    "--literal-pathspecs",
                    "ls-files",
                    "--cached",
                    "--others",
                    "-z",
                    "--",
                    spec_dir,
                ],
                &[],
            )
            .await?;
            let local_paths = local
                .split(|&b| b == 0)
                .filter_map(|path| std::str::from_utf8(path).ok());
            if paths
                .iter()
                .map(String::as_str)
                .chain(local_paths)
                .any(|name| {
                    let path = Path::new(name);
                    path.parent() == document.parent()
                        && (crate::workflow::is_repo_root_path(path) || path.ends_with("root.md"))
                })
            {
                anyhow::bail!("a workflow root already exists; use the existing root");
            }
            String::new()
        } else {
            let raw =
                nmk_git::git_raw(&repo, &["show", &format!("{old}:{document_arg}")], &[]).await?;
            String::from_utf8(raw)?
        };
        let (next, node, unticked) = nmk_spec::edit(&text, &job.node, &job.edit, &job.ids, &paths)?;
        if next == text {
            return Ok(json!({"node": node, "changed": false}));
        }
        let summary = match &job.edit {
            nmk_spec::Edit::Replace { new, .. } => new
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("update requirements"),
            nmk_spec::Edit::AddStep { title, .. } => title,
        };
        let message = format!(
            "spec({node}): {}",
            summary.trim().chars().take(100).collect::<String>()
        );
        let new =
            nmk_trunk::commit_document(&repo, &old, &document, next.into_bytes(), &message).await?;
        match nmk_trunk::advance(&repo, &job.trunk, &old, &new).await? {
            nmk_trunk::Advanced::Done => {
                return Ok(json!({"node": node, "commit": new, "unticked": unticked}));
            }
            nmk_trunk::Advanced::Overlap(paths) => anyhow::bail!(
                "uncommitted edits block this spec update: {}",
                paths.join(", ")
            ),
            nmk_trunk::Advanced::Held(path) => {
                anyhow::bail!("{} is checked out in {}", job.trunk, path.display())
            }
            nmk_trunk::Advanced::Moved(_) => continue,
        }
    }
    anyhow::bail!("trunk kept moving while updating the requirement")
}

/// A user-authorized development submission whose committed cases must be checked.
pub struct SubmitJob {
    /// Workspace holding the requirements.
    pub workspace: PathBuf,
    /// Source N that opened the request.
    pub actor: String,
    /// Caller capability revalidated after the asynchronous read.
    pub token: String,
    /// User's development instructions.
    pub text: String,
    /// Source step and its Markdown path.
    pub node: crate::nmk_model::NmkRequirement,
    /// Current tracked trunk branch.
    pub trunk: String,
    /// The plain agent that asked (2.11), when the step's N is not the caller; its `ok` turn
    /// is checked again after the read instead of the N's capability.
    pub agent: Option<String>,
}

/// Completion of the background requirement read.
pub struct SubmitChecked {
    /// Request with its source and authorization.
    job: SubmitJob,
    /// Verification status against the committed document.
    outcome: Result<(), String>,
    /// Socket response sent after checking live state.
    reply: tokio::sync::oneshot::Sender<Reply>,
}

impl std::fmt::Debug for SubmitChecked {
    /// Show the source step without printing the socket capability.
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fmt.debug_struct("SubmitChecked")
            .field("actor", &self.job.actor)
            .field("outcome", &self.outcome)
            .finish()
    }
}

/// Reject a step with no accepted case declarations before development is queued.
async fn check_submission(job: &SubmitJob) -> anyhow::Result<()> {
    let repo = nmk_worktree::repo_root(&job.workspace)
        .await
        .ok_or_else(|| anyhow::anyhow!("workspace repository disappeared"))?;
    let document = job.workspace.strip_prefix(&repo)?.join(&job.node.document);
    let name = document
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("document path is not UTF-8"))?;
    let tree = format!("refs/heads/{}:{name}", job.trunk);
    let text = String::from_utf8(nmk_git::git_raw(&repo, &["show", &tree], &[]).await?)?;
    let step = job.node.id.rsplit('-').next().unwrap_or(&job.node.id);
    if nmk_spec::cases(&text, step)?.is_empty() {
        anyhow::bail!("step {step} has no committed verification cases; add them with spec edit");
    }
    Ok(())
}
impl<D: Default> WorkspaceRuntime<D> {
    /// Resolve the N's authorized target, e.g. a step edits itself or adds a sibling.
    pub(super) fn nmk_spec_job(
        &self,
        index: usize,
        actor: &str,
        target: &str,
        edit: nmk_spec::Edit,
    ) -> Result<Job, String> {
        let nodes = self.nmk_requirements(index);
        let own = nodes
            .iter()
            .find(|node| node.id == actor)
            .ok_or("only an N may edit requirements")?;
        let authorized = match &edit {
            nmk_spec::Edit::Replace { .. } => &own.id,
            nmk_spec::Edit::AddStep { .. } => own
                .parent
                .as_ref()
                .filter(|_| own.kind == data::WorkflowAgentTargetKind::Step)
                .unwrap_or(&own.id),
        };
        if target != authorized && authorized.rsplit('-').next() != Some(target) {
            return Err("spec edit is outside your requirement scope".into());
        }
        let node = nodes
            .iter()
            .find(|node| &node.id == authorized)
            .cloned()
            .ok_or("unknown requirement")?;
        let workspace = &self.slots[index].data;
        let state = &workspace.nmk;
        let trunk = self.nmk_spec_branch(index, &node.repo)?;
        let ids = state
            .changes
            .keys()
            .chain(state.decisions.keys())
            .chain(state.manager_questions.keys())
            .chain(state.workers.keys())
            .chain(state.managers.keys())
            .cloned()
            .collect();
        Ok(Job {
            workspace: workspace.path.clone(),
            trunk,
            node,
            ids,
            edit,
        })
    }

    /// Commit a scoped edit in the background, journal it and return its commit to the caller.
    /// Example: an edit that changes a ticked step's cases -> `cmd`, `spec` and `spec_untick` rows.
    pub(super) fn nmk_execute_spec(
        &self,
        job: Job,
        journal: Option<(PathBuf, String, serde_json::Value)>,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        use crate::nmk_journal::{NmkEvent, record};
        self.background_runtime.spawn(async move {
            let result = commit(job).await.map_err(|error| format!("{error:#}"));
            if let Some((path, agent, command)) = journal {
                record(
                    &path,
                    NmkEvent::Cmd,
                    json!({"agent": agent, "command": command, "ok": result.is_ok(),
                        "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
                );
                if let Ok(done) = &result
                    && done.get("commit").is_some()
                {
                    let row =
                        json!({"agent": agent, "node": done["node"], "commit": done["commit"]});
                    record(&path, NmkEvent::Spec, row.clone());
                    if done["unticked"] == true {
                        record(&path, NmkEvent::SpecUntick, row);
                    }
                }
            }
            let _ = reply.send(result);
        });
    }

    /// Check the committed case declarations without blocking the workspace UI.
    pub(super) fn nmk_check_submission(
        &self,
        job: SubmitJob,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        let tx = self.app_event_tx.clone();
        self.background_runtime.spawn(async move {
            let outcome = check_submission(&job)
                .await
                .map_err(|error| format!("{error:#}"));
            (tx)(RuntimeEvent::SubmitChecked(Box::new(SubmitChecked {
                job,
                outcome,
                reply,
            })));
        });
    }

    /// Complete a checked submission only while its authenticated N and workspace are active.
    pub(super) fn nmk_submit_checked(&mut self, checked: SubmitChecked) {
        use crate::nmk_model::NmkTaskKind;
        let SubmitChecked {
            job,
            outcome,
            reply,
        } = checked;
        let result = outcome.and_then(|()| {
            let index = match &job.agent {
                Some(agent) => self.spec_agent_authorize(&job.workspace, agent, &job.token)?,
                None => self.nmk_validate_caller(&job.workspace, &job.actor, &job.token)?,
            };
            if *self.workspace_store_paused.borrow()
                || self.slots[index].data.nmk.environment_pause.is_some()
            {
                return Err("NMK is paused".into());
            }
            match &job.agent {
                Some(_) => self.spec_agent_submit(index, &job.node, &job.text),
                None => self.nmk_submit(index, &job.actor, NmkTaskKind::Development, &job.text),
            }
        });
        crate::nmk_journal::record(
            &job.workspace,
            crate::nmk_journal::NmkEvent::Cmd,
            json!({"agent": job.actor, "command": {"op": "submit", "kind": "development", "text": job.text},
                "ok": result.is_ok(), "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
        );
        let _ = reply.send(result);
    }
}
