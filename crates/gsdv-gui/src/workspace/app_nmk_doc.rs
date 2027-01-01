//! The Markdown the center of the NMK view shows: a spec node's document after a click on a
//! 概览 node (its own text from the loaded workflow tree, no file read), or the revision of a
//! clicked 文档变更 row (inserted text green, deleted text red and struck, opened at the first
//! change). Both are parsed in the background once per text
//! (`AppEvent::NmkDocParsed`); painting only draws the parsed blocks.
use super::*;
use gsdv_core::nmk_doc_diff::Revision;
use std::hash::{Hash, Hasher};

/// A parsed center text, e.g. {key: 0x3f2a…, blocks: [reason, note, heading, change], lead: 2}.
#[derive(Clone)]
pub(super) struct ParsedDoc {
    /// Hash of what the text was made from (node and text, or the revision's stamp).
    pub key: u64,
    /// Its preview blocks.
    pub blocks: Arc<Vec<markdown_preview::MarkdownBlock>>,
    /// Blocks before the first change of a revision; 0 for a document.
    pub lead: usize,
}

/// A hash as a cache key, e.g. ("shop#p1", "导出。") -> 0x3f2a….
fn key_of(value: impl Hash) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// The parsed text with `key`, or None after asking once for its parse. `text` gives the part
/// before the first change and the rest. Example: a first frame -> None and a background
/// parse; the frame after `NmkDocParsed` -> Some(blocks).
fn parsed(
    nmk: &mut super::app_nmk::NmkGui,
    runtime: &Arc<tokio::runtime::Runtime>,
    tx: &AppEventSender,
    key: u64,
    text: impl FnOnce() -> (String, String),
) -> Option<ParsedDoc> {
    if let Some(doc) = nmk.doc.as_ref().filter(|doc| doc.key == key) {
        return Some(doc.clone());
    }
    if nmk.doc_requested != key {
        nmk.doc_requested = key;
        let (head, changes) = text();
        let tx = tx.clone();
        gsdv_core::task::spawn_on(runtime, async move {
            let parsed = gsdv_core::task::spawn_blocking(move || {
                let mut blocks = markdown_preview::parse(&head);
                let lead = blocks.len();
                blocks.extend(markdown_preview::parse(&changes));
                ParsedDoc {
                    key,
                    lead: if changes.is_empty() { 0 } else { lead },
                    blocks: Arc::new(blocks),
                }
            })
            .await;
            if let Ok(parsed) = parsed {
                let _ = tx.send(AppEvent::NmkDocParsed(parsed));
            }
        });
    }
    None
}

impl GsdvGuiApp {
    /// Paint the document of spec node `node` of the workspace at `path`, asking for a parse
    /// when its text has none yet. Example: "ovws#pa01/ta01/bbbbb2" -> its description; while
    /// the tree loads or the parse runs -> "Loading...".
    pub(super) fn nmk_doc(&mut self, ui: &mut Ui, node: &str) {
        let index = self.ctl.active_workspace();
        let text = self.ctl.workspace.nmk_doc_text(index, node);
        let doc = text.and_then(|(_, text)| {
            parsed(
                &mut self.nmk,
                &self.ctl.workspace.background_runtime,
                &self.app_event_tx,
                key_of((node, text)),
                || (text.to_owned(), String::new()),
            )
        });
        let Some(doc) = doc else {
            self.nmk_doc_loading(ui);
            return;
        };
        super::app_workflow_columns::workflow_column_markdown_preview(
            ui,
            &doc.blocks,
            self.ctl.workspace.theme_mode,
        );
        if let Some(link) = reference_link::take(ui.ctx())
            && let Some((node, _)) = self.ctl.workspace.nmk_doc_text(index, node)
        {
            let workspace = &self.ctl.workspace.slots[index].data.path;
            let document = workspace.join(&node.document);
            self.ctl.open_reference(Some(document), &link);
        }
    }

    /// Paint the revision of a document change; a text not shown before opens at its first
    /// change when that is more than half a page down (else the reason stays in view).
    /// Example: row 17 -> "**导出只保留 CSV**", its node and time, the marked document.
    pub(super) fn nmk_revision(&mut self, ui: &mut Ui, revision: &Revision) {
        let language = self.ctl.app_language;
        let doc = parsed(
            &mut self.nmk,
            &self.ctl.workspace.background_runtime,
            &self.app_event_tx,
            key_of(("revision", revision.stamp(), language as u8)),
            || {
                let text = revision.text(language);
                (text.head, text.changes)
            },
        );
        let Some(doc) = doc else {
            self.nmk_doc_loading(ui);
            return;
        };
        let theme_mode = self.ctl.workspace.theme_mode;
        let page = ui.available_height().max(1.0);
        egui_antd::AntScrollArea::vertical()
            .id_salt(("nmk-revision", revision.row.id))
            .max_height(page)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_style(theme::markdown_style(theme_mode));
                let origin = ui.cursor().min;
                let width = ui.available_width().max(120.0);
                let metrics = markdown_preview::render_blocks_with_metrics(
                    ui,
                    &doc.blocks,
                    width,
                    theme_mode,
                    &mut Default::default(),
                );
                if let Some(link) = reference_link::take(ui.ctx())
                    && let Some(workspace) = self.ctl.current_workspace()
                {
                    let document = revision.document(&workspace.path);
                    self.ctl.open_reference(document, &link);
                }
                if self.nmk.landed != doc.key {
                    self.nmk.landed = doc.key;
                    let top = metrics.block_tops.get(doc.lead).copied().unwrap_or(0.0);
                    if doc.lead > 0 && top > page / 2.0 {
                        let at = egui::Rect::from_min_size(
                            origin + egui::vec2(0.0, top),
                            egui::vec2(1.0, 1.0),
                        );
                        ui.scroll_to_rect(at, Some(Align::TOP));
                    }
                }
            });
    }

    /// The note while a text is loaded or parsed, e.g. "Loading...".
    fn nmk_doc_loading(&self, ui: &mut Ui) {
        egui_antd::typography(
            ui,
            egui_antd::TextKind::Secondary,
            i18n::text(self.ctl.app_language, "Loading..."),
        );
    }
}
