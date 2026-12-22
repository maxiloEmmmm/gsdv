//! GUI E2E: "Restart agent -> Restart Resume" on an Agent that never reported a session starts a
//! new one; once the Agent's current process reports its session through the hook
//! socket (with its launch id), Resume continues that session, and a report from the replaced
//! process is ignored. What the Agent reports of itself (OSC 7501) names its workspace's state;
//! before the first report it only runs.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::PointerButton;
use serde_json::json;

/// Example: no session -> Resume -> a fresh launch without `resume`, a fresh
/// launch; the new launch reports `s-live`, the old one `s-stale` -> Resume -> `resume s-live`.
#[test]
fn resume_without_a_session_says_so_and_resume_follows_the_current_launch() {
    let sandbox = Sandbox::new("rsm");
    let workspace = sandbox.dir("rsmws");
    std::fs::write(workspace.join("README.md"), "# Resume\n").unwrap();
    let launches = sandbox.root.join("launches");
    let state = sandbox.root.join("state");
    // Each launch logs "<GSDV_AGENT_LAUNCH>|<argv>".
    sandbox.stub(
        "codex",
        &format!(
            "#!/bin/sh\nprintf '%s|%s\\n' \"$GSDV_AGENT_LAUNCH\" \"$*\" >> '{}'\nprintf 'STUB READY\\r\\n'\nwhile :; do\n  mv '{state}' '{state}.taken' 2>/dev/null && printf '\\033]7501;state=%s:app=codex\\033\\\\' \"$(cat '{state}.taken')\"\n  sleep 0.05\ndone\n",
            launches.display(),
            state = state.display()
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

    // The rail row's tooltip names the state; nothing reported yet: it runs.
    let row = wait_for(&mut gui, "rail row", 10, |h| {
        find_exact(h, "rsmws", 0.0..200.0)
    });
    gui.event(egui::Event::PointerMoved(row.center()));
    for (reported, shown) in [
        ("", "Running"),
        ("working", "Busy"),
        ("blocked:kind=permission", "Waiting"),
        ("error", "Error"),
        ("done", "Idle"),
    ] {
        if !reported.is_empty() {
            let fresh = state.with_extension("new");
            std::fs::write(&fresh, reported).unwrap();
            std::fs::rename(&fresh, &state).unwrap();
        }
        wait_for(&mut gui, shown, 10, |h| {
            find(h, &format!("rsmws\n{shown}")).or_else(|| find_exact(h, shown, 0.0..WINDOW.x))
        });
    }

    restart_resume(&mut gui);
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
            "agent_id": "rsm-agent", "workspace": workspace,
            "session_id": session, "launch": launch,
        });
        gsdv_core::hook::send_hook_event(
            endpoint.to_str().unwrap(),
            gsdv_core::hook::AGENT_SESSION_KEY,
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
    let third = wait_for(&mut gui, "third launch", 10, |_| {
        launch_lines().get(2).cloned()
    });
    assert!(
        third.1.contains("resume") && third.1.contains("s-live"),
        "Resume did not continue the current launch's session: {third:?}"
    );
    close(gui);
}
