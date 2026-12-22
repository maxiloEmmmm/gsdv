//! Exercises egui input, the application drain and the rendered workspace route together.

use super::*;

/// Sends a native side-button press and release through the input parser, e.g. Extra1 -> Back.
fn side_click(button: egui::PointerButton) -> Vec<egui::Event> {
    [true, false]
        .map(|pressed| egui::Event::PointerButton {
            pos: egui::pos2(16.0, 16.0),
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        })
        .into()
}

/// Drains and paints the actual center panel, e.g. B/Editor -> its draft.
fn assert_frame(app: &mut GsdvGuiApp, ctx: &egui::Context, events: Vec<egui::Event>, label: &str) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(900.0, 600.0),
        )),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        if ctx.current_pass_index() == 0 {
            let request = app
                .input_runtime_request(ctx, ctx.input(Clone::clone))
                .unwrap();
            for event in process_input_runtime_request(request) {
                app.queue_frontend_event(event);
            }
            app.process_logic_events(ctx);
        }
        app.center_panel(ui);
    });
    output.textures_delta.clear();
    let labels: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        })
        .collect();
    assert!(
        labels.iter().any(|text| text.contains(label)),
        "missing {label:?} in {labels:?}"
    );
}

/// Covers page replacement, cross-workspace history, modal capture and removal of stale destinations.
/// Example: A/Preview -> B/Editor -> Back -> A/Preview.
#[test]
fn root_router_restores_painted_workspace_pages() {
    let base = app_test_root("router-frames");
    let mut left = test_workspace();
    left.path = base.join("left");
    left.center_mode = CenterMode::Editor;
    left.markdown_outline_collapsed = true;
    let mut right = left.clone();
    right.path = base.join("right");
    fs::create_dir_all(&left.path).unwrap();
    fs::create_dir_all(&right.path).unwrap();
    let right_path = right.path.clone();
    let mut app = GsdvGuiApp::from(InitialGuiData {
        active_workspace: 0,
        workspaces: vec![left, right],
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
    });
    app.ctl.app_language = AppLanguage::English;
    app.ctl.workspace.slots[1].document.text = "unsaved right draft".to_owned();
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    let preview = "Select a markdown file to preview rendered content.";
    let draft = "unsaved right draft";
    let back = || side_click(egui::PointerButton::Extra1);
    let forward = || side_click(egui::PointerButton::Extra2);

    app.queue_frontend_event(AppEvent::InputUiCommand(
        UiCommand::ToggleMarkdownEditorPreview,
    ));
    assert_frame(&mut app, &ctx, vec![], preview);
    app.queue_frontend_event(AppEvent::WorkspaceAction(
        right_path,
        WorkspaceAction::Switch,
    ));
    assert_frame(&mut app, &ctx, vec![], draft);

    app.queue_frontend_event(AppEvent::InputUiCommand(UiCommand::OpenHelp));
    assert_frame(&mut app, &ctx, vec![], draft);
    assert_frame(&mut app, &ctx, back(), draft);
    app.queue_frontend_event(AppEvent::InputUiCommand(UiCommand::CloseTopLayer));
    assert_frame(&mut app, &ctx, vec![], draft);
    assert_frame(&mut app, &ctx, back(), preview);
    assert_frame(&mut app, &ctx, forward(), draft);

    // Removing the left workspace shifts B into slot zero. Both directions must still paint B.
    app.queue_frontend_event(AppEvent::Workspace(
        WorkspaceEvent::WorkspaceCloseSidecarsDeleted {
            ws: app.ctl.workspace.slots[0].id,
            result: Ok(()),
        },
    ));
    assert_frame(&mut app, &ctx, vec![], draft);
    assert_frame(&mut app, &ctx, back(), draft);
    assert_frame(&mut app, &ctx, forward(), draft);
    assert!(!app.ctl.router.can_back());
    assert!(!app.ctl.router.can_forward());
    drop(app);
    fs::remove_dir_all(base).unwrap();
}

/// A workspace owns its graph mode and its previous page. Example: NMK A -> editor B -> NMK A -> original draft.
#[test]
fn nmk_workspace_restores_routes_and_keeps_agent_shortcuts_local() {
    let base = app_test_root("nmk-route-frames");
    let mut left = test_workspace();
    left.path = base.join("left");
    left.center_mode = CenterMode::Editor;
    left.markdown_outline_collapsed = true;
    let mut right = left.clone();
    right.path = base.join("right");
    fs::create_dir_all(&left.path).unwrap();
    fs::create_dir_all(&right.path).unwrap();
    let left_path = left.path.clone();
    let right_path = right.path.clone();
    let mut app = GsdvGuiApp::from(InitialGuiData {
        active_workspace: 0,
        workspaces: vec![left, right],
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
    });
    app.ctl.app_language = AppLanguage::English;
    app.ctl.workspace.slots[0].document.text = "left unsaved draft".into();
    app.ctl.workspace.slots[1].document.text = "right unsaved draft".into();
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    // The NMK center of a fresh ledger (NS Main, no N or M yet).
    let nmk_center = "Click an NS to open its main dialogue";
    assert_frame(&mut app, &ctx, vec![], "left unsaved draft");
    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
        RuntimeEvent::Mode(left_path.clone(), gsdv_core::nmk_model::WorkspaceMode::Nmk),
    )));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.ctl.workspace.slots[0].data.nmk_settings.mode.is_nmk() {
        app.process_logic_events(&ctx);
        assert!(Instant::now() < deadline, "NMK entry did not complete");
        std::thread::yield_now();
    }
    assert_frame(&mut app, &ctx, vec![], nmk_center);
    let request = app
        .input_runtime_request(&ctx, key_input(egui::Key::Num2, egui::Modifiers::ALT))
        .unwrap();
    assert!(request.nmk_mode);
    assert!(request.terminal_input_target.is_none());
    assert!(process_input_runtime_request(request).is_empty());
    app.ctl
        .spawn_terminal_host_for_workspace(0, TerminalSurfaceKind::Agent);
    assert!(
        app.ctl
            .workspace
            .slots
            .iter()
            .all(|slot| slot.terminal_spawns.is_empty())
    );
    app.queue_frontend_event(AppEvent::WorkspaceAction(
        right_path,
        WorkspaceAction::Switch,
    ));
    assert_frame(&mut app, &ctx, vec![], "right unsaved draft");
    app.queue_frontend_event(AppEvent::WorkspaceAction(
        left_path.clone(),
        WorkspaceAction::Switch,
    ));
    assert_frame(&mut app, &ctx, vec![], nmk_center);
    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
        RuntimeEvent::Mode(left_path, gsdv_core::nmk_model::WorkspaceMode::Agents),
    )));
    assert_frame(&mut app, &ctx, vec![], "left unsaved draft");
    drop(app);
    fs::remove_dir_all(base).unwrap();
}
