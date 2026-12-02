//! Gate NMK work on the one-time repair of trees checked out under the user's git config
//! (I-29): agents and the integration lane start only after it ran for the workspace.
use super::*;
use crate::gui::nmk_journal::NmkEvent;
use crate::gui::nmk_repair::Repaired;
use crate::gui::{nmk_journal, nmk_repair, nmk_worktree};
use serde_json::json;

impl GsdvGuiApp {
    /// Whether the workspace's trees are known to be byte-exact; starts the repair otherwise
    /// (in the background: it reads every tracked file of every tree on disk).
    /// Example: old store with k1, k2 -> false, repair runs; once done -> true.
    pub(super) fn nmk_trees_ready(&mut self, index: usize) -> bool {
        let workspace = &mut self.workspaces[index];
        if workspace.nmk.trees_byte_exact {
            return true;
        }
        let path = workspace.path.clone();
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            workspace.nmk.trees_byte_exact = true;
            return true;
        };
        let view = self.nmk_views.entry(path.clone()).or_default();
        if std::mem::replace(&mut view.repairing, true) {
            return false;
        }
        let tx = self.app_event_tx.clone();
        self.background_runtime.spawn(async move {
            let results = nmk_repair::repair(&dir).await;
            let _ = tx.send(AppEvent::NmkTreesRepaired(path, results));
        });
        false
    }

    /// Record the repair and let the waiting work start, e.g. k1: 3 files back to LF.
    pub(super) fn nmk_trees_repaired(&mut self, path: &Path, results: Vec<Repaired>) {
        let Some(index) = self.workspaces.iter().position(|w| w.path == path) else {
            return;
        };
        if let Some(view) = self.nmk_views.get_mut(path) {
            view.repairing = false;
        }
        for result in &results {
            if let Some(error) = &result.error {
                log::warn!("NMK could not check {} for CRLF: {error}", result.tree);
            } else if !result.files.is_empty() {
                log::info!(
                    "NMK restored LF in {} files of {}: {}",
                    result.files.len(),
                    result.tree,
                    result.files.join(", ")
                );
            }
        }
        nmk_journal::record(
            path,
            NmkEvent::EolRepair,
            json!({"trees": results.iter().map(|r| json!({"tree": r.tree,
                "files": r.files, "error": r.error})).collect::<Vec<_>>()}),
        );
        // Marked even when a tree failed: blocking NMK forever is worse, and the log says which.
        self.workspaces[index].nmk.trees_byte_exact = true;
        self.mark_workspace_store_dirty();
        if index == self.active_workspace() {
            self.enter_nmk_workspace();
        }
        self.nmk_run_merge(index);
    }
}
