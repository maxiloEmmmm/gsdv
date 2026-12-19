//! GUI E2E: the window chrome stays readable. In the light and the dark theme every text in the
//! workspace rail (its "WORKSPACES" label, the workspace names, the filter switch) and in the
//! status bar (mode, file state, file, workspace) reads at least 4.5:1 against what it is
//! painted on (WCAG AA). Rendered through wgpu: the pixels are the subject.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Event, Rect, pos2};
use serde_json::json;

/// WCAG AA for body text.
const AA: f64 = 4.5;
/// Right edge of the workspace rail; the outline starts right of it.
const RAIL_RIGHT: f32 = 155.0;
/// Height of the status bar at the window's bottom (`BOTTOM_BAR_HEIGHT`).
const STATUS_BAR: f32 = 22.0;

/// Open a workspace on its Markdown file in the editor, once per theme, and measure the rail
/// and the status bar.
///
/// Example (light): "WORKSPACES" #6b6b6b on the rail, 4.9:1; "[md]-Saved" in the status bar.
#[test]
fn rail_and_status_bar_read_at_aa_in_both_themes() {
    let sandbox = Sandbox::new("chromec");
    let workspace = sandbox.dir("chromews");
    std::fs::write(workspace.join("notes.md"), "# Notes\n\nBody.\n").unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat\n");
    for theme in ["light", "dark"] {
        sandbox.write_store(&json!({
            "active": 0, "rail_collapsed": false, "theme_mode": theme, "language": "english",
            "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
            "workspaces": [{"path": workspace, "agent_kind": "codex",
                            "selected_file": workspace.join("notes.md")}]
        }));
        let mut gui = sandbox.launch_wgpu();
        let label = wait_for(&mut gui, "the rail's WORKSPACES label", 30, |h| {
            find_exact(h, "WORKSPACES", 0.0..WINDOW.x)
        });
        let file = wait_for(&mut gui, "notes.md in the outline", 30, |h| {
            find_exact(h, "notes.md", RAIL_RIGHT..WINDOW.x)
        });
        click(&mut gui, file.center());
        // The editor: the status bar then also shows the file state.
        let markdown = wait_for(&mut gui, "the Md mode button", 30, |h| {
            find_exact(h, "Md", 0.0..WINDOW.x)
        });
        click(&mut gui, markdown.center());
        wait_for(&mut gui, "the status bar's file state", 30, |h| {
            find_exact(h, "[md]-Saved", 0.0..WINDOW.x)
        });
        // No hover highlight under the measured texts.
        gui.event(Event::PointerMoved(pos2(WINDOW.x / 2.0, WINDOW.y / 2.0)));
        settle(&mut gui, 8);
        let image = gui.render().expect("wgpu frame");
        // The rail: from the window's left edge to the outline, above the bar.
        let rail = Rect::from_min_max(pos2(0.0, 0.0), pos2(RAIL_RIGHT, WINDOW.y - STATUS_BAR));
        let bar = Rect::from_min_max(
            pos2(0.0, WINDOW.y - STATUS_BAR - 1.0),
            pos2(WINDOW.x, WINDOW.y),
        );
        let measured: Vec<String> = texts(&gui)
            .into_iter()
            .filter(|(_, rect)| bar.contains_rect(*rect))
            .map(|(text, _)| text)
            .collect();
        assert!(
            measured.iter().any(|text| text == "[md]-Saved"),
            "{theme}: the status bar was not measured: {measured:?}"
        );
        let mut low = contrast::low_contrast(&gui.output().shapes, &image, WINDOW.x, rail, AA);
        low.extend(contrast::low_contrast(
            &gui.output().shapes,
            &image,
            WINDOW.x,
            bar,
            AA,
        ));
        assert!(
            low.is_empty(),
            "{theme}: text below {AA}:1 in the rail or the status bar: {low:#?}"
        );
        println!(
            "PASS {theme}: the rail (WORKSPACES at {label:?}) and the status bar {measured:?} read at least {AA}:1"
        );
        close(gui);
    }
}
