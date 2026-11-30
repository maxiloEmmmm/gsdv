#![cfg(feature = "markdown-editor")]

use std::path::Path;
use std::sync::Arc;

use egui::text::{CCursor, CCursorRange};
use egui::{Event, FontFamily, Id, ImeEvent, Key, Modifiers};
use egui_kit::components::markdown_editor::MarkdownEditorState;
use egui_kittest::{Harness, kittest::Queryable as _};

/// Real editor + Preview routes. Example: type into Editor, visit Preview, then return.
#[derive(Default)]
struct App {
    /// Committed document shared with Preview.
    text: String,
    /// State owned by that document, even when its widget is absent.
    editor: MarkdownEditorState,
    /// Navigation flag for the current page.
    preview: bool,
    /// Allows a toolbar or modal to disable editing.
    disabled: bool,
    /// Last visible native editor galley, including composition text.
    displayed: String,
    /// Number of notified document changes across all passes.
    edits: usize,
}

/// Creates the real UI with keyboard focus available through AccessKit, e.g. `harness("# Notes")`.
fn harness(text: &str) -> Harness<'static, App> {
    Harness::builder()
        .with_size(egui::vec2(480.0, 210.0))
        .with_theme(egui::Theme::Light)
        .with_context_setup(|ctx| {
            // Load available CJK glyphs so the accepted candidate is legible in the captured image.
            let paths = [
                "/System/Library/Fonts/STHeiti Light.ttc",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "C:/Windows/Fonts/msyh.ttc",
            ];
            if let Some(font) = paths.iter().find_map(|path| std::fs::read(path).ok()) {
                let mut fonts = egui::FontDefinitions::default();
                fonts
                    .font_data
                    .insert("cjk".into(), Arc::new(egui::FontData::from_owned(font)));
                for family in [FontFamily::Proportional, FontFamily::Monospace] {
                    fonts.families.entry(family).or_default().push("cjk".into());
                }
                ctx.set_fonts(fonts);
            } else {
                // Minimal CI images may omit system CJK fonts; input assertions still apply.
                ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
            }
        })
        .build_ui_state(
            |ui, app: &mut App| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut app.preview, false, "Editor");
                    ui.selectable_value(&mut app.preview, true, "Preview");
                });
                if app.preview {
                    ui.heading("Preview");
                    ui.label(&app.text);
                } else {
                    let label = ui.label("Markdown source");
                    let output = app
                        .editor
                        .show(ui, Id::unique("document"), &mut app.text, |e| {
                            e.code_editor()
                                .desired_rows(8)
                                .desired_width(f32::INFINITY)
                                .interactive(!app.disabled)
                        });
                    output.edit.response.response.labelled_by(label.id);
                    app.displayed = output.edit.galley.text().to_owned();
                    app.edits += usize::from(output.text_changed);
                }
            },
            App {
                text: text.into(),
                ..App::default()
            },
        )
}

/// Sends a candidate string through egui's real IME event path, e.g. `"ni"`.
fn preedit(h: &mut Harness<'_, App>, candidate: &str) {
    h.event(Event::Ime(ImeEvent::Preedit {
        text: candidate.into(),
        active_range_chars: None,
    }));
    h.step();
}

/// Captures the GPU-rendered view outside the source tree, e.g. `ime-committed.png`.
fn capture(h: &mut Harness<'_, App>, name: &str) -> image::RgbaImage {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/egui-kit/screenshots/editor");
    std::fs::create_dir_all(&dir).unwrap();
    let image = h.render().unwrap();
    image.save(dir.join(format!("{name}.png"))).unwrap();
    image
}

