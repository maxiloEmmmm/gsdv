//! Exercises the workspace overlay stack using real egui frames and the application drain.

use super::*;

/// Drains native input then collects actual painted text in visual order. Example: Esc -> drawer.
fn overlay_frame(
    app: &mut GsdvGuiApp,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> Vec<String> {
    overlay_frame_with_modifiers(app, ctx, events, egui::Modifiers::NONE)
}

/// Paints modifier-only input, e.g. holding Alt while Spotlight controls are visible.
fn overlay_frame_with_modifiers(
    app: &mut GsdvGuiApp,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    modifiers: egui::Modifiers,
) -> Vec<String> {
    overlay_output(app, ctx, events, modifiers, egui::vec2(1024.0, 768.0))
        .shapes
        .iter()
        .filter_map(|shape| {
            if let egui::Shape::Text(text) = &shape.shape {
                Some(text.galley.text().to_owned())
            } else {
                None
            }
        })
        .collect()
}

/// Drive the native overlay stack at a chosen viewport. Example: a short form clips its last field.
fn overlay_output(
    app: &mut GsdvGuiApp,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    modifiers: egui::Modifiers,
    size: egui::Vec2,
) -> egui::FullOutput {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events: std::iter::once(egui::Event::ModifiersChanged(modifiers))
                .chain(events)
                .collect(),
            ..Default::default()
        },
        |_| {
            if ctx.current_pass_index() == 0 {
                let request = app
                    .input_runtime_request(ctx, ctx.input(Clone::clone))
                    .unwrap();
                for event in process_input_runtime_request(request) {
                    app.queue_frontend_event(event);
                }
                app.process_logic_events(ctx);
            }
            app.paint_layers(ctx);
            app.toast_overlay(ctx);
        },
    );
    output.textures_delta.clear();
    output
}

/// Checks drawing order and input ownership. Example: drawer + dialog + toast -> Esc removes the dialog.
#[test]
fn painted_overlay_stack_routes_escape_and_expires_only_the_old_toast() {
    let mut left = test_workspace();
    left.path = PathBuf::from("/tmp/overlay-e2e-left");
    let mut right = left.clone();
    right.path = PathBuf::from("/tmp/overlay-e2e-right");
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
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    app.ctl.app_language = AppLanguage::English;
    app.open_notifications();
    app.ctl.set_active_app_dialog(Some(AppDialog::Message {
        title: "Local message".into(),
        message: "Overlay test dialog".into(),
    }));
    app.ctl
        .push_toast("Overlay test toast", ToastLevel::Success);
    // egui measures newly opened windows on their first pass before showing them.
    overlay_frame(&mut app, &ctx, vec![]);
    let labels = overlay_frame(&mut app, &ctx, vec![]);
    // Check actual glyph bounds so a body starting under its title cannot pass on paint order alone.
    let output = overlay_output(
        &mut app,
        &ctx,
        vec![],
        egui::Modifiers::NONE,
        egui::vec2(1024.0, 768.0),
    );
    let glyphs = |label: &str| {
        output
            .shapes
            .iter()
            .find_map(|item| {
                if let egui::Shape::Text(text) = &item.shape
                    && text.galley.text() == label
                {
                    Some(text.visual_bounding_rect())
                } else {
                    None
                }
            })
            .expect("visible modal text")
    };
    assert!(glyphs("Local message").bottom() < glyphs("Overlay test dialog").top());
    let positions = [
        "No notifications",
        "Overlay test dialog",
        "Overlay test toast",
    ]
    .map(|label| {
        labels
            .iter()
            .position(|text| text == label)
            .unwrap_or_else(|| panic!("missing {label:?} in {labels:?}"))
    });
    assert!(
        positions[0] < positions[1] && positions[1] < positions[2],
        "{labels:?}"
    );

    app.queue_frontend_event(AppEvent::WorkspaceAction(
        right_path,
        WorkspaceAction::Switch,
    ));
    let labels = overlay_frame(&mut app, &ctx, vec![]);
    assert!(!labels.iter().any(|text| text == "Overlay test dialog"));
    assert!(labels.iter().any(|text| text == "Overlay test toast"));
    app.queue_frontend_event(AppEvent::WorkspaceAction(
        left_path,
        WorkspaceAction::Switch,
    ));
    overlay_frame(&mut app, &ctx, vec![]);
    let labels = overlay_frame(&mut app, &ctx, vec![]);
    assert!(labels.iter().any(|text| text == "Overlay test dialog"));

    let labels = overlay_frame(
        &mut app,
        &ctx,
        key_input(egui::Key::Escape, egui::Modifiers::NONE).events,
    );
    assert!(!labels.iter().any(|text| text == "Overlay test dialog"));
    assert!(labels.iter().any(|text| text == "No notifications"));
    assert!(labels.iter().any(|text| text == "Overlay test toast"));

    let old_id = app.ctl.push_global_layer(AppLayer::Toast(Toast {
        message: "same text".into(),
        level: gsdv_core::workspace::model::ToastLevel::Success,
        created_at: Instant::now() - shared::notifications::TOAST_LIFETIME,
    }));
    let new_id = app.ctl.push_global_layer(AppLayer::Toast(Toast {
        message: "same text".into(),
        level: gsdv_core::workspace::model::ToastLevel::Success,
        created_at: Instant::now(),
    }));
    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::ExpireToast(old_id)));
    let labels = overlay_frame(&mut app, &ctx, vec![]);
    assert_eq!(
        labels
            .iter()
            .filter(|text| text.as_str() == "same text")
            .count(),
        1
    );
    assert!(app.ctl.overlays.get_mut(old_id).is_none());
    assert!(app.ctl.overlays.get_mut(new_id).is_some());
}

