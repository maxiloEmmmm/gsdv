//! GUI E2E: Settings -> About -> "Open-source licenses" shows the notices of the TeX files and
//! fonts gsdv embeds (texbundle's `THIRD_PARTY.md` and every license text), so they ship with the
//! binary and a user can read them.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Pos2, Rect};
use egui_kittest::Harness;
use serde_json::json;

/// Settings -> About -> Open-source licenses -> `OFL-1.1-amsfonts.txt` -> the OFL text is painted.
///
/// Example: the expanded entry lists `THIRD_PARTY.md` and `OFL-1.1-amsfonts.txt`; opening the
/// latter shows "… is a Reserved Font Name for this Font Software.".
#[test]
fn about_shows_the_open_source_licenses_of_the_tex_bundle() {
    let sandbox = Sandbox::new("lic");
    let workspace = sandbox.dir("licws");
    std::fs::write(workspace.join("README.md"), "# Licenses\n").unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.stub("claude", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex"}]
    }));

    let mut gui = sandbox.launch();
    let settings = wait_for(&mut gui, "Settings in the rail", 30, |h| {
        find_exact(h, "Settings", 0.0..400.0)
    });
    click(&mut gui, settings.center());
    let about = wait_for(&mut gui, "About in Settings", 10, |h| {
        find_exact(h, "About", 400.0..WINDOW.x)
    });
    click(&mut gui, about.center());
    wait_for(&mut gui, "the About dialog", 10, |h| find(h, "About gsdv"));

    let entry = scroll_to(&mut gui, "Open-source licenses");
    click(&mut gui, entry.center());
    scroll_to(&mut gui, "THIRD_PARTY.md");
    let ofl = scroll_to(&mut gui, "OFL-1.1-amsfonts.txt");
    click(&mut gui, ofl.center());
    let center = window_center();
    wait_for(&mut gui, "the OFL text", 20, |h| {
        let found = find(h, "is a Reserved Font Name for this Font Software");
        if found.is_none() {
            wheel(h, center, 0.0, -120.0);
        }
        found
    });
    close(gui);
}

/// Scroll the About dialog down until a row reading exactly `needle` is visible; its rect.
///
/// Example: `scroll_to(&mut h, "Open-source licenses")` -> the entry's header row.
fn scroll_to(harness: &mut Harness<'static, Gui>, needle: &str) -> Rect {
    let center = window_center();
    wait_for(harness, needle, 20, |h| {
        let found = find_exact(h, needle, 0.0..WINDOW.x);
        if found.is_none() {
            wheel(h, center, 0.0, -120.0);
        }
        found
    });
    // The wheel goes on for a few frames: where it came to rest.
    settle(harness, 30);
    find_exact(harness, needle, 0.0..WINDOW.x).expect("still in sight")
}

/// Middle of the window, inside the centered About dialog. Example: `(780, 490)`.
fn window_center() -> Pos2 {
    (WINDOW / 2.0).to_pos2()
}
