//! Opening a row of the document change feed: the tracked revision of its commit shows in the
//! desktop's center ([`crate::nmk_doc_diff`]). The row is marked read, the center switches at
//! once, and git and the comparison run off the drain; the result comes back as
//! [`RuntimeEvent::Revision`]. The one writer of [`WorkspaceNodes::revision`].
use super::*;
use crate::nmk_doc_change::NmkDocChange;
use crate::nmk_doc_diff::{DocVersions, Revision, RevisionState, tracked};
use crate::nmk_view::Center;

/// Each file the commit of `row` wrote in `repo`, before (`commit^:path`, empty when the file
/// is new or the commit is a root) and after (`commit:path`, empty when it was deleted); a file that
/// is no text, e.g. a picture in `docs/`, counts as empty. An
/// error only when the commit itself cannot be read. Example: a spec edit of one step -> [the
/// task file's two versions]; a commit git no longer has -> Err("git show: …").
async fn read_versions(repo: &Path, row: &NmkDocChange) -> Result<Vec<DocVersions>, String> {
    let show = |object: String| async move {
        crate::nmk_git::git_raw(repo, &["show", object.as_str()], &[])
            .await
            .map(|bytes| match bytes.contains(&0) {
                true => String::new(),
                false => String::from_utf8_lossy(&bytes).into_owned(),
            })
    };
    let commit = &row.commit;
    crate::nmk_git::git_raw(
        repo,
        &["cat-file", "-e", &format!("{commit}^{{commit}}")],
        &[],
    )
    .await
    .map_err(|error| format!("{error:#}"))?;
    let mut files = Vec::new();
    for path in &row.paths {
        files.push(DocVersions {
            old: show(format!("{commit}^:{path}")).await.unwrap_or_default(),
            new: show(format!("{commit}:{path}")).await.unwrap_or_default(),
        });
    }
    Ok(files)
}

impl WorkspaceRuntime {
    /// The user opened row `id` of the feed of the workspace at `index`: it counts as read, and
    /// its revision shows in the center. The row already shown stays as it is (one that could
    /// not be read is read again). Example: row 17 unread -> `read` in the ledger, center
    /// Revision(17) reading, then its revision; an ID the feed dropped -> Err("not in the feed
    /// any more").
    pub(super) fn nmk_open_revision(&mut self, index: usize, id: u64) -> Result<(), String> {
        let row = self
            .nmk_ledger(index)?
            .doc_change(id)
            .ok_or("not in the feed any more")?
            .clone();
        if !row.read {
            self.nmk_ledger_mut(index)?.mark_doc_change_read(id);
        }
        let view = self.slots[index].nmk.get_or_insert_default();
        let shown = view.center.revision() == Some(id)
            && view
                .revision
                .as_ref()
                .is_some_and(|revision| !matches!(revision.state, RevisionState::Unreadable(_)));
        if shown {
            return Ok(());
        }
        view.revision = Some(Arc::new(Revision {
            row: row.clone(),
            state: RevisionState::Reading,
        }));
        self.nmk_show(index, Center::Revision(id));
        let tx = self.app_event_tx.clone();
        let workspace = self.slots[index].data.path.clone();
        let repo = self.nmk_repo_path(index, &row.repo);
        crate::task::spawn_on(&self.background_runtime, async move {
            let state = match read_versions(&repo, &row).await {
                Ok(files) => tracked(&row, &files),
                Err(error) => RevisionState::Unreadable(error),
            };
            (tx)(RuntimeEvent::Revision(workspace, id, state));
        });
        Ok(())
    }

    /// A revision was read: it shows if the center still waits for it. Example: row 17 closed
    /// meanwhile -> nothing changes.
    pub(super) fn nmk_revision_read(&mut self, path: &Path, id: u64, state: RevisionState) {
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        if view.center.revision() != Some(id) {
            return;
        }
        if let Some(row) = view.revision.as_ref().map(|revision| revision.row.clone()) {
            view.revision = Some(Arc::new(Revision { row, state }));
        }
        self.mark_render_dirty();
    }
}