/// Exercises the shared gallery through native frames, asynchronous decodes, and a close/reopen.
/// Example: close a gallery during decode -> late pixels enter the cache without reopening the old viewer.
#[test]
fn image_gallery_stack_owns_navigation_and_late_decodes() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
    });
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    ctx.input_mut(|input| input.max_texture_side = local_image::MAX_IMAGE_DIMENSION as usize);
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let first = assets.join("gsdv-icon.png");
    let second = assets.join("hajimi.png");
    for path in [&first, &second] {
        app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::RequestLocalImage {
            path: path.clone(),
            gallery: true,
        }));
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.ctl.local_images.ready(path).is_none() {
            assert!(
                Instant::now() < deadline,
                "image failed to decode: {path:?}"
            );
            overlay_frame(&mut app, &ctx, vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let old = app.ctl.layer_id(LayerKind::ImageGallery).unwrap();
    let grip = ctx
        .read_response(egui::Id::unique(("gallery resize", old)))
        .expect("gallery exposes a resize grip")
        .rect
        .center();
    let pointer = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    overlay_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(grip)]);
    overlay_frame(&mut app, &ctx, vec![pointer(grip, true)]);
    let end = grip - egui::vec2(42.0, 32.0);
    overlay_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(end)]);
    overlay_frame(&mut app, &ctx, vec![pointer(end, false)]);
    let size = app
        .ctl
        .image_gallery()
        .unwrap()
        .1
        .window_size
        .expect("drag resizes the gallery");
    assert!(size[0] < 920.0 && size[1] < 680.0, "{size:?}");
    let labels = overlay_frame(
        &mut app,
        &ctx,
        key_input(egui::Key::ArrowRight, egui::Modifiers::NONE).events,
    );
    assert!(
        labels
            .iter()
            .any(|text| text == &second.display().to_string())
    );
    assert!(labels.iter().any(|text| text == "2/2"));

    let pending = assets.join("showcase/agent-row-column-split.png");
    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::RequestLocalImage {
        path: pending.clone(),
        gallery: true,
    }));
    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::CloseOverlay(old)));
    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::RequestLocalImage {
        path: first.clone(),
        gallery: true,
    }));
    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::CloseOverlay(old)));
    overlay_frame(&mut app, &ctx, vec![]);
    let reopened = app.ctl.layer_id(LayerKind::ImageGallery).unwrap();
    assert_ne!(old, reopened);
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.ctl.local_images.ready(&pending).is_none() {
        assert!(Instant::now() < deadline);
        overlay_frame(&mut app, &ctx, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        app.ctl.image_gallery().unwrap().1.paths.as_slice(),
        &[first]
    );
    let labels = overlay_frame(
        &mut app,
        &ctx,
        key_input(egui::Key::Escape, egui::Modifiers::NONE).events,
    );
    assert!(app.ctl.image_gallery().is_none());
    assert!(!labels.iter().any(|text| text == "Image Gallery"));
}

