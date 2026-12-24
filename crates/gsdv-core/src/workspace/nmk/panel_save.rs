//! A panel a document refers to goes to the repository's spec branch, where every N, M and K
//! reads documents, without touching anybody's working tree.
use super::*;
use crate::panel::refs;
use crate::workspace::controller::panel_ref::pick;
use crate::workspace::nmk_entry::EngineStage;
use crate::{nmk_trunk, spec_source};

/// Where a saved panel is committed, captured in the drain, e.g. app's spec branch main.
pub struct PanelTarget {
    /// Absolute path of the repository, e.g. /w/svc/app.
    repo: PathBuf,
    /// Its spec branch, e.g. "main".
    branch: String,
    /// Its spec checkout, which follows the branch.
    checkout: Option<spec_source::Checkout>,
}

impl WorkspaceRuntime {
    /// The spec branch a panel saved for `repo` goes to; None where NMK does not run (the file is
    /// then written into the repository). Example: ("/w", Some("app")) -> app's branch main.
    pub fn nmk_panel_target(
        &self,
        workspace: &Path,
        repo: Option<&str>,
    ) -> Option<Result<PanelTarget, String>> {
        let index = self.slot_index_by_path(workspace)?;
        let engine = self.slots[index].nmk.as_ref()?.engine();
        // Whether NMK runs, not which view shows: it keeps running behind the Agents view.
        if engine == EngineStage::Off {
            return None;
        }
        let facts = self.nmk_facts(index);
        // Not known yet which branch the documents are on: the working tree is the wrong place.
        if !facts.loaded {
            let wait =
                "gsdv is still reading the documents; run the same command again in a moment";
            return Some(Err(wait.to_owned()));
        }
        let target = || {
            let repo = pick(&facts.repos, repo, |repo| {
                facts.sources.contains_key(&repo.rel)
            })?;
            Ok(PanelTarget {
                repo: self.nmk_repo_path(index, &repo.rel),
                branch: self.nmk_spec_branch(index, &repo.rel)?,
                checkout: crate::nmk_worktree::workspace_dir(workspace)
                    .map(|dir| spec_source::Checkout::of(&dir, repo)),
            })
        };
        Some(target())
    }
}

impl PanelTarget {
    /// Commit `bytes` as the panel `uuid` and let the spec checkout follow. Example: "0b8e…" ->
    /// a commit "spec: panel 0b8e…" on the spec branch.
    pub async fn commit(self, uuid: &str, bytes: Vec<u8>) -> Result<(), String> {
        self.advance(uuid, bytes)
            .await
            .map_err(|error| format!("{error:#}"))
    }

    /// The commit itself; tried again when the branch moved meanwhile.
    async fn advance(&self, uuid: &str, bytes: Vec<u8>) -> anyhow::Result<()> {
        let _writing = super::spec_commit::SPEC_WRITES.lock().await;
        let files = [(refs::repo_path(uuid), bytes)];
        let message = format!("spec: panel {uuid}");
        for _ in 0..4 {
            let old = nmk_trunk::branch_head(&self.repo, &self.branch)
                .await?
                .ok_or_else(|| anyhow::anyhow!("spec branch {} has no commit", self.branch))?;
            let new = spec_source::commit_files(&self.repo, &old, &files, &[], &message).await?;
            match nmk_trunk::advance(&self.repo, &self.branch, &old, &new).await? {
                nmk_trunk::Advanced::Done => {
                    if let Some(checkout) = &self.checkout
                        && checkout.current().await.is_some()
                    {
                        spec_source::sync(&self.repo, checkout, &self.branch).await?;
                    }
                    return Ok(());
                }
                nmk_trunk::Advanced::Overlap { checkout, paths } => anyhow::bail!(
                    "uncommitted edits in {} block this: {}",
                    checkout.display(),
                    paths.join(", ")
                ),
                nmk_trunk::Advanced::Moved(_) => continue,
            }
        }
        anyhow::bail!("{} kept moving", self.branch)
    }
}
