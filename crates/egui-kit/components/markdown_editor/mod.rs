//! Native multiline Markdown source editing with document-owned selection and undo history.
//! Keep one `MarkdownEditorState` per open document and pass external updates through it.

mod ime;
mod transaction;

use std::ops::Range;

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::{TextEditOutput, TextEditState};
use egui::{Id, TextEdit, Ui};
use ime::{Candidate, ImeFrame};

/// The native editor output and whether the committed Markdown changed this frame.
pub struct MarkdownEditorOutput {
    /// Native response, galley and on-screen selection, e.g. for painting a line-number gutter.
    pub edit: TextEditOutput,
    /// True when the application should mark its document dirty or reparse it.
    pub text_changed: bool,
}

/// In-progress IME display with a private native undo stack, e.g. `zhong` before `中`.
struct Composition {
    /// Working copy including the preedit range underlined by the native editor.
    text: String,
    /// Native drag, cursor, composition and undo state for the working copy.
    native: TextEditState,
}

/// Retain with the document across route changes or egui context recreation.
#[derive(Default)]
pub struct MarkdownEditorState {
    /// Widget state in coordinates of the committed document, including its undo history.
    native: TextEditState,
    /// Exists only while the OS is editing a candidate.
    composition: Option<Composition>,
    /// Last visible frame, used to discard an interrupted preedit when returning from Preview.
    last_frame: Option<u64>,
}

impl MarkdownEditorState {
    /// Reads the directional selection in committed Unicode characters, e.g. `3..6`.
    pub fn selection(&self) -> Option<CCursorRange> {
        self.native.cursor.char_range()
    }

    /// Places the caret or selects source text, e.g. `CCursorRange::one(CCursor::new(3))`.
    pub fn set_selection(&mut self, selection: CCursorRange) {
        self.cancel_composition();
        self.native.cursor.set_char_range(Some(selection));
    }

    /// Drops unconfirmed OS input, e.g. leaving a document with an open candidate window.
    pub fn cancel_composition(&mut self) {
        self.composition = None;
    }

    /// Applies an external edit by Unicode character range. Invalid or identical edits return false.
    /// For example, `"a中c", 1..2, "文" → "a文c"`. The old revision's undo history expires.
    pub fn replace_range(
        &mut self,
        text: &mut String,
        range: Range<usize>,
        replacement: &str,
    ) -> bool {
        let Some(bytes) = transaction::byte_range(text, range.clone()) else {
            return false;
        };
        if &text[bytes.clone()] == replacement {
            return false;
        }
        self.map_external_edit(range, replacement.chars().count());
        text.replace_range(bytes, replacement);
        true
    }

    /// Accepts a new file revision, e.g. prepending a title shifts an existing selection down.
    /// Common prefix and suffix characters keep their anchors across a whole-document reload.
    pub fn replace_document(&mut self, text: &mut String, replacement: String) -> bool {
        if *text == replacement {
            return false;
        }
        let (range, inserted) = transaction::changed_range(text, &replacement);
        self.map_external_edit(range, inserted);
        *text = replacement;
        true
    }

    /// Rebases the stored selection after an external edit, e.g. `0..0, 2` shifts a caret by two.
    fn map_external_edit(&mut self, range: Range<usize>, inserted: usize) {
        self.cancel_composition();
        let selection = self
            .selection()
            .map(|s| transaction::map_selection(s, range, inserted));
        // The disk/host revision is authoritative. Undoing a keystroke from the old
        // revision would overwrite the external edit with that entire old buffer.
        self.native = TextEditState::default();
        self.native.cursor.set_char_range(selection);
    }

    /// Records an accepted composition as one undo step, e.g. `Title: | → Title: 中|`.
    fn accept_commit(
        &mut self,
        text: &mut String,
        committed: String,
        selection: Option<CCursorRange>,
    ) -> bool {
        let changed = *text != committed;
        if changed {
            // Pin the exact pre-composition revision. Timed native undo snapshots could combine
            // ordinary typing before composition with this IME commit.
            let before = self
                .selection()
                .unwrap_or_else(|| CCursorRange::one(CCursor::end_of_str(text)));
            let mut undo = self.native.undoer();
            undo.add_undo(&(before, std::mem::replace(text, committed)));
            self.native.set_undoer(undo);
        }
        self.native.cursor.set_char_range(selection);
        changed
    }