/// A timer layer spans warning and rest without capturing Escape. Example: Spotlight + Help + rest.
#[test]
fn pomodoro_warning_and_rest_use_passive_layers() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
    });
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    app.ctl.app_language = AppLanguage::English;
    app.ctl.runtime_settings.pomodoro_enabled = true;
    app.ctl.runtime_settings.pomodoro_work_minutes = 1;
    app.ctl.runtime_settings.pomodoro_warning_remaining_percent = 20;
    app.ctl
        .pomodoro
        .start_working(Instant::now() - Duration::from_secs(49));
    app.ctl.set_active_app_dialog(Some(AppDialog::Message {
        title: "Pomodoro dialog".into(),
        message: "Keep my focus".into(),
    }));
    overlay_frame(&mut app, &ctx, vec![]);
    let warning = overlay_frame(&mut app, &ctx, vec![]);
    let warning_id = app.ctl.layer_id(LayerKind::Pomodoro).unwrap();
    assert!(
        warning
            .iter()
            .any(|text| text == &POMODORO_PEEK_ORBIT_TEXT.chars().next().unwrap().to_string())
    );
    assert_eq!(app.ctl.top_input_layer().unwrap().1, LayerKind::App);

    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::StartPomodoroRest));
    overlay_frame(&mut app, &ctx, vec![]);
    app.ctl.set_spotlight_route(true);
    app.queue_frontend_event(AppEvent::AdvancePomodoroAnimation);
    overlay_frame(&mut app, &ctx, vec![]);
    let rest = overlay_frame(&mut app, &ctx, vec![]);
    let rest_id = app.ctl.layer_id(LayerKind::Pomodoro).unwrap();
    assert_ne!(warning_id, rest_id);
    assert!(
        rest.iter().any(|text| text.starts_with("Resting ")),
        "{rest:?}"
    );

    let labels = overlay_frame(
        &mut app,
        &ctx,
        key_input(egui::Key::Escape, egui::Modifiers::NONE).events,
    );
    assert!(!labels.iter().any(|text| text == "Keep my focus"));
    assert_eq!(app.ctl.layer_id(LayerKind::Pomodoro), Some(rest_id));
    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::StartPomodoroWork));
    overlay_frame(&mut app, &ctx, vec![]);
    assert!(app.ctl.layer_id(LayerKind::Pomodoro).is_none());
}

/// Checks Alt-only transitions and keyboard ownership, e.g. release Alt above Help -> Help stays open.
#[test]
fn held_alt_actions_render_only_in_fullscreen_or_spotlight() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
    });
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    app.ctl.app_language = AppLanguage::English;
    let paint = |app: &mut GsdvGuiApp, modifiers| {
        overlay_frame_with_modifiers(app, &ctx, vec![], modifiers)
    };
    assert!(
        !paint(&mut app, egui::Modifiers::ALT)
            .iter()
            .any(|label| label == "Rest")
    );
    app.queue_frontend_event(AppEvent::InputUiCommand(UiCommand::ToggleAppFullscreen));
    paint(&mut app, egui::Modifiers::ALT);
    paint(&mut app, egui::Modifiers::ALT);
    let labels = paint(&mut app, egui::Modifiers::ALT);
    assert!(
        labels.iter().any(|label| label == "Rest"),
        "labels={labels:?}, fullscreen={}, layer={:?}, input={:?}",
        app.app_fullscreen,
        app.ctl.layer_id(LayerKind::WorkspaceActions),
        ctx.input(|i| (i.focused, i.modifiers))
    );
    assert!(app.ctl.top_input_layer().is_none());
    app.queue_frontend_event(AppEvent::InputUiCommand(UiCommand::OpenHelp));
    paint(&mut app, egui::Modifiers::ALT);
    let help = app.ctl.top_input_layer().unwrap();
    assert_eq!(help.1, LayerKind::App);
    let released = paint(&mut app, egui::Modifiers::NONE);
    assert!(!released.iter().any(|label| label == "Rest"));
    assert_eq!(app.ctl.top_input_layer(), Some(help));
    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::CloseOverlay(help.0)));
    app.queue_frontend_event(AppEvent::InputUiCommand(UiCommand::ToggleAppFullscreen));
    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::SetSpotlight(true)));
    paint(&mut app, egui::Modifiers::ALT);
    paint(&mut app, egui::Modifiers::ALT);
    assert!(
        paint(&mut app, egui::Modifiers::ALT)
            .iter()
            .any(|label| label == "Rest")
    );
    app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::SetSpotlight(false)));
    paint(&mut app, egui::Modifiers::ALT);
    assert!(
        !paint(&mut app, egui::Modifiers::ALT)
            .iter()
            .any(|label| label == "Rest")
    );
}

