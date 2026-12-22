//! The user's save of a document from the NMK view (TUI and GUI), the same for every level: the
//! node's text is replaced on the head of its repository's spec branch and committed as the
//! user, off the drain. Nothing is written when it is refused. The reload that follows routes
//! the change to the owning M like any direct commit ([`super::doc_route`]). The one writer of
//! [`WorkspaceNodes::doc_saved`].
use super::spec_event::SpecEvent;
use super::*;
use crate::nmk_doc_text;
use crate::nmk_model::NmkRequirement;
use crate::{nmk_git, nmk_trunk, spec_source};

/// A document save that ended, e.g. {"/w", "shop#p1/t1", Err("The document changed …")}.
pub struct DocSaved {
    /// Workspace of the document.
    workspace: PathBuf,
    /// The saved node, e.g. "shop#p1/t1/a1b2c3".
    node: String,
    /// Whether it committed (false: the document says that already), or why not.
    result: Result<bool, String>,
}

/// What a save writes and where, captured in the drain.
struct SaveJob {
    /// Absolute path of the node's repository, e.g. /w/svc/a.
    repo: PathBuf,
    /// Its spec branch, e.g. "main".
    branch: String,
    /// Its spec checkout, which follows the commit when it exists.
    checkout: Option<spec_source::Checkout>,
    /// The edited node.
    node: NmkRequirement,
    /// The node's text the edit began from.
    base: String,
    /// The new text.
    text: String,
}

/// Commit the job on its spec branch head, again when the branch moved meanwhile. Example: step
/// a1b2c3 "旧" -> "新" on main -> main one commit further, Ok(true); its text changed on main -> Err.
async fn commit(job: SaveJob) -> Result<bool, String> {
    let _writing = super::spec_commit::SPEC_WRITES.lock().await;
    let failed = |error: anyhow::Error| format!("{error:#}");
    let document = job.node.repo_document.display().to_string();
    let shown = document.strip_prefix("gsdv-spec/").unwrap_or(&document);
    let message = format!("spec(user): edit {shown}");
    for _ in 0..4 {
        let old = nmk_trunk::branch_head(&job.repo, &job.branch)
            .await
            .map_err(failed)?
            .ok_or_else(|| format!("spec branch {} does not exist", job.branch))?;
        let raw = nmk_git::git_raw(&job.repo, &["show", &format!("{old}:{document}")], &[])
            .await
            .map_err(failed)?;
        let doc = String::from_utf8(raw).map_err(|error| error.to_string())?;
        let next = nmk_doc_text::replace(&doc, &job.node, &job.base, &job.text)?;
        if next == doc {
            return Ok(false);
        }
        let path = &job.node.repo_document;
        let new = nmk_trunk::commit_document(&job.repo, &old, path, next.into_bytes(), &message)
            .await
            .map_err(failed)?;
        match nmk_trunk::advance(&job.repo, &job.branch, &old, &new)
            .await
            .map_err(failed)?
        {
            nmk_trunk::Advanced::Done => {
                if let Some(checkout) = &job.checkout
                    && checkout.current().await.is_some()
                    && let Err(error) = spec_source::sync(&job.repo, checkout, &job.branch).await
                {
                    log::warn!("spec checkout sync after {new} failed: {error:#}");
                }
                return Ok(true);
            }
            nmk_trunk::Advanced::Overlap { checkout, paths } => {
                return Err(format!(
                    "uncommitted edits in {} block this save: {}",
                    checkout.display(),
                    paths.join(", ")
                ));
            }
            nmk_trunk::Advanced::Moved(_) => {}
        }
    }
    Err(format!("{} kept moving while saving", job.branch))
}

impl WorkspaceRuntime {
    /// Save `text` as the document of `node`, edited from `base`; the outcome comes back as
    /// [`SpecEvent::DocSaved`]. Example: (0, "shop#p1/t1", "旧", "新") -> committed in the
    /// background; a node no load has -> the save ends at once with the reason.
    pub(super) fn nmk_save_doc(&mut self, index: usize, node: String, base: String, text: String) {
        let workspace = self.slots[index].data.path.clone();
        self.slots[index].nmk.get_or_insert_default().doc_saved = None;
        match self.nmk_save_job(index, &node, base, text) {
            Err(error) => self.nmk_doc_saved(DocSaved {
                workspace,
                node,
                result: Err(error),
            }),
            Ok(job) => {
                let tx = self.app_event_tx.clone();
                crate::task::spawn_on(&self.background_runtime, async move {
                    let result = commit(job).await;
                    (tx)(RuntimeEvent::Spec(SpecEvent::DocSaved(DocSaved {
                        workspace,
                        node,
                        result,
                    })));
                });
            }
        }
    }

    /// Where the save of `node` goes. Example: "shop#p1/t1" -> shop's path, spec branch main,
    /// its checkout; a node deleted meanwhile -> Err.
    fn nmk_save_job(
        &self,
        index: usize,
        node: &str,
        base: String,
        text: String,
    ) -> Result<SaveJob, String> {
        let node = self
            .nmk_spec_node(index, node)
            .cloned()
            .ok_or_else(|| nmk_doc_text::CHANGED.to_owned())?;
        let facts = self.nmk_facts(index);
        let checkout = facts.repos.by_rel(&node.repo).and_then(|repo| {
            crate::nmk_worktree::workspace_dir(&self.slots[index].data.path)
                .map(|dir| spec_source::Checkout::of(&dir, repo))
        });
        Ok(SaveJob {
            repo: self.nmk_repo_path(index, &node.repo),
            branch: self.nmk_spec_branch(index, &node.repo)?,
            checkout,
            node,
            base,
            text,
        })
    }

    /// A save ended: the front end takes the outcome, and the documents are read again (a save
    /// refused because the document changed shows the new version that way).
    pub(super) fn nmk_doc_saved(&mut self, saved: DocSaved) {
        let workspace = saved.workspace.clone();
        let Some(view) = self.nmk_view_mut(&workspace) else {
            return;
        };
        view.doc_saved = Some(saved);
        self.mark_render_dirty();
        (self.present)(Presentation::Refresh(workspace));
    }

    /// The outcome of the save of `node` begun from `base`, handed out once: a refusal at once,
    /// a success when the load that has it is in. Example: committed, the tree still at `base`
    /// -> None; the tree reloaded -> Some(Ok).
    pub fn nmk_settle_doc(
        &mut self,
        index: usize,
        node: &str,
        base: &str,
    ) -> Option<Result<(), String>> {
        let saved = self.slots[index].nmk.as_ref()?.doc_saved.as_ref()?;
        if saved.node != node {
            return None;
        }
        let loaded = || {
            self.nmk_doc_text(index, node)
                .is_none_or(|(_, text)| !nmk_doc_text::same(text, base))
        };
        if saved.result == Ok(true) && !loaded() {
            return None;
        }
        let saved = self.slots[index].nmk.as_mut()?.doc_saved.take()?;
        Some(saved.result.map(|_| ()))
    }

    /// The node `spec_id` whose document shows with its text as last loaded; None while the
    /// workflow loads, for a node that is gone and for the workspace row. Example: (0,
    /// "shop#p1/t1/a1b2c3") -> (the step, "正文").
    pub fn nmk_doc_text(&self, index: usize, spec_id: &str) -> Option<(&NmkRequirement, &str)> {
        let node = self.nmk_spec_node(index, spec_id)?;
        let target = node.markdown_target()?;
        let tree = self.slots[index].workflow.tree.as_ref()?;
        let text = crate::workflow::workflow_selected_markdown(tree, Some(&target))?;
        Some((node, text))
    }
}
