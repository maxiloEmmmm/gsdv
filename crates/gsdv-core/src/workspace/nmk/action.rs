//! What a front end asks of the NMK view ([`NmkAction`]), applied in the drain: open an NS's
//! main dialogue or an agent, show or close a document, run a 待确认 click, close the detail
//! panel, lift the workspace pause, create an NS. A refusal becomes a toast.
use super::*;
use crate::nmk_ledger::main_agent_id;
use crate::nmk_view::{Center, NmkAction};

impl WorkspaceRuntime {
    /// Apply one action to the workspace at `path`. Example: (/w, OpenNs("main")) -> c-main
    /// starts (or keeps running) and shows; (/w, OpenAgent("n1")) before the lease gate passed
    /// -> a toast with the reason.
    pub(super) fn nmk_action(&mut self, path: &Path, action: NmkAction) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let (what, result) = match action {
            NmkAction::OpenNs(ns) => {
                let main = main_agent_id(&ns);
                let result = self.nmk_start(index, &main);
                (main, result)
            }
            NmkAction::OpenAgent(id) => {
                let result = self.nmk_start(index, &id);
                (id, result)
            }
            NmkAction::OpenDoc(node) => {
                self.nmk_show(index, Center::Doc(node));
                return;
            }
            NmkAction::CloseDoc => {
                if self.slots[index]
                    .nmk
                    .as_ref()
                    .is_some_and(|view| view.center.doc().is_some())
                {
                    self.nmk_show(index, Center::Empty);
                }
                return;
            }
            NmkAction::NewNs { id, label } => {
                let label = if label.trim().is_empty() {
                    id.clone()
                } else {
                    label
                };
                let result = self.nmk_ledger_mut(index).and_then(|ledger| {
                    ledger
                        .add_ns(id.trim(), label.trim())
                        .map_err(|e| e.to_string())
                });
                (id, result)
            }
            NmkAction::Pending(id) => {
                let result = self.nmk_pending_click(index, &id);
                (id, result)
            }
            NmkAction::CloseDetail => {
                self.nmk_close_detail(index);
                return;
            }
            NmkAction::ResumePause => ("NMK".to_owned(), self.nmk_resume_pause(index)),
        };
        if let Err(error) = result {
            self.push_toast(format!("{what}: {error}"), ToastLevel::Error);
        }
        self.mark_render_dirty();
    }
}