/// Tests a long-running Pinyin composition, a single undo and a redo, e.g. `zhong → 中`.
#[test]
fn ime_commits_once_and_undo_skips_preedit_snapshots() {
    let mut h = harness("# Notes\n\nInput: ");
    h.get_by_label("Markdown source").focus();
    h.step();
    h.event(Event::Text("A".into()));
    h.step();
    let original = h.state().text.clone();
    let edits = h.state().edits;
    preedit(&mut h, "zh");
    assert_eq!(h.state().text, original);
    preedit(&mut h, "zhong");
    for _ in 0..70 {
        h.step();
    }
    assert_eq!(h.state().edits, edits);
    assert_eq!(h.state().displayed, format!("{original}zhong"));
    let preedit_frame = capture(&mut h, "ime-preedit");
    h.event(Event::Ime(ImeEvent::Commit("中".into())));
    h.step();
    assert_eq!(h.state().text, format!("{original}中"));
    assert_eq!(h.state().edits, edits + 1);
    assert_ne!(preedit_frame, capture(&mut h, "ime-committed"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.step();
    assert_eq!(h.state().text, original);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    h.step();
    assert_eq!(h.state().text, format!("{original}中"));
}

/// Checks external edit mapping with a directed selection crossing UTF-8 boundaries.
#[test]
fn external_transactions_rebase_selection_and_discard_stale_undo() {
    let mut h = harness("a中界z");
    h.get_by_label("Markdown source").focus();
    h.step();
    let backward = CCursorRange::two(CCursor::new(3), CCursor::new(1));
    h.state_mut().editor.set_selection(backward);
    h.step();
    let app = h.state_mut();
    assert!(app.editor.replace_range(&mut app.text, 0..0, "序"));
    assert!(
        app.editor
            .replace_document(&mut app.text, "¶序a中界z".into())
    );
    assert!(!app.editor.replace_range(&mut app.text, 99..100, "bad"));
    h.step();
    let selection = h.state().editor.selection().unwrap();
    assert_eq!(
        (selection.primary.index.0, selection.secondary.index.0),
        (3, 5)
    );
    assert_eq!(selection.slice_str(&h.state().text), "中界");
    capture(&mut h, "external-selection");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.step();
    assert_eq!(h.state().text, "¶序a中界z");
    h.event(Event::Text("OK".into()));
    h.step();
    assert_eq!(h.state().text, "¶序aOKz");
}

/// Navigates through actual tabs, e.g. a draft at `abc|def` disappears on returning from Preview.
#[test]
fn preview_roundtrip_restores_selection_and_cancels_candidate() {
    let mut h = harness("# Start\n\nabcdef");
    h.get_by_label("Markdown source").focus();
    h.step();
    h.key_press(Key::ArrowLeft);
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowLeft);
    h.step();
    let selection = h.state().editor.selection().unwrap();
    assert_eq!(selection.slice_str(&h.state().text), "e");
    preedit(&mut h, "e");
    h.get_by_label("Preview").click();
    h.step();
    assert!(h.state().preview);
    capture(&mut h, "preview");
    h.get_by_label("Editor").click();
    h.step();
    h.get_by_label("Markdown source").focus();
    h.step();
    assert_eq!(h.state().editor.selection(), Some(selection));
    assert_eq!(h.state().displayed, "# Start\n\nabcdef");
    capture(&mut h, "restored-selection");
    h.state_mut().disabled = true;
    h.event(Event::Ime(ImeEvent::Commit("漏".into())));
    h.step();
    assert_eq!(h.state().text, "# Start\n\nabcdef");
    h.state_mut().disabled = false;
    h.step();
    h.get_by_label("Markdown source").focus();
    h.step();
    h.event(Event::Text("X".into()));
    h.step();
    assert_eq!(h.state().text, "# Start\n\nabcdXf");
}

/// Processes a real platform event batch, e.g. one candidate accepted as another starts.
#[test]
fn batched_commit_exposes_accepted_word_before_the_next_candidate() {
    let mut h = harness("note ");
    h.get_by_label("Markdown source").focus();
    h.step();
    preedit(&mut h, "zhong");
    h.input_mut().events.extend([
        Event::Ime(ImeEvent::Commit("中".into())),
        Event::Text("中".into()),
        Event::Ime(ImeEvent::Preedit {
            text: "wen".into(),
            active_range_chars: None,
        }),
    ]);
    h.step();
    assert_eq!(h.state().text, "note 中");
    assert_eq!(h.state().displayed, "note 中wen");
    preedit(&mut h, "");
    assert_eq!(h.state().displayed, "note 中");
    h.event(Event::Ime(ImeEvent::Commit("文".into())));
    h.step();
    assert_eq!(h.state().text, "note 中文");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.step();
    assert_eq!(h.state().text, "note 中");
}
