use super::*;
use crate::workspace::panel::client::PanelHello;
use crate::workspace::panel::protocol::{PanelLayout, parse_event};
use serde_json::json;

fn app_with_workspace() -> GsdvGuiApp {
    let mut workspace = super::super::app_test::test_workspace_for_live_panel();
    workspace.center_mode = CenterMode::Agent;
    GsdvGuiApp::from(InitialGuiData {
        focus_filter_enabled: false,
        spotlight_agents: BTreeMap::new(),
        spotlight_rank_mode: false,
        store_error: None,
        active_workspace: 0,
        workspaces: vec![workspace],
        rail_collapsed: false,
    })
}

fn app_with_panel(layout: &str) -> (GsdvGuiApp, egui::Context) {
    let mut app = app_with_workspace();
    let ctx = egui::Context::default();
    let hello = PanelHello {
        scope: None,
        panel: "p".into(),
        producer: "panel".into(),
        oneshot: true,
        cwd: None,
        ack: false,
    };
    app.handle_app_event(
        &ctx,
        AppEvent::Workspace(WorkspaceEvent::Panel(PanelAppEvent::Connected {
            conn: 1,
            hello,
        })),
    );
    let event = parse_event(&json!({"op": "layout", "title": "T", "layout": layout,
        "blocks": [{"id": "m", "type": "md", "text": "hi"}]}))
    .unwrap();
    app.handle_app_event(
        &ctx,
        AppEvent::Workspace(WorkspaceEvent::Panel(PanelAppEvent::Batch {
            conn: 1,
            events: vec![Ok(event)],
        })),
    );
    (app, ctx)
}

