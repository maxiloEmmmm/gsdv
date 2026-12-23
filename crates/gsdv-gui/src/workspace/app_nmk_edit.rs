//! Editing the document in the center of the NMK view: one draft per node, kept while another
//! workspace or view shows, saved through the NMK view's one save
//! ([`NmkAction::SaveDoc`]). Leaving the document with an unsaved draft asks first. When the
//! document changes underneath, its new version shows beside the draft and nothing is saved
//! until the user marked the draft as merged.
use super::*;
use gsdv_core::nmk_doc_text;
use gsdv_core::nmk_view::NmkAction;

/// The open editor of one document, e.g. {base: "旧", text: "新", saving: false, …}.
pub(super) struct DocDraft {
    /// The node's text the edit began from (or was merged with last).
    base: String,
    /// The text in the editor.
    text: String,
    /// A save runs, or its commit waits for the load that has it.
    saving: bool,
    /// Why the last save failed, e.g. "uncommitted edits in /w block this save: …".
    error: Option<String>,
    /// What to do once the save is in (Save in the leave question), e.g. OpenDoc("shop#p2").
    then: Option<NmkAction>,
}

impl DocDraft {
    /// Whether it has unsaved changes. Example: "旧" edited to "旧文" -> true.
    fn dirty(&self) -> bool {
        self.text != self.base
    }
}

/// Every open editor by workspace and spec ID, e.g. {(ws7, "shop#p1"): …}.
pub(super) type DocDrafts = BTreeMap<(WorkspaceId, String), DocDraft>;

impl GsdvGuiApp {
    /// The key of the document the active workspace's NMK view shows; None while anything else
    /// shows. Example: center Doc("shop#p1") -> Some((ws7, "shop#p1")).
    fn nmk_shown_doc(&self) -> Option<(WorkspaceId, String)> {
        let slot = &self.ctl.workspace.slots[self.ctl.active_workspace()];
        if !slot.data.nmk_settings.mode.is_nmk() {
            return None;
        }
        let view = self.ctl.workspace.nmk_view(&slot.data.path)?;
        Some((slot.id, view.center.doc()?.to_owned()))
    }

    /// Whether the shown document is being edited (Cmd+S then saves it).
    pub(super) fn nmk_doc_editing(&self) -> bool {
        self.nmk_shown_doc()
            .is_some_and(|key| self.nmk_drafts.contains_key(&key))
    }

    /// Whether the document has another text than `draft` began from. Example: a commit
    /// changed the step meanwhile, or removed it -> true; its own save under way -> false.
    fn nmk_doc_moved(&self, index: usize, node: &str, draft: &DocDraft) -> bool {
        let text = self.ctl.workspace.nmk_doc_text(index, node);
        !draft.saving && text.is_none_or(|(_, text)| !nmk_doc_text::same(text, &draft.base))
    }

    /// The document's buttons in the center's header, right to left: Edit, or Save and Cancel.
    /// Example: while a save runs -> Save loading, Cancel off.
    pub(super) fn nmk_doc_buttons(&mut self, ui: &mut Ui, node: &str) {
        let language = self.ctl.app_language;
        let index = self.ctl.active_workspace();
        let key = (self.ctl.workspace.slots[index].id, node.to_owned());
        let small = |button: egui_antd::Button<'static>| button.size(egui_antd::Size::Small);
        let Some(draft) = self.nmk_drafts.get(&key) else {
            let text = self.ctl.workspace.nmk_doc_text(index, node);
            let text = text.map(|(_, text)| text.to_owned());
            let edit = small(egui_antd::Button::new(i18n::text(language, "Edit")));
            if let Some(text) = text
                && (ui.add(edit).clicked() || self.ctl.take_document_edit(node))
            {
                let draft = DocDraft {
                    base: text.clone(),
                    text,
                    saving: false,
                    error: None,
                    then: None,
                };
                self.nmk_drafts.insert(key, draft);
            }
            return;
        };
        let ready = draft.dirty() && !self.nmk_doc_moved(index, node, draft);
        let save = small(egui_antd::Button::primary(i18n::text(language, "Save")))
            .enabled(ready)
            .loading(draft.saving);
        let cancel =
            small(egui_antd::Button::new(i18n::text(language, "Cancel"))).enabled(!draft.saving);
        if ui.add(save).clicked() {
            self.nmk_save_doc();
        }
        if ui.add(cancel).clicked() {
            self.nmk_drafts.remove(&key);
        }
    }

