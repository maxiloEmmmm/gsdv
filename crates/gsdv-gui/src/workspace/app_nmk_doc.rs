//! A spec node's document in the center of the NMK view, after a click on a 概览 node: a
//! read-only Markdown preview of the node's own text from the loaded workflow tree (no file
//! read). The text is parsed in the background once per text (`AppEvent::NmkDocParsed`);
//! painting only draws the parsed blocks.
use super::*;
use std::hash::{Hash, Hasher};

impl GsdvGuiApp {
    /// Paint the document of spec node `node` of the workspace at `path`, asking for a parse
    /// when its text has none yet. Example: "ovws#pa01/ta01/bbbbb2" -> its description; while
    /// the tree loads or the parse runs -> "Loading...".
    pub(super) fn nmk_doc(&mut self, ui: &mut Ui, path: &Path, node: &str) {
        let index = self.ctl.active_workspace();
        let tree = self.ctl.workspace.slots[index].workflow.tree.as_ref();
        let text = self.ctl.workspace.nmk_view(path).and_then(|view| {
            let target = view
                .requirements
                .iter()
                .find(|requirement| requirement.spec_id == node)?
                .markdown_target()?;
            crate::workspace::workflow::workflow_selected_markdown(tree?, Some(&target))
        });
        let blocks = text.and_then(|text| {
            let mut hasher = std::hash::DefaultHasher::new();
            (node, text).hash(&mut hasher);
            let key = hasher.finish();
            match &self.nmk.doc {
                Some((parsed, blocks)) if *parsed == key => Some(blocks.clone()),
                _ => {
                    if self.nmk.doc_requested != key {
                        self.nmk.doc_requested = key;
                        let text = text.to_owned();
                        let tx = self.app_event_tx.clone();
                        gsdv_core::task::spawn_on(
                            &self.ctl.workspace.background_runtime,
                            async move {
                                let parsed = gsdv_core::task::spawn_blocking(move || {
                                    markdown_preview::parse(&text)
                                })
                                .await;
                                if let Ok(blocks) = parsed {
                                    let _ = tx.send(AppEvent::NmkDocParsed { key, blocks });
                                }
                            },
                        );
                    }
                    None
                }
            }
        });
        let Some(blocks) = blocks else {
            egui_antd::typography(
                ui,
                egui_antd::TextKind::Secondary,
                i18n::text(self.ctl.app_language, "Loading..."),
            );
            return;
        };
        super::app_workflow_columns::workflow_column_markdown_preview(
            ui,
            &blocks,
            self.ctl.workspace.theme_mode,
        );
    }
}
