//! GUI E2E: the commands under the workspaces stay at the bottom of the rail, narrow or wide, and in
//! sight with more workspaces than fit.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;

/// Example: one workspace -> 「Settings」 of the narrow rail is as low as with forty.
#[test]
fn rail_commands_stand_at_the_bottom() {
    let sandbox = Sandbox::new("railfoot");
    sandbox.stub("codex", "#!/bin/sh\nexec cat\n");
    let mut workspaces = Vec::new();
    for at in 0..40 {
        let path = sandbox.dir(&format!("ws{at}"));
        workspaces.push(json!({"path": path, "agent_kind": "codex"}));
    }
    let mut lows = Vec::new();
    for (count, collapsed) in [(1, true), (40, true), (1, false), (40, false)] {
        sandbox.write_store(&json!({
            "active": 0, "rail_collapsed": collapsed, "theme_mode": "dark", "language": "english",
            "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
            "workspaces": workspaces[..count],
        }));
        let mut gui = sandbox.launch();
        let settings = wait_for(&mut gui, "Settings", 30, |h| labelled(h, "Settings"));
        let floor = WINDOW.y - 60.0;
        assert!(
            settings.top() > floor && settings.bottom() < WINDOW.y,
            "{count} workspaces, collapsed {collapsed}: {settings:?}"
        );
        lows.push(settings.bottom());
        close(gui);
    }
    assert!(
        (lows[0] - lows[1]).abs() < 1.0 && (lows[2] - lows[3]).abs() < 1.0,
        "{lows:?}"
    );
    println!("PASS rail: the commands stand at its bottom, with 1 and with 40 workspaces");
}