    /// Save the shown document's draft, e.g. Cmd+S on an edited step.
    pub(super) fn nmk_save_doc(&mut self) {
        if let Some(key) = self.nmk_shown_doc() {
            self.nmk_save_draft(&key);
        }
    }

    /// Save the draft of `key`; nothing when it is unchanged, saving already, or the document
    /// moved. Example: an edited step -> SaveDoc queued, the editor waits.
    pub(super) fn nmk_save_draft(&mut self, key: &(WorkspaceId, String)) {
        let Some(index) = self.ctl.workspace.slot_index(key.0) else {
            return;
        };
        let Some(draft) = self.nmk_drafts.get(key) else {
            return;
        };
        if !draft.dirty() || draft.saving || self.nmk_doc_moved(index, &key.1, draft) {
            return;
        }
        let action = NmkAction::SaveDoc {
            node: key.1.clone(),
            base: draft.base.clone(),
            text: draft.text.clone(),
        };
        if let Some(draft) = self.nmk_drafts.get_mut(key) {
            draft.saving = true;
            draft.error = None;
        }
        self.nmk_queue(self.ctl.workspace.slots[index].data.path.clone(), action);
    }

    /// Paint the editor of document `node` in place of its text; false when it is not being
    /// edited. Example: the step changed on main -> the notice, the draft on the left, the new
    /// version on the right.
    pub(super) fn nmk_doc_editor(&mut self, ui: &mut Ui, node: &str) -> bool {
        let language = self.ctl.app_language;
        let ws = self.ctl.active_workspace_id();
        let key = (ws, node.to_owned());
        let Some(mut draft) = self.nmk_drafts.remove(&key) else {
            return false;
        };
        let index = self.ctl.active_workspace();
        let moved = self.nmk_doc_moved(index, node, &draft);
        let present = self.ctl.workspace.nmk_doc_text(index, node).is_some();
        if moved {
            let options = egui_antd::AlertOptions {
                status: egui_antd::Status::Warning,
                show_icon: true,
                ..Default::default()
            };
            let title = i18n::text(language, nmk_doc_text::CHANGED);
            let merged = egui_antd::alert_with(ui, title, None, options, |ui| {
                present
                    && ui
                        .add(egui_antd::Button::new(i18n::text(
                            language,
                            "Mark as merged",
                        )))
                        .clicked()
            });
            if merged.inner
                && let Some((_, text)) = self.ctl.workspace.nmk_doc_text(index, node)
            {
                draft.base = text.to_owned();
                draft.error = None;
            }
        } else if let Some(error) = &draft.error {
            let options = egui_antd::AlertOptions {
                status: egui_antd::Status::Error,
                show_icon: true,
                ..Default::default()
            };
            egui_antd::alert_with(ui, error, None, options, |_| ());
        }
        let area = ui.available_rect_before_wrap();
        let (mut left, mut right) = (area, area);
        if moved && present {
            left.max.x = area.center().x - 4.0;
            right.min.x = area.center().x + 4.0;
        }
        // Its own salted child: the editor keeps its focus and IME state when the notice or the
        // new version appears.
        let mut editor = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("nmk-doc-draft")
                .max_rect(left)
                .layout(Layout::top_down(Align::Min)),
        );
        let ime_dirty = super::app_shell_ui::workflow_fragment_editor(
            &mut editor,
            ("nmk-doc-editor", ws, node),
            &mut draft.text,
            effective_editor_font_id(&self.font_settings),
            self.center_surface_accepts_keyboard_input() && !draft.saving,
            left.height(),
        );
        if ime_dirty {
            self.pending_input_repaint = true;
        }
        if moved && present {
            let mut current = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("nmk-doc-current")
                    .max_rect(right)
                    .layout(Layout::top_down(Align::Min)),
            );
            self.nmk_doc(&mut current, node);
        }
        self.nmk_drafts.insert(key, draft);
        true
    }

    /// Settle the saves under way after an event: a refusal shows with its draft; a save whose
    /// load is in closes the editor and does what waited for it. Example: Save in the leave
    /// question, committed -> the clicked document opens.
    pub(super) fn nmk_settle_docs(&mut self) {
        let saving: Vec<(WorkspaceId, String)> = self
            .nmk_drafts
            .iter()
            .filter(|(_, draft)| draft.saving)
            .map(|(key, _)| key.clone())
            .collect();
        for key in saving {
            let Some(index) = self.ctl.workspace.slot_index(key.0) else {
                self.nmk_drafts.remove(&key);
                continue;
            };
            let Some(draft) = self.nmk_drafts.get_mut(&key) else {
                continue;
            };
            match self
                .ctl
                .workspace
                .nmk_settle_doc(index, &key.1, &draft.base)
            {
                None => {}
                Some(Err(error)) => {
                    draft.saving = false;
                    draft.error = Some(error);
                    draft.then = None;
                }
                Some(Ok(())) => {
                    let then = self.nmk_drafts.remove(&key).and_then(|draft| draft.then);
                    if let Some(action) = then {
                        let path = self.ctl.workspace.slots[index].data.path.clone();
                        self.nmk_queue(path, action);
                    }
                }
            }
        }
    }

    /// The spec IDs of the unsaved drafts of workspace `ws`, e.g. ws7 -> ["shop#p1"].
    pub(super) fn nmk_dirty(&self, ws: WorkspaceId) -> impl Iterator<Item = &String> {
        self.nmk_drafts
            .iter()
            .filter(move |((at, _), draft)| *at == ws && draft.dirty())
            .map(|((_, node), _)| node)
    }

    /// Whether the save of draft `key` runs, e.g. right after Save -> true.
    pub(super) fn nmk_saving(&self, key: &(WorkspaceId, String)) -> bool {
        self.nmk_drafts.get(key).is_some_and(|draft| draft.saving)
    }

    /// Where the document of a draft is, as the view shows it. Example: (0, "shop#p1/t1") ->
    /// "Root / work / Export".
    pub(super) fn nmk_draft_title(&mut self, index: usize, node: &str) -> String {
        let path = self.ctl.workspace.slots[index].data.path.clone();
        let model = self.ctl.workspace.nmk_view_model(&path);
        model.map_or_else(|| node.to_owned(), |model| model.doc_title(node))
    }

    /// Queue an action for the runtime, asking first when it leaves an unsaved document; an
    /// editor left unchanged closes. Example: OpenDoc("shop#p2") over an edited shop#p1 -> the
    /// question Cancel / Discard / Save.
    pub(super) fn nmk_act(&mut self, path: &Path, action: NmkAction) {
        if let Some(key) = self.nmk_shown_doc()
            && action.leaves_doc(&key.1)
            && let Some(draft) = self.nmk_drafts.get(&key)
        {
            if draft.dirty() {
                self.ctl.set_active_app_dialog(Some(AppDialog::NmkUnsaved {
                    workspace: path.to_owned(),
                    action,
                }));
                return;
            }
            self.nmk_drafts.remove(&key);
        }
        self.nmk_queue(path.to_owned(), action);
    }

    /// Whether `action` leaves a document whose editor is open; [`Self::nmk_act`] then asks first.
    /// Example: 「编辑」 of another document's panel over an edited one -> true.
    pub(super) fn nmk_leaves_draft(&self, action: &NmkAction) -> bool {
        self.nmk_shown_doc()
            .is_some_and(|key| action.leaves_doc(&key.1) && self.nmk_drafts.contains_key(&key))
    }

    /// The answer to the leave question. Example: (true, OpenDoc("shop#p2")) -> the draft is
    /// saved, shop#p2 opens once it is in; (false, …) -> the draft is dropped, shop#p2 opens.
    pub(super) fn nmk_leave_doc(&mut self, path: PathBuf, action: NmkAction, save: bool) {
        let Some(key) = self.nmk_shown_doc() else {
            return self.nmk_queue(path, action);
        };
        if !save {
            self.nmk_drafts.remove(&key);
            return self.nmk_queue(path, action);
        }
        self.nmk_save_doc();
        // A draft that cannot be saved (the document moved) stays with its notice.
        if let Some(draft) = self.nmk_drafts.get_mut(&key)
            && draft.saving
        {
            draft.then = Some(action);
        }
    }

    /// Queue an action of the NMK view at `path`, e.g. (/w, CloseDoc) -> RuntimeEvent::Action.
    fn nmk_queue(&self, path: PathBuf, action: NmkAction) {
        self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
            RuntimeEvent::Action(path, action),
        )));
    }
}
