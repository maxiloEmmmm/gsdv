//! The runtime side of the document change feed: opening a row marks it read in the ledger
//! (the only writer is [`crate::nmk_model::NmkState::mark_doc_change_read`]) and hands back
//! what to read its versions from; they are read off the drain ([`read_versions`]).
use super::*;
use crate::nmk_doc_change::NmkDocChange;
use crate::nmk_doc_diff::DocVersions;
use serde_json::json;

/// What reading one row's diff needs: the repository directory and the row.
pub struct DocDiffJob {
    /// The row's repository, absolute, e.g. /w/svc/a.
    pub repo: PathBuf,
    /// The row as it was when opened.
    pub row: NmkDocChange,
}

/// Each file the commit wrote, before (`commit^:path`, empty when the file is new or the
/// commit is a root) and after (`commit:path`, empty when it was deleted); an error only when
/// the commit itself cannot be read. Example: a spec edit of one step -> [the task file's two
/// versions].
pub async fn read_versions(job: &DocDiffJob) -> Result<Vec<DocVersions>, String> {
    let show = |spec: String| async move {
        crate::nmk_git::git_raw(&job.repo, &["show", spec.as_str()], &[])
            .await
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    };
    let commit = &job.row.commit;
    show(format!("{commit}^{{commit}}"))
        .await
        .map_err(|error| format!("{error:#}"))?;
    let mut files = Vec::new();
    for path in &job.row.paths {
        files.push(DocVersions {
            path: path.clone(),
            old: show(format!("{commit}^:{path}")).await.unwrap_or_default(),
            new: show(format!("{commit}:{path}")).await.unwrap_or_default(),
        });
    }
    Ok(files)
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