/// Check the settings footer shown to PTY users, e.g. Settings -> About and Close.
#[test]
fn settings_paints_about_and_close_without_browser_login() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
    });
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    app.ctl.app_language = AppLanguage::English;
    app.ctl.set_active_app_dialog(Some(AppDialog::Settings));
    overlay_frame(&mut app, &ctx, vec![]);
    let labels = overlay_frame(&mut app, &ctx, vec![]);
    for label in ["Theme", "About", "Close"] {
        assert!(
            labels.iter().any(|text| text == label),
            "missing {label}: {labels:?}"
        );
    }
    assert!(
        !labels
            .iter()
            .any(|text| text.eq_ignore_ascii_case("Codex auth"))
    );
}

/// Exercise a long dialog with its nested Select. Example: Esc dismisses the list, then the modal.
#[test]
fn add_subagent_select_and_scroll_in_a_short_window() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
    });
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    app.ctl.app_language = AppLanguage::English;
    app.ctl.set_active_app_dialog(Some(AppDialog::AddSubagent {
        index: 0,
        column_id: "main".into(),
        name: "draft".into(),
        agent_kind: AgentKind::Codex,
        agent_model: String::new(),
        agent_model_provider: String::new(),
        model_providers: Vec::new(),
        agent_effort: String::new(),
        agent_fast_mode: None,
        agent_work_dir: String::new(),
        helix_work_dir: String::new(),
        session_id: String::new(),
    }));
    let frame = |app: &mut GsdvGuiApp, events| {
        let output = overlay_output(
            app,
            &ctx,
            events,
            egui::Modifiers::NONE,
            egui::vec2(520.0, 460.0),
        );
        output
            .shapes
            .iter()
            .filter_map(|shape| {
                let egui::Shape::Text(text) = &shape.shape else {
                    return None;
                };
                let rect = text.visual_bounding_rect();
                shape
                    .clip_rect
                    .contains(rect.center())
                    .then(|| (text.galley.text().to_owned(), rect.center()))
            })
            .collect::<Vec<_>>()
    };
    let center = |labels: &[(String, egui::Pos2)], label: &str| {
        labels
            .iter()
            .find(|(name, _)| name == label)
            .unwrap_or_else(|| panic!("missing {label} in {labels:?}"))
            .1
    };
    let click = |app: &mut GsdvGuiApp, pos| {
        frame(app, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                app,
                vec![egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        frame(app, vec![])
    };
    frame(&mut app, vec![]);
    let labels = frame(&mut app, vec![]);
    // Create sits in the footer below the scrolling form: visible before any scroll, while the
    // form's last field is still below the fold.
    center(&labels, "Create");
    assert!(
        !labels
            .iter()
            .any(|(name, _)| name == "SESSION ID (OPTIONAL)")
    );
    let select = center(&labels, AgentKind::Codex.title());
    let choices = click(&mut app, select);
    center(&choices, AgentKind::Claude.title());
    let escape = || key_input(egui::Key::Escape, egui::Modifiers::NONE).events;
    frame(&mut app, escape());
    let labels = frame(&mut app, vec![]);
    assert!(matches!(
        app.active_app_dialog(),
        Some(AppDialog::AddSubagent { .. })
    ));
    assert!(
        !labels
            .iter()
            .any(|(name, _)| name == AgentKind::Claude.title())
    );
    let choices = click(&mut app, select);
    click(&mut app, center(&choices, AgentKind::Claude.title()));
    frame(&mut app, vec![]);
    assert!(
        matches!(app.active_app_dialog(), Some(AppDialog::AddSubagent { agent_kind: AgentKind::Claude, name, .. }) if name == "draft")
    );
    let pointer = egui::pos2(250.0, 320.0);
    let mut visible = Vec::new();
    for _ in 0..16 {
        visible = frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(pointer),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -100.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        if visible
            .iter()
            .any(|(name, _)| name == "SESSION ID (OPTIONAL)")
        {
            break;
        }
    }
    center(&visible, "SESSION ID (OPTIONAL)");
    center(&visible, "Create");
    frame(&mut app, escape());
    assert!(app.active_app_dialog().is_none());
}

/// Shared dialog skeletons paint their labels and route buttons. Example: typing edits the
/// workflow draft in place; Cancel closes a confirm without a command.
#[test]
fn shared_dialog_forms_edit_drafts_and_close_on_cancel() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        active_workspace: 0,
        workspaces: vec![test_workspace()],
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
    });
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    app.ctl.app_language = AppLanguage::English;
    let frame = |app: &mut GsdvGuiApp, events| {
        overlay_output(
            app,
            &ctx,
            events,
            egui::Modifiers::NONE,
            egui::vec2(1024.0, 768.0),
        )
        .shapes
        .iter()
        .filter_map(|shape| {
            let egui::Shape::Text(text) = &shape.shape else {
                return None;
            };
            Some((
                text.galley.text().to_owned(),
                text.visual_bounding_rect().center(),
            ))
        })
        .collect::<Vec<_>>()
    };
    let center = |labels: &[(String, egui::Pos2)], label: &str| {
        labels
            .iter()
            .find(|(name, _)| name == label)
            .unwrap_or_else(|| panic!("missing {label} in {labels:?}"))
            .1
    };
    let click = |app: &mut GsdvGuiApp, pos| {
        frame(app, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                app,
                vec![egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        frame(app, vec![])
    };

    // Workflow key form: context row, focused key input edited in place.
    app.ctl
        .set_active_app_dialog(Some(AppDialog::WorkflowRenameTask {
            task_path: PathBuf::from("/tmp/spec/ps/api/task-build.md"),
            key: "build".into(),
        }));
    frame(&mut app, vec![]);
    let labels = frame(&mut app, vec![]);
    for label in ["Rename workflow task", "TASK", "KEY", "Save", "Cancel"] {
        center(&labels, label);
    }
    frame(&mut app, vec![egui::Event::Text("x".into())]);
    frame(&mut app, vec![]);
    assert!(
        matches!(app.active_app_dialog(), Some(AppDialog::WorkflowRenameTask { key, .. }) if key == "buildx"),
        "workflow draft not edited in place"
    );
    let labels = frame(&mut app, vec![]);
    click(&mut app, center(&labels, "Cancel"));
    assert!(app.active_app_dialog().is_none());

    // Confirm skeleton: the first button is rightmost; Cancel closes without a command.
    app.ctl.set_active_app_dialog(Some(AppDialog::DeletePath {
        path: PathBuf::from("docs/a.md"),
        is_dir: false,
    }));
    frame(&mut app, vec![]);
    let labels = frame(&mut app, vec![]);
    center(&labels, "Delete markdown file?");
    assert!(center(&labels, "Delete").x > center(&labels, "Cancel").x);
    click(&mut app, center(&labels, "Cancel"));
    assert!(app.active_app_dialog().is_none());

    // Work-dir form: the Code variant keeps its own labels.
    app.ctl
        .set_active_app_dialog(Some(AppDialog::SetAgentHelixWorkDir {
            index: 0,
            slot: AgentSlotId::Main,
            work_dir: String::new(),
        }));
    frame(&mut app, vec![]);
    let labels = frame(&mut app, vec![]);
    for label in [
        "Code work-dir",
        "CODE WORK-DIR (OPTIONAL)",
        "Choose...",
        "Save",
    ] {
        center(&labels, label);
    }
    click(&mut app, center(&labels, "Cancel"));
    assert!(app.active_app_dialog().is_none());
}
