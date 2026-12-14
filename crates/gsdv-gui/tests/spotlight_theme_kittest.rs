//! GUI E2E (pixels): entering spotlight mode from the rail turns a light workspace dark (core
//! forces Dark through its theme effect); the sidebar back button restores the light theme.
//! Rendered through wgpu, because the subject is what the frame looks like.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::pos2;
use egui_kittest::Harness;
use serde_json::json;

/// Light workspace -> `Spotlight mode` -> dark frame -> back button -> light frame again.
///
/// Example: bottom bar luma 245 -> 30 -> 245; the `Spotlight mode` entry is back in the rail.
#[test]
fn spotlight_mode_turns_the_window_dark_and_back_restores_light() {
    let sandbox = Sandbox::new("spot");
    let workspace = sandbox.dir("spotws");
    std::fs::write(workspace.join("README.md"), "# Spot\n").unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.stub("claude", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex"}]
    }));

    let mut gui = sandbox.launch_wgpu();
    let entry = wait_for(&mut gui, "Spotlight mode entry", 30, |h| {
        find_exact(h, "Spotlight mode", 0.0..400.0)
    });
    let before = bottom_bar_luma(&mut gui);
    assert!(before > 200, "light bottom bar expected, luma {before}");

    click(&mut gui, entry.center());
    wait_for(&mut gui, "dark spotlight frame", 30, |h| {
        (bottom_bar_luma(h) < 80).then_some(())
    });

    // The back arrow is the first header button of the expanded spotlight sidebar.
    click(&mut gui, pos2(16.0, 16.0));
    wait_for(&mut gui, "light theme restored", 30, |h| {
        (bottom_bar_luma(h) > 200 && find_exact(h, "Spotlight mode", 0.0..400.0).is_some())
            .then_some(())
    });
    close(gui);
}

/// Render the frame and read the luma in the middle of the bottom bar (both layouts paint it).
///
/// Example: light theme -> ~245; dark theme -> ~30.
fn bottom_bar_luma(harness: &mut Harness<'static, Gui>) -> u32 {
    let image = harness.render().expect("wgpu frame");
    let scale = image.width() as f32 / WINDOW.x;
    let x = (900.0 * scale) as u32;
    let y = image.height() - (6.0 * scale) as u32;
    let [r, g, b, _] = image.get_pixel(x, y).0;
    (299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b)) / 1000
}
