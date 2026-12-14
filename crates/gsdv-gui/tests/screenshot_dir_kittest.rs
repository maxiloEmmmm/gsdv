//! GUI E2E: the screenshot shortcut writes the PNG beside the store (`<store root>/screenshots`,
//! i.e. `~/.gsdv/screenshots` for the real app), not into `$CWD/target/gsdv-screenshots`.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Key, Modifiers};
use serde_json::json;
use std::path::Path;

/// Cmd/Ctrl+Shift+P -> one `gsdv-*.png` under `<GSDV_STORE_PATH parent>/screenshots`.
///
/// Example: store `/tmp/gk-shot-42/store/store.json` -> `/tmp/gk-shot-42/store/screenshots/gsdv-…-hotkey-1.png`.
#[test]
fn screenshot_shortcut_saves_beside_the_store() {
    let sandbox = Sandbox::new("shot");
    let workspace = sandbox.dir("shotws");
    std::fs::write(workspace.join("README.md"), "# Shot\n").unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.stub("claude", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "selected_file": "README.md"}]
    }));
    let shots = sandbox.store.parent().unwrap().join("screenshots");
    let old_dir = std::env::current_dir()
        .unwrap()
        .join("target/gsdv-screenshots");
    let old_before = png_count(&old_dir);

    let mut gui = sandbox.launch_wgpu();
    // The shortcut belongs to the Markdown view (the Agent view hands keys to its terminal).
    let md = wait_for(&mut gui, "Md button", 30, |h| {
        find_exact(h, "Md", 300.0..WINDOW.x)
    });
    click(&mut gui, md.center());
    wait_for(&mut gui, "README in the center", 30, |h| find(h, "Shot"));
    chord(&mut gui, Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    wait_for(&mut gui, "a PNG in <store root>/screenshots", 20, |_| {
        (png_count(&shots) == 1).then_some(())
    });
    assert_eq!(
        png_count(&old_dir),
        old_before,
        "nothing new under $CWD/target"
    );
    close(gui);
}

/// Count `gsdv-*.png` files in `dir`. Example: missing dir -> 0.
fn png_count(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    name.starts_with("gsdv-") && name.ends_with(".png")
                })
                .count()
        })
        .unwrap_or(0)
}
