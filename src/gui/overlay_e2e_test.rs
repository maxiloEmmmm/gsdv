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
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1024.0, 768.0),
            )),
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
                    app.queue_app_event(event);
                }
                app.process_logic_events(ctx);
            }
            app.paint_layers(ctx);
            app.toast_overlay(ctx);
        },
    );
    output.textures_delta.clear();
    output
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
    });
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    app.app_language = AppLanguage::English;
    app.open_notifications();
    app.set_active_app_dialog(Some(AppDialog::Message {
        title: "Local message".into(),
        message: "Overlay test dialog".into(),
    }));
    app.push_toast("Overlay test toast", Color32::GREEN);
    // egui measures newly opened windows on their first pass before showing them.
    overlay_frame(&mut app, &ctx, vec![]);
    let labels = overlay_frame(&mut app, &ctx, vec![]);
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

    app.queue_app_event(AppEvent::WorkspaceAction(
        right_path,
        WorkspaceAction::Switch,
    ));
    let labels = overlay_frame(&mut app, &ctx, vec![]);
    assert!(!labels.iter().any(|text| text == "Overlay test dialog"));
    assert!(labels.iter().any(|text| text == "Overlay test toast"));
    app.queue_app_event(AppEvent::WorkspaceAction(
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

    let old_id = app.push_global_layer(AppLayer::Toast(Toast {
        message: "same text".into(),
        color: Color32::GREEN,
        created_at: Instant::now() - app_notifications::TOAST_LIFETIME,
    }));
    let new_id = app.push_global_layer(AppLayer::Toast(Toast {
        message: "same text".into(),
        color: Color32::GREEN,
        created_at: Instant::now(),
    }));
    app.queue_app_event(AppEvent::ExpireToast(old_id));
    let labels = overlay_frame(&mut app, &ctx, vec![]);
    assert_eq!(
        labels
            .iter()
            .filter(|text| text.as_str() == "same text")
            .count(),
        1
    );
    assert!(app.overlays.get_mut(old_id).is_none());
    assert!(app.overlays.get_mut(new_id).is_some());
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
    });
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    ctx.input_mut(|input| input.max_texture_side = local_image::MAX_IMAGE_DIMENSION as usize);
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let first = assets.join("gsdv-icon.png");
    let second = assets.join("hajimi.png");
    for path in [&first, &second] {
        app.queue_app_event(AppEvent::RequestLocalImage {
            path: path.clone(),
            gallery: true,
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.local_images.ready(path).is_none() {
            assert!(
                Instant::now() < deadline,
                "image failed to decode: {path:?}"
            );
            overlay_frame(&mut app, &ctx, vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let old = app.layer_id(LayerKind::ImageGallery).unwrap();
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
    app.queue_app_event(AppEvent::RequestLocalImage {
        path: pending.clone(),
        gallery: true,
    });
    app.queue_app_event(AppEvent::CloseOverlay(old));
    app.queue_app_event(AppEvent::RequestLocalImage {
        path: first.clone(),
        gallery: true,
    });
    app.queue_app_event(AppEvent::CloseOverlay(old));
    overlay_frame(&mut app, &ctx, vec![]);
    let reopened = app.layer_id(LayerKind::ImageGallery).unwrap();
    assert_ne!(old, reopened);
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.local_images.ready(&pending).is_none() {
        assert!(Instant::now() < deadline);
        overlay_frame(&mut app, &ctx, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.image_gallery().unwrap().1.paths.as_slice(), &[first]);
    let labels = overlay_frame(
        &mut app,
        &ctx,
        key_input(egui::Key::Escape, egui::Modifiers::NONE).events,
    );
    assert!(app.image_gallery().is_none());
    assert!(!labels.iter().any(|text| text == "Image Gallery"));
}

/// Paint a translation over its composer. Old results and dismissals cannot remove a new preview.
#[test]
fn translation_preview_uses_its_anchor_and_ignores_stale_requests() {
    let mut app = GsdvGuiApp::from(InitialGuiData {
        workspaces: vec![test_workspace()],
        active_workspace: 0,
        rail_collapsed: false,
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
    });
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    let old_id = app.push_global_layer(AppLayer::AgentTranslation {
        slot: AgentSlotId::Main,
        message: "old preview".into(),
    });
    app.overlays.remove(old_id);
    app.set_layer(
        LayerKind::AgentTranslation,
        Some(AppLayer::AgentTranslation {
            slot: AgentSlotId::Main,
            message: "current preview".into(),
        }),
    );
    let current_id = app.layer_id(LayerKind::AgentTranslation).unwrap();
    app.agent_input_translation_in_flight
        .insert((0, AgentSlotId::Main), current_id);
    app.queue_app_event(AppEvent::AgentInputTranslationFinished {
        popup_id: old_id,
        workspace_index: 0,
        agent_slot: AgentSlotId::Main,
        source_text: "old source".into(),
        source_has_images: false,
        result: Ok("stale result".into()),
    });
    app.queue_app_event(AppEvent::DismissAgentTranslation(old_id));
    let unanchored = overlay_frame(&mut app, &ctx, vec![]);
    assert!(unanchored.iter().all(|line| line != "current preview"));
    app.active_agent_terminal_rect = Some(Rect::from_min_size(
        egui::pos2(40.0, 200.0),
        Vec2::new(500.0, 35.0),
    ));
    overlay_frame(&mut app, &ctx, vec![]);
    let anchored = overlay_frame(&mut app, &ctx, vec![]);
    assert!(anchored.iter().any(|line| line == "current preview"));
    assert!(app.top_input_layer().is_none());
    assert_eq!(
        app.agent_input_translation_in_flight
            .get(&(0, AgentSlotId::Main)),
        Some(&current_id)
    );
    app.queue_app_event(AppEvent::DismissAgentTranslation(current_id));
    let closed = overlay_frame(&mut app, &ctx, vec![]);
    assert!(closed.iter().all(|line| line != "current preview"));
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
    });
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    app.app_language = AppLanguage::English;
    app.runtime_settings.pomodoro_enabled = true;
    app.runtime_settings.pomodoro_work_minutes = 1;
    app.runtime_settings.pomodoro_warning_remaining_percent = 20;
    app.pomodoro
        .start_working(Instant::now() - Duration::from_secs(49));
    app.set_active_app_dialog(Some(AppDialog::Message {
        title: "Pomodoro dialog".into(),
        message: "Keep my focus".into(),
    }));
    overlay_frame(&mut app, &ctx, vec![]);
    let warning = overlay_frame(&mut app, &ctx, vec![]);
    let warning_id = app.layer_id(LayerKind::Pomodoro).unwrap();
    assert!(
        warning
            .iter()
            .any(|text| text == &POMODORO_PEEK_ORBIT_TEXT.chars().next().unwrap().to_string())
    );
    assert_eq!(app.top_input_layer().unwrap().1, LayerKind::App);

    app.queue_app_event(AppEvent::StartPomodoroRest);
    overlay_frame(&mut app, &ctx, vec![]);
    app.set_spotlight_route(true);
    app.queue_app_event(AppEvent::AdvancePomodoroAnimation);
    overlay_frame(&mut app, &ctx, vec![]);
    let rest = overlay_frame(&mut app, &ctx, vec![]);
    let rest_id = app.layer_id(LayerKind::Pomodoro).unwrap();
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
    assert_eq!(app.layer_id(LayerKind::Pomodoro), Some(rest_id));
    app.queue_app_event(AppEvent::StartPomodoroWork);
    overlay_frame(&mut app, &ctx, vec![]);
    assert!(app.layer_id(LayerKind::Pomodoro).is_none());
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
    });
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    app.app_language = AppLanguage::English;
    let paint = |app: &mut GsdvGuiApp, modifiers| {
        overlay_frame_with_modifiers(app, &ctx, vec![], modifiers)
    };
    assert!(
        !paint(&mut app, egui::Modifiers::ALT)
            .iter()
            .any(|label| label == "Rest")
    );
    app.queue_app_event(AppEvent::InputUiCommand(UiCommand::ToggleAppFullscreen));
    paint(&mut app, egui::Modifiers::ALT);
    paint(&mut app, egui::Modifiers::ALT);
    let labels = paint(&mut app, egui::Modifiers::ALT);
    assert!(
        labels.iter().any(|label| label == "Rest"),
        "labels={labels:?}, fullscreen={}, layer={:?}, input={:?}",
        app.app_fullscreen,
        app.layer_id(LayerKind::WorkspaceActions),
        ctx.input(|i| (i.focused, i.modifiers))
    );
    assert!(app.top_input_layer().is_none());
    app.queue_app_event(AppEvent::InputUiCommand(UiCommand::OpenHelp));
    paint(&mut app, egui::Modifiers::ALT);
    let help = app.top_input_layer().unwrap();
    assert_eq!(help.1, LayerKind::App);
    let released = paint(&mut app, egui::Modifiers::NONE);
    assert!(!released.iter().any(|label| label == "Rest"));
    assert_eq!(app.top_input_layer(), Some(help));
    app.queue_app_event(AppEvent::CloseOverlay(help.0));
    app.queue_app_event(AppEvent::InputUiCommand(UiCommand::ToggleAppFullscreen));
    app.queue_app_event(AppEvent::SetSpotlight(true));
    paint(&mut app, egui::Modifiers::ALT);
    paint(&mut app, egui::Modifiers::ALT);
    assert!(
        paint(&mut app, egui::Modifiers::ALT)
            .iter()
            .any(|label| label == "Rest")
    );
    app.queue_app_event(AppEvent::SetSpotlight(false));
    paint(&mut app, egui::Modifiers::ALT);
    assert!(
        !paint(&mut app, egui::Modifiers::ALT)
            .iter()
            .any(|label| label == "Rest")
    );
}
