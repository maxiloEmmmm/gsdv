//! GUI E2E: "Restart agent -> Restart Resume" on an Agent that never reported a session says it
//! started a new one; once the Agent's current process reports its session through the hook
//! socket (with its launch id), Resume continues that session, and a report from the replaced
//! process is ignored.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::PointerButton;
use serde_json::json;

/// Example: no session -> Resume -> "No session to resume — started a new session", a fresh
/// launch; the new launch reports `s-live`, the old one `s-stale` -> Resume -> `resume s-live`.
#[test]
fn resume_without_a_session_says_so_and_resume_follows_the_current_launch() {
    let sandbox = Sandbox::new("rsm");
    let workspace = sandbox.dir("rsmws");
    std::fs::write(workspace.join("README.md"), "# Resume\n").unwrap();
    let launches = sandbox.root.join("launches");
    // Each launch logs "<GSDV_AGENT_LAUNCH>|<argv>".
    sandbox.stub(
        "codex",
        &format!(
            "#!/bin/sh\nprintf '%s|%s\\n' \"$GSDV_AGENT_LAUNCH\" \"$*\" >> '{}'\nprintf 'STUB READY\\r\\n'\nexec cat\n",
            launches.display()
        ),
    );
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "agent_id": "rsm-agent"}]
    }));
    let launch_lines = || {
        std::fs::read_to_string(&launches)
            .unwrap_or_default()
            .lines()
            .map(|line| {
                let (launch, args) = line.split_once('|').unwrap_or((line, ""));
                (launch.to_owned(), args.to_owned())
            })
            .collect::<Vec<_>>()
    };
    let restart_resume = |gui: &mut egui_kittest::Harness<'static, Gui>| {
        let tab = find_exact(gui, "main", 0.0..WINDOW.x).expect("main agent tab");
        click_with(gui, tab.center(), PointerButton::Secondary);
        let item = wait_for(gui, "agent menu", 10, |h| {
            find_exact(h, "Restart agent", 0.0..WINDOW.x)
        });
        click(gui, item.center());
        let button = wait_for(gui, "restart dialog", 10, |h| {
            find_exact(h, "Restart Resume", 0.0..WINDOW.x)
        });
        click(gui, button.center());
    };

    let mut gui = sandbox.launch();
    wait_for(&mut gui, "stub agent ready", 30, |h| find(h, "STUB READY"));
    let first = wait_for(&mut gui, "first launch", 10, |_| {
        launch_lines().into_iter().next()
    });
    assert!(
        first.1.split(' ').any(|arg| arg == "--no-daemon"),
        "{first:?}"
    );
    assert!(!first.0.is_empty(), "the Agent got no GSDV_AGENT_LAUNCH");

    restart_resume(&mut gui);
    wait_for(&mut gui, "no-session toast", 10, |h| {
        find(h, "No session to resume — started a new session")
    });
    let second = wait_for(&mut gui, "second launch", 10, |_| {
        launch_lines().get(1).cloned()
    });
    assert_ne!(second.0, first.0, "the restart kept the old launch id");
    assert!(
        !second.1.split(' ').any(|arg| arg == "resume"),
        "{second:?}"
    );

    // The current process reports its session; the replaced one reports another afterwards.
    let endpoint = sandbox.hook_endpoint();
    let report = |launch: &str, session: &str| {
        let data = json!({
            "agent_id": "rsm-agent", "workspace": workspace, "status": "idle",
            "session_id": session, "launch": launch,
        });
        gsdv_core::hook::send_hook_event(
            endpoint.to_str().unwrap(),
            gsdv_core::hook::AGENT_STATUS_KEY,
            &data.to_string(),
        )
        .expect("hook frame");
    };
    report(&second.0, "s-live");
    wait_for(&mut gui, "session persisted", 10, |_| {
        (sandbox.read_store()["workspaces"][0]["session_id"] == "s-live").then_some(())
    });
    report(&first.0, "s-stale");
    settle(&mut gui, 40);

    restart_resume(&mut gui);
    wait_for(&mut gui, "resume toast", 10, |h| {
        find(h, "Agent restarted with resume")
    });
    let third = wait_for(&mut gui, "third launch", 10, |_| {
        launch_lines().get(2).cloned()
    });
    assert!(
        third.1.contains("resume") && third.1.contains("s-live"),
        "Resume did not continue the current launch's session: {third:?}"
    );
    close(gui);
}