    /// Draws with a stable widget id, e.g. `state.show(ui, id, &mut text, |e| e.code_editor())`.
    /// The callback configures the native TextEdit, including fonts, input locking and read-only mode.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        id: Id,
        text: &mut String,
        configure: impl for<'a> FnOnce(TextEdit<'a>) -> TextEdit<'a>,
    ) -> MarkdownEditorOutput {
        let frame = ui.ctx().cumulative_frame_nr();
        let focused = ui.memory(|m| m.owns_ime_events(id));
        if !focused
            || self
                .last_frame
                .is_some_and(|last| frame != last && frame != last.saturating_add(1))
        {
            self.cancel_composition();
        }
        self.last_frame = Some(frame);
        let ime = if focused {
            ui.input(|i| ImeFrame::from_events(&i.events))
        } else {
            ImeFrame::default()
        };
        if ime.candidate == Candidate::Closed && !ime.committed {
            // Render cancellation against the original selection in this pass so selected text
            // does not briefly disappear on platforms that report an empty preedit.
            self.cancel_composition();
        }
        if (ime.committed || ime.candidate == Candidate::Editing) && self.composition.is_none() {
            // Only IME needs a draft. Native TextEdit puts candidate strings in its buffer and
            // takes timed undo snapshots; keep both apart from the committed file and its history.
            let mut native = TextEditState::default();
            native.cursor = self.native.cursor;
            self.composition = Some(Composition {
                text: text.clone(),
                native,
            });
        }

        let (buffer, native) = match self.composition.as_mut() {
            Some(draft) => (&mut draft.text, &draft.native),
            None => (&mut *text, &self.native),
        };
        native.clone().store(ui.ctx(), id);
        // Some integrations forward a commit as both Ime and Text. Scope the filtered event
        // batch to TextEdit so that other input consumers still receive the platform events.
        let original_events = if ime.committed {
            ui.input_mut(|i| {
                ime::without_commit_echo(&i.events)
                    .map(|events| std::mem::replace(&mut i.events, events))
            })
        } else {
            None
        };
        let mut edit = configure(TextEdit::multiline(buffer)).id(id).show(ui);
        if let Some(events) = original_events {
            ui.input_mut(|i| i.events = events);
        }
        let mut text_changed = edit.response.changed();
        if let Some(draft) = &mut self.composition {
            text_changed = false;
            draft.native = edit.state.clone();
            if !edit.response.has_focus()
                || !edit.response.enabled()
                || !edit.response.sense.interactive()
            {
                self.cancel_composition();
                ui.ctx().request_repaint();
            } else if ime.committed {
                let selection = edit.state.cursor.char_range();
                let (committed, selection) = if ime.candidate == Candidate::Editing {
                    // A backend can accept one word and start the next in a single paint. The
                    // native selection covers only the new candidate following the accepted text.
                    let range = selection.unwrap_or_default();
                    let mut committed = draft.text.clone();
                    let [start, end] = range.sorted_cursors();
                    if let Some(bytes) =
                        transaction::byte_range(&committed, start.index.0..end.index.0)
                    {
                        committed.replace_range(bytes, "");
                    }
                    (committed, Some(CCursorRange::one(start)))
                } else {
                    (self.composition.take().unwrap().text, selection)
                };
                text_changed = self.accept_commit(text, committed, selection);
            }
        } else if edit.response.has_focus() || text_changed || self.selection().is_none() {
            // TextEdit collapses an unfocused selection internally. The document must keep its
            // complete selection while Preview, a toolbar or another widget has keyboard focus.
            self.native = edit.state.clone();
        }
        if self.composition.is_none() {
            edit.state = self.native.clone();
            edit.state.clone().store(ui.ctx(), id);
        }
        MarkdownEditorOutput { edit, text_changed }
    }
}