fn route_key(app: &GsdvGuiApp, ctx: &egui::Context, key: egui::Key) -> Vec<AppEvent> {
    ctx.input_mut(|input| {
        *input = egui::InputState::default();
        input.events.push(egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    });
    let mut request = app
        .input_runtime_request(ctx, ctx.input(Clone::clone))
        .unwrap();
    request.terminal_surface_owns_input = false;
    process_input_runtime_request(request)
}

fn panel_commands(events: &[AppEvent]) -> Vec<PanelUiCommand> {
    events
        .iter()
        .filter_map(|event| match event {
            AppEvent::Workspace(WorkspaceEvent::Panel(PanelAppEvent::Ui(command)))
            | AppEvent::Workspace(WorkspaceEvent::LivePanelCommand(_, command)) => {
                Some(command.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn escape_in_modal_panel_hides_it_without_reaching_the_terminal() {
    let (mut app, ctx) = app_with_panel("modal");
    assert!(app.ctl.layer_id(LayerKind::LivePanel).is_some());
    let events = route_key(&app, &ctx, egui::Key::Escape);
    assert_eq!(
        panel_commands(&events),
        vec![PanelUiCommand::Hide("p".into())]
    );
    assert!(
        !events.iter().any(|event| matches!(
            event,
            AppEvent::Workspace(WorkspaceEvent::InputTerminalBytes { .. })
        )),
        "Esc must not be written to the agent terminal"
    );
    for event in events {
        app.handle_app_event(&ctx, event);
    }
    assert!(!app.ctl.layer_id(LayerKind::LivePanel).is_some());
    assert!(
        app.ctl
            .active_workspace_panels()
            .unwrap()
            .visible()
            .is_none()
    );
    // F3 brings it back.
    let events = route_key(&app, &ctx, egui::Key::F3);
    assert_eq!(panel_commands(&events), vec![PanelUiCommand::Show]);
}

#[test]
fn modal_panel_swallows_typing_meant_for_the_terminal() {
    let (app, ctx) = app_with_panel("modal");
    let events = route_key(&app, &ctx, egui::Key::A);
    assert!(panel_commands(&events).is_empty());
    assert!(!events.iter().any(|event| matches!(
        event,
        AppEvent::Workspace(WorkspaceEvent::InputTerminalBytes { .. })
    )));
}

#[test]
fn function_keys_route_to_split_panel_and_escape_does_not() {
    let (mut app, ctx) = app_with_panel("right");
    assert!(!app.ctl.layer_id(LayerKind::LivePanel).is_some());
    assert!(panel_commands(&route_key(&app, &ctx, egui::Key::Escape)).is_empty());
    let events = route_key(&app, &ctx, egui::Key::F4);
    assert_eq!(
        panel_commands(&events),
        vec![PanelUiCommand::SetLayout {
            id: "p".into(),
            layout: PanelLayout::Bottom
        }]
    );
    for event in events {
        app.handle_app_event(&ctx, event);
    }
    let panel = app.ctl.active_workspace_panels().unwrap().active().unwrap();
    assert_eq!(panel.layout(), PanelLayout::Bottom);
    assert_eq!(
        app.agent_terminal_shortcut_scope(),
        TerminalInputShortcutScope::AgentSurfaceWithPanel
    );
}

#[test]
fn without_panels_function_keys_stay_with_the_terminal() {
    let app = app_with_workspace();
    let ctx = egui::Context::default();
    assert!(panel_commands(&route_key(&app, &ctx, egui::Key::F3)).is_empty());
    assert_eq!(
        app.agent_terminal_shortcut_scope(),
        TerminalInputShortcutScope::AgentSurface
    );
}

#[test]
fn arrow_keys_in_modal_panel_scroll_it_instead_of_the_terminal() {
    let (app, ctx) = app_with_panel("modal");
    let events = route_key(&app, &ctx, egui::Key::PageDown);
    assert!(events.iter().any(|event| matches!(
        event,
        AppEvent::LivePanelView(crate::workspace::live_panel::LivePanelViewEvent::Scroll {
            scroll: crate::workspace::live_panel::PanelScroll::Pages(1),
            ..
        })
    )));
    assert!(
        !events.iter().any(|event| matches!(
            event,
            AppEvent::Workspace(WorkspaceEvent::InputTerminalBytes { .. })
        )),
        "PageDown must not be written to the agent terminal"
    );
    // 停靠的面板：方向键照常给终端。
    let (app, ctx) = app_with_panel("right");
    let events = route_key(&app, &ctx, egui::Key::ArrowDown);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, AppEvent::LivePanelView(_)))
    );
}

/// A live panel in the foreground remains painted below a newer dialog; Escape removes only its target.
#[test]
fn painted_live_panel_modal_survives_covering_dialog() {
    let (mut app, ctx) = app_with_panel("modal");
    app.ctl.app_language = AppLanguage::English;
    theme::configure(&ctx);
    let original = app.ctl.layer_id(LayerKind::LivePanel).unwrap();
    app.ctl.set_active_app_dialog(Some(AppDialog::Message {
        title: "Above live panel".into(),
        message: "Keep the panel open".into(),
    }));
    let frame = |app: &mut GsdvGuiApp| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 650.0),
                )),
                ..Default::default()
            },
            |_| app.paint_layers(&ctx),
        );
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .filter_map(|item| match item.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    frame(&mut app);
    let labels = frame(&mut app);
    let panel = labels.iter().position(|label| label == "T").unwrap();
    let dialog = labels
        .iter()
        .position(|label| label == "Keep the panel open")
        .unwrap();
    assert!(panel < dialog);
    for event in route_key(&app, &ctx, egui::Key::Escape) {
        app.handle_app_event(&ctx, event);
    }
    assert_eq!(
        app.ctl.top_input_layer(),
        Some((original, LayerKind::LivePanel))
    );
    assert!(frame(&mut app).iter().any(|label| label == "T"));
    for event in route_key(&app, &ctx, egui::Key::Escape) {
        app.handle_app_event(&ctx, event);
    }
    assert!(app.ctl.layer_id(LayerKind::LivePanel).is_none());
    assert!(!frame(&mut app).iter().any(|label| label == "T"));
}
