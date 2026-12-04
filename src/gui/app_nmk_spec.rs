//! Apply scoped requirement changes on the Git trunk.

use super::*;
use crate::gui::nmk_socket::Reply;
use crate::gui::{nmk_git, nmk_spec, nmk_trunk, nmk_worktree};
use serde_json::json;

/// Inputs captured before dispatching a spec edit to the background runtime.
pub(super) struct Job {
    /// Shared workspace.
    workspace: PathBuf,
    /// Main branch selected by NMK.
    trunk: String,
    /// Authorized requirement document and scope.
    node: crate::gui::nmk_model::NmkRequirement,
    /// Existing ledger IDs reserved in document fragments.
    ids: BTreeSet<String>,
    /// Requested document operation.
    edit: nmk_spec::Edit,
}

impl GsdvGuiApp {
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
        let workspace = &self.workspaces[index];
        let state = &workspace.nmk;
        let trunk = state
            .trunk
            .as_ref()
            .ok_or("NMK trunk is not ready")?
            .branch
            .clone();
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

    /// Commit a scoped edit in the background and return its commit to the caller.
    pub(super) fn nmk_execute_spec(&self, job: Job, reply: tokio::sync::oneshot::Sender<Reply>) {
        self.background_runtime.spawn(async move {
            let result = commit(job).await.map_err(|error| format!("{error:#}"));
            let _ = reply.send(result);
        });
    }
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
        let raw = nmk_git::git_raw(&repo, &["show", &format!("{old}:{document_arg}")], &[]).await?;
        let text = String::from_utf8(raw)?;
        let names =
            nmk_git::git_raw(&repo, &["ls-tree", "-r", "--name-only", "-z", &old], &[]).await?;
        let paths = names
            .split(|byte| *byte == 0)
            .filter_map(|name| std::str::from_utf8(name).ok())
            .map(str::to_owned)
            .collect();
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
            nmk_trunk::Advanced::Switched(_) => {
                anyhow::bail!("switch back to the NMK trunk {}", job.trunk)
            }
            nmk_trunk::Advanced::Moved(_) => continue,
        }
    }
    anyhow::bail!("trunk kept moving while updating the requirement")
}
