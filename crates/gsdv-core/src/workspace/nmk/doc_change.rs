//! The runtime side of the document change feed: opening a row marks it read in the ledger
//! (the only writer is [`crate::nmk_model::NmkState::mark_doc_change_read`]) and hands back
//! what to read its diff from; the diff itself is read off the drain ([`read_diff`]).
use super::*;
use crate::nmk_doc_change::NmkDocChange;
use serde_json::json;

/// What reading one row's diff needs: the repository directory and the row.
pub struct DocDiffJob {
    /// The row's repository, absolute, e.g. /w/svc/a.
    pub repo: PathBuf,
    /// The row as it was when opened.
    pub row: NmkDocChange,
}

/// The commit's diff limited to the files it wrote, as plain text (`git show`, no color, works
/// for a root commit too). Example: a spec edit of one step -> "diff --git a/gsdv-spec/… …".
pub async fn read_diff(job: &DocDiffJob) -> Result<String, String> {
    let mut args = vec!["show", "--format=", "--no-color", "--no-ext-diff"];
    args.push(job.row.commit.as_str());
    args.push("--");
    args.extend(job.row.paths.iter().map(String::as_str));
    crate::nmk_git::git_raw(&job.repo, &args, &[])
        .await
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|error| format!("{error:#}"))
}

impl WorkspaceRuntime {
    /// The user opened row `id` of `path`'s feed: mark it read (journal `doc_change_read` the
    /// first time) and return what its diff is read from; None for an unknown row.
    /// Example: row 17 unread -> read now, Some(job for svc/a at 3f2a…); opened again -> Some,
    /// nothing journaled.
    pub fn nmk_open_doc_change(&mut self, path: &Path, id: u64) -> Option<DocDiffJob> {
        let index = self.slot_index_by_path(path)?;
        let row = self.slots[index].data.nmk.doc_change(id)?.clone();
        if self.slots[index].data.nmk.mark_doc_change_read(id) {
            crate::nmk_journal::record(
                path,
                crate::nmk_journal::NmkEvent::DocChangeRead,
                json!({"id": id, "commit": row.commit, "n": row.n}),
            );
            self.mark_nmk_topology_dirty(index);
        }
        Some(DocDiffJob {
            repo: self.nmk_repo_path(index, &row.repo),
            row,
        })
    }
}
