//! Drives the workspace Markdown route through egui frames and the application event queue.

use super::*;
use std::thread;

/// Paints the current workspace view with native input, e.g. a click -> focused editor.
/// The returned shapes allow hit testing against the rendered text position.
fn paint(app: &mut GsdvGuiApp, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(640.0, 400.0),
        )),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        app.process_logic_events(&ui.ctx().clone());
        let mode = app.ctl.current_workspace().unwrap().center_mode;
        app.workspace_center_surface(ui, mode);
    });
    output.textures_delta.clear();
    output
}

/// Waits for a queued disk operation to merge, e.g. save -> clean document.
fn wait_for(app: &mut GsdvGuiApp, ctx: &egui::Context, ready: impl Fn(&DocumentState) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready(&app.ctl.workspace.slots[0].document) {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for Markdown file operation"
        );
        app.drain_app_events(ctx, Instant::now(), Duration::from_millis(20));
        thread::sleep(Duration::from_millis(5));
    }
}

/// Runs the editable surface from a real file through composition, undo, save, preview and reload.
/// Example: a Chinese commit -> one undo restores the original text and selection.
#[test]
fn markdown_editor_workspace_round_trip() {
    let root = app_test_root("markdown-editor-workspace");
    let note = root.join("note.md");
    fs::write(&note, "initial").unwrap();
    let mut workspace = test_workspace();
    workspace.path = root.clone();
    workspace.center_mode = CenterMode::Editor;
    workspace.selected_file = Some(PathBuf::from("note.md"));
    workspace.markdown_outline_collapsed = true;
    let mut app = GsdvGuiApp::from(InitialGuiData {
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
    });
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    app.ensure_active_document_loaded();
    wait_for(&mut app, &ctx, |doc| doc.text == "initial");

    let layout = paint(&mut app, &ctx, vec![]);
    let pos = layout
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "initial" => {
                Some(text.pos + egui::vec2(3.0, 3.0))
            }
            _ => None,
        })
        .expect("Markdown source painted in workspace Editor");
    for pressed in [true, false] {
        paint(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    let shortcut = |key| key_input(key, egui::Modifiers::COMMAND).events;
    paint(&mut app, &ctx, shortcut(egui::Key::A));
    assert_eq!(
        app.docs[&app.ctl.workspace.slots[0].id]
            .editor
            .selection()
            .unwrap()
            .as_sorted_char_range()
            .end
            .0,
        7
    );

    let ime = |text: &str| egui::Event::Ime(egui::ImeEvent::Commit(text.to_owned()));
    paint(
        &mut app,
        &ctx,
        vec![egui::Event::Ime(egui::ImeEvent::Preedit {
            text: "zhongwen".into(),
            active_range_chars: Some(0..8),
        })],
    );
    assert_eq!(app.ctl.workspace.slots[0].document.text, "initial");
    assert!(app.pending_markdown_reparse.is_empty());
    assert!(!app.ctl.workspace.slots[0].document.is_dirty());
    paint(&mut app, &ctx, vec![ime("中文")]);
    assert_eq!(app.ctl.workspace.slots[0].document.text, "中文");
    assert!(app.ctl.workspace.slots[0].document.is_dirty());
    paint(&mut app, &ctx, shortcut(egui::Key::Z));
    assert_eq!(app.ctl.workspace.slots[0].document.text, "initial");
    assert!(!app.ctl.workspace.slots[0].document.is_dirty());
    paint(&mut app, &ctx, shortcut(egui::Key::A));
    paint(&mut app, &ctx, vec![ime("中文")]);

    // Save and reparse consume the same owner events used by the shell.
    app.queue_frontend_event(AppEvent::InputUiCommand(UiCommand::SaveDocument));
    app.queue_frontend_event(AppEvent::ProcessPendingMarkdownReparse);
    wait_for(&mut app, &ctx, |doc| doc.saved_text == "中文");
    assert_eq!(fs::read_to_string(&note).unwrap(), "中文");
    paint(
        &mut app,
        &ctx,
        key_input(egui::Key::ArrowLeft, egui::Modifiers::SHIFT).events,
    );
    let selection = app.docs[&app.ctl.workspace.slots[0].id]
        .editor
        .selection()
        .unwrap();
    assert_eq!(selection.primary.index.0, 1);
    assert_eq!(selection.secondary.index.0, 2);

    app.queue_frontend_event(AppEvent::InputUiCommand(
        UiCommand::ToggleMarkdownEditorPreview,
    ));
    let mut preview = paint(&mut app, &ctx, vec![]);
    assert_eq!(
        app.ctl.current_workspace().unwrap().center_mode,
        CenterMode::Preview
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while !preview.shapes.iter().any(
        |shape| matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text().contains("中文")),
    ) {
        assert!(
            Instant::now() < deadline,
            "preview did not paint the committed text"
        );
        thread::sleep(Duration::from_millis(5));
        preview = paint(&mut app, &ctx, vec![]);
    }
    app.queue_frontend_event(AppEvent::InputUiCommand(
        UiCommand::ToggleMarkdownEditorPreview,
    ));
    paint(&mut app, &ctx, vec![]);
    assert_eq!(
        app.ctl.current_workspace().unwrap().center_mode,
        CenterMode::Editor
    );
    assert_eq!(
        app.docs[&app.ctl.workspace.slots[0].id]
            .editor
            .selection()
            .unwrap(),
        selection
    );

    fs::write(&note, "新中文").unwrap();
    app.ctl
        .reload_clean_selected_documents(&BTreeSet::from([0]));
    wait_for(&mut app, &ctx, |doc| doc.text == "新中文");
    paint(&mut app, &ctx, vec![]);
    let reloaded = app.docs[&app.ctl.workspace.slots[0].id]
        .editor
        .selection()
        .unwrap();
    assert_eq!(reloaded.primary.index.0, 2);
    assert_eq!(reloaded.secondary.index.0, 3);
    assert!(!app.ctl.workspace.slots[0].document.is_dirty());
    drop(app);
    fs::remove_dir_all(root).unwrap();
}
