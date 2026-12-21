//! GUI E2E: a store this version cannot read (a workspace view mode it does not know, e.g. one
//! a newer gsdv wrote) opens with a warning banner and leaves the file byte-for-byte as it was
//! (startup font save included). The v1 `nmk` ledger key no longer makes a store unreadable:
//! it is ignored.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;

/// Unknown `nmk_settings.mode` -> banner "Store unreadable (file kept, nothing will be saved):
/// …", store file unchanged after more frames.
#[test]
fn unreadable_store_shows_a_session_banner_and_is_kept() {
    let sandbox = Sandbox::new("badstore");
    let workspace = sandbox.dir("badws");
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.stub("claude", "#!/bin/sh\nexec cat >/dev/null\n");
    let original = serde_json::to_string_pretty(&json!({
        "active": 0, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex",
                        "nmk_settings": {"mode": "relationship_graph"}}]
    }))
    .unwrap();
    std::fs::write(&sandbox.store, &original).unwrap();

    let mut gui = sandbox.launch();
    let banner = "Store unreadable (file kept, nothing will be saved): ";
    let text = wait_for(&mut gui, "store banner", 30, |h| {
        texts(h).into_iter().find(|(text, _)| text.contains(banner))
    });
    println!("OBSERVED banner: {}", text.0);
    settle(&mut gui, 30);
    assert_eq!(
        std::fs::read_to_string(&sandbox.store).unwrap(),
        original,
        "the unreadable store was rewritten"
    );
    close(gui);
}
