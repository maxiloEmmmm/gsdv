//! GUI E2E: in the narrow rail a busy workspace has a dot with a moving ring at its button, and the quick
//! replies under an agent stand close between their lines.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;

/// Example: an agent at work -> only the ring moves, close to the round button; "ok" has less than
/// 4 points above and below.
#[test]
fn a_busy_workspace_keeps_to_its_button_and_replies_stand_close() {
    let sandbox = Sandbox::new("railbusy");
    sandbox.stub(
        "codex",
        "#!/bin/sh\nwhile :; do\n  printf '\\033]7501;state=working:app=codex\\033\\\\'\n  sleep 0.3\ndone\n",
    );
    let workspace = sandbox.dir("try");
    sandbox.write_store(&json!({
        "active": 0, "language": "english", "rail_collapsed": true, "theme_mode": "dark",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex"}],
    }));
    let mut gui = sandbox.launch_wgpu();
    let row = wait_for(&mut gui, "the round button", 30, |h| {
        find_exact(h, "G", 0.0..60.0)
    });
    // What moves in the rail is the ring around the dot alone: where two frames differ.
    settle(&mut gui, 60);
    shot(&mut gui, "rail_busy");
    let first = gui.render().expect("render");
    let scale = first.width() as f32 / WINDOW.x;
    let mut moved = egui::Rect::NOTHING;
    for _ in 0..12 {
        settle(&mut gui, 8);
        let next = gui.render().expect("render");
        for (x, y, pixel) in next.enumerate_pixels() {
            if (x as f32) < 34.0 * scale && first.get_pixel(x, y) != pixel {
                moved.extend_with(egui::pos2(x as f32, y as f32) / scale);
            }
        }
    }
    assert!(moved.is_positive(), "nothing shows that the agent works");
    let far = (moved.max - row.center()).max_elem();
    let size = moved.size().max_elem();
    assert!(far < 16.0 && size < 16.0, "{moved:?} around {row:?}");

    let ok = find_exact(&gui, "ok", 0.0..WINDOW.x).expect("the quick reply");
    let foot = find_exact(&gui, "Agent", 0.0..WINDOW.x).expect("the bottom bar");
    let gap = foot.top() - ok.bottom();
    assert!(gap < 14.0, "{gap} points from the reply to the bar below");
    println!("PASS rail: a busy workspace keeps to its button, replies stand close");
    close(gui);
}
