//! Drive the workspace file tree through real pointer events and its painted menu.

use super::*;

/// Extract a painted label's click position. Example: "Open in Preview" -> center of that action.
fn painted_label(output: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
    output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == label => {
            Some(text.pos + text.galley.size() * 0.5)
        }
        _ => None,
    })
}

/// Send a native pointer button to one frame. Example: a secondary release opens the context menu.
fn pointer(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

/// Exercise the rendered outline, e.g. expand Docs -> open a file's menu -> preview that file.
#[test]
fn file_tree_clicks_reach_the_workspace_preview_action() {
    let ctx = egui::Context::default();
    let path = PathBuf::from("docs/readme.md");
    let mut node = OutlineNode::Dir {
        key: "docs".into(),
        label: "Docs".into(),
        expanded: false,
        children: vec![OutlineNode::File {
            path: path.clone(),
            label: "readme.md".into(),
        }],
    };
    let favorites = BTreeSet::new();
    let mut action = None;
    let mut frame = |events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 540.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                render_outline_node(
                    ui,
                    &mut node,
                    0,
                    None,
                    &favorites,
                    &favorites,
                    &mut action,
                    &mut false,
                    AppLanguage::English,
                );
            },
        );
        output.textures_delta.clear();
        output
    };
    let output = frame(vec![]);
    assert!(painted_label(&output, "readme.md").is_none());
    let folder = painted_label(&output, "Docs").unwrap();
    frame(pointer(folder, egui::PointerButton::Primary, true));
    frame(pointer(folder, egui::PointerButton::Primary, false));
    let file = painted_label(&frame(vec![]), "readme.md").unwrap();
    frame(pointer(file, egui::PointerButton::Secondary, true));
    frame(pointer(file, egui::PointerButton::Secondary, false));
    let preview = painted_label(&frame(vec![]), "Open in Preview").unwrap();
    frame(pointer(preview, egui::PointerButton::Primary, true));
    frame(pointer(preview, egui::PointerButton::Primary, false));
    assert!(matches!(action, Some(OutlineAction::OpenPreview(ref selected)) if selected == &path));
}
