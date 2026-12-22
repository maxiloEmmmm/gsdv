//! One document on its repository's spec branch: read it, change its text and commit that as the
//! user without touching a working tree, again when the branch moved meanwhile. The user's save
//! ([`super::doc_save`]) and the case IDs gsdv writes ([`super::case_ids`]) go through here.
use super::*;
use crate::nmk_model::NmkRequirement;
use crate::{nmk_git, nmk_trunk, spec_source};

/// Where a node's document is, captured in the drain, e.g. gsdv-spec/ps/p1.app/t1.md on main of
/// /w/svc/a.
#[derive(Debug, Clone)]
pub(super) struct SpecDocument {
    /// Absolute path of the repository, e.g. /w/svc/a.
    pub(super) repo: PathBuf,
    /// Its spec branch, e.g. "main".
    pub(super) branch: String,
    /// Its spec checkout, which follows a commit when it exists.
    pub(super) checkout: Option<spec_source::Checkout>,
    /// The document relative to the repository, e.g. gsdv-spec/ps/p1.app/t1.md.
    pub(super) path: PathBuf,
}

/// A document as [`SpecDocument::rewrite`] left it.
pub(super) struct Written {
    /// The spec branch commit that has the text, e.g. "3f2a…".
    pub(super) commit: String,
    /// Its text there.
    pub(super) text: String,
    /// Whether it was committed now (false: the document says that already).
    pub(super) changed: bool,
}

impl SpecDocument {
    /// Put what `next` makes of the text on the head of the spec branch, with `message`; `next`
    /// runs again when the branch moved. `what` names the write when uncommitted edits are in its
    /// way. Example: ("spec(user): edit …", "this save", "旧" -> "新") -> main one commit
    /// further, changed; the same text -> the head as it is, not changed.
    pub(super) async fn rewrite(
        &self,
        message: &str,
        what: &str,
        next: impl Fn(&str) -> Result<String, String>,
    ) -> Result<Written, String> {
        let _writing = super::spec_commit::SPEC_WRITES.lock().await;
        let failed = |error: anyhow::Error| format!("{error:#}");
        for _ in 0..4 {
            let old = nmk_trunk::branch_head(&self.repo, &self.branch)
                .await
                .map_err(failed)?
                .ok_or_else(|| format!("spec branch {} does not exist", self.branch))?;
            let at = format!("{old}:{}", self.path.display());
            let raw = nmk_git::git_raw(&self.repo, &["show", &at], &[])
                .await
                .map_err(failed)?;
            let doc = String::from_utf8(raw).map_err(|error| error.to_string())?;
            let text = next(&doc)?;
            if text == doc {
                return Ok(Written {
                    commit: old,
                    text,
                    changed: false,
                });
            }
            let bytes = text.clone().into_bytes();
            let new = nmk_trunk::commit_document(&self.repo, &old, &self.path, bytes, message)
                .await
                .map_err(failed)?;
            match nmk_trunk::advance(&self.repo, &self.branch, &old, &new)
                .await
                .map_err(failed)?
            {
                nmk_trunk::Advanced::Done => {
                    if let Some(checkout) = &self.checkout
                        && checkout.current().await.is_some()
                        && let Err(error) =
                            spec_source::sync(&self.repo, checkout, &self.branch).await
                    {
                        log::warn!("spec checkout sync after {new} failed: {error:#}");
                    }
                    return Ok(Written {
                        commit: new,
                        text,
                        changed: true,
                    });
                }
                nmk_trunk::Advanced::Overlap { checkout, paths } => {
                    return Err(format!(
                        "uncommitted edits in {} block {what}: {}",
                        checkout.display(),
                        paths.join(", ")
                    ));
                }
                nmk_trunk::Advanced::Moved(_) => {}
            }
        }
        Err(format!("{} kept moving during {what}", self.branch))
    }
}

impl WorkspaceRuntime {
    /// Where the document of `node` is written. Example: step a1b2c3 of shop -> shop's path, spec
    /// branch main, its checkout, gsdv-spec/ps/p1.app/t1.md; no spec branch known -> Err.
    pub(super) fn nmk_spec_document(
        &self,
        index: usize,
        node: &NmkRequirement,
    ) -> Result<SpecDocument, String> {
        let facts = self.nmk_facts(index);
        let checkout = facts.repos.by_rel(&node.repo).and_then(|repo| {
            crate::nmk_worktree::workspace_dir(&self.slots[index].data.path)
                .map(|dir| spec_source::Checkout::of(&dir, repo))
        });
        Ok(SpecDocument {
            repo: self.nmk_repo_path(index, &node.repo),
            branch: self.nmk_spec_branch(index, &node.repo)?,
            checkout,
            path: node.repo_document.clone(),
        })
    }
}
