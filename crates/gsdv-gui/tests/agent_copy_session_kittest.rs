//! GUI E2E: the Agent tab's "Copy session ID" puts the stored session id on the clipboard; an
//! Agent without a session only shows the disabled "Copy session ID (after chat)" item.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use egui::{OutputCommand, PointerButton};
use egui_kittest::Harness;
use serde_json::json;

/// Example: store session `s-copy-42` -> right-click `main` -> Copy session ID -> clipboard
/// `s-copy-42`; after New session (no id) the menu shows only the disabled "(after chat)" item.
#[test]
fn copy_session_id_copies_the_agents_stored_session() {
    let sandbox = Sandbox::new("cpsid");
    let workspace = sandbox.dir("cpsidws");
    std::fs::write(workspace.join("README.md"), "# Copy\n").unwrap();
    sandbox.stub("codex", "#!/bin/sh\nprintf 'STUB READY\\r\\n'\nexec cat\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{
            "path": workspace, "agent_kind": "codex", "agent_id": "cpsid-agent",
            "session_id": "s-copy-42"
        }]
    }));

    let mut gui = sandbox.launch();
    wait_for(&mut gui, "stub agent ready", 30, |h| find(h, "STUB READY"));

    // 1. With a session: the enabled item copies exactly the stored id.
    let item = open_agent_menu(&mut gui, "Copy session ID");
    click(&mut gui, item.center());
    // Every copy of the next frames, so a later copy that overwrote the id would show up too.
    let mut copies = Vec::new();
    for _ in 0..20 {
        copies.extend(copied_text(&mut gui));
        gui.step();
    }
    assert_eq!(copies, ["s-copy-42"]);
    wait_for(&mut gui, "copied toast", 10, |h| {
        find(h, "Session ID copied")
    });

    // 2. Without a session (New session clears it): only the disabled "(after chat)" item.
    let item = open_agent_menu(&mut gui, "Restart agent");
    click(&mut gui, item.center());
    let button = wait_for(&mut gui, "restart dialog", 10, |h| {
        find_exact(h, "Restart New", 0.0..WINDOW.x)
    });
    click(&mut gui, button.center());
    wait_for(&mut gui, "session cleared", 10, |_| {
        sandbox.read_store()["workspaces"][0]["session_id"]
            .is_null()
            .then_some(())
    });
    let disabled = open_agent_menu(&mut gui, "Copy session ID (after chat)");
    assert!(
        find_exact(&gui, "Copy session ID", 0.0..WINDOW.x).is_none(),
        "the enabled Copy session ID item is shown without a session"
    );
    click(&mut gui, disabled.center());
    for _ in 0..10 {
        gui.step();
        assert_eq!(copied_text(&mut gui), None, "the disabled item copied text");
    }
    close(gui);
}

/// Right-click the `main` Agent tab and wait for a menu item.
///
/// Example: `open_agent_menu(h, "Restart agent")` -> that item's rect.
fn open_agent_menu(gui: &mut Harness<'static, Gui>, item: &str) -> egui::Rect {
    let tab = find_exact(gui, "main", 0.0..WINDOW.x).expect("main agent tab");
    click_with(gui, tab.center(), PointerButton::Secondary);
    wait_for(gui, item, 10, |h| find_exact(h, item, 0.0..WINDOW.x))
}

/// The text the last frame copied, if any. Example: after Copy session ID -> `Some("s-copy-42")`.
fn copied_text(harness: &mut Harness<'static, Gui>) -> Option<String> {
    harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
}
