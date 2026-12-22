//! GUI E2E: an event that holds the UI thread for over 5 s leaves one file in `stalls/` beside the
//! store (the lines in gsdv.log and the TUI side: tests/e2e/third_party/tui_stall_recorder.sh).

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;
use std::time::Duration;

/// The window gets the focus back while `GSDV_STALL_HOLD_FILE` exists -> CheckFiles stands for
/// 8 s -> one `stalls/<time>-<pid>.txt` names it; an idle window before that writes nothing.
#[test]
fn a_held_event_leaves_a_stall_record() {
    let sandbox = Sandbox::new("stall");
    let workspace = sandbox.dir("stallws");
    let hold = sandbox.dir("t").join("hold");
    // SAFETY: the only test of this process, before the app starts a thread.
    unsafe { std::env::set_var("GSDV_STALL_HOLD_FILE", &hold) };
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.stub("claude", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex"}]
    }));
    let stalls = sandbox.store.parent().unwrap().join("stalls");

    let mut gui = sandbox.launch();
    settle(&mut gui, 10);
    // Idle, no frame asked for: not a stall.
    std::thread::sleep(Duration::from_secs(7));
    assert!(!stalls.exists(), "an idle window is no stall");

    std::fs::write(&hold, "").unwrap();
    let release = std::thread::spawn({
        let hold = hold.clone();
        move || {
            std::thread::sleep(Duration::from_secs(8));
            std::fs::remove_file(hold).unwrap();
        }
    });
    refocus_window(&mut gui);
    settle(&mut gui, 5);
    release.join().unwrap();

    let files: Vec<_> = std::fs::read_dir(&stalls).unwrap().flatten().collect();
    assert_eq!(files.len(), 1, "one file for one stall: {files:?}");
    let text = std::fs::read_to_string(files[0].path()).unwrap();
    assert!(
        text.contains("CheckFiles has been running for"),
        "{}",
        &text[..text.len().min(400)]
    );
    close(gui);
}
