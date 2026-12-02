//! Apply the one-time move of `--node` changes to their step's N (see nmk_step_sources).
use super::*;
use crate::gui::nmk_journal::{self, NmkEvent};
use serde_json::json;

impl GsdvGuiApp {
    /// Run the move once the workflow is projected, journal it and save the mark. A step N
    /// already running gets the moved deliveries and questions now; one that is not gets
    /// them in its first digest, as any offline N does. Example: c70 -> step N, d12 with it.
    pub(super) fn nmk_move_changes_to_steps(&mut self, index: usize) {
        let path = self.workspaces[index].path.clone();
        let requirements = self
            .nmk_views
            .get(&path)
            .map(|view| view.requirements.as_slice())
            .unwrap_or_default();
        let Some(moved) = crate::gui::nmk_step_sources::move_to_steps(
            &mut self.workspaces[index].nmk,
            requirements,
        ) else {
            return;
        };
        self.mark_workspace_store_dirty();
        if moved.is_empty() {
            return;
        }
        log::info!("NMK moved {} changes to their step's N", moved.len());
        nmk_journal::record(&path, NmkEvent::SourceMoved, json!({"moved": moved}));
        let steps: BTreeSet<&str> = moved.iter().map(|m| m.to.as_str()).collect();
        for step in steps {
            let backlog =
                crate::gui::nmk_digest::requirement_backlog(&self.workspaces[index].nmk, step);
            // nmk_notify drops entries for an N that is not running and repeats nothing.
            for entry in backlog {
                self.nmk_notify(index, step, None, entry);
            }
        }
        self.mark_nmk_topology_dirty(index);
    }
}
