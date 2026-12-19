//! GUI E2E: the Workflow page's agent area has the quick-reply row (`agent_quick_replies`,
//! default ok / next) under its terminal, as the Agent and NMK areas do; a button types its
//! reply and Enter into that Workflow Agent. The agent is a stub that records its input.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::PointerButton;
use serde_json::json;
use std::path::Path;

/// Window x band of the rail and the outline (the center view starts right of it).
const SIDEBAR: std::ops::Range<f32> = 0.0..340.0;
/// The whole window width.
const WINDOW_X: std::ops::Range<f32> = 0.0..1560.0;
/// The center view, right of the outline.
const CENTER_X: std::ops::Range<f32> = 340.0..1560.0;

/// Open a Workflow Agent on a step (right-click -> Agent -> Create), find `ok` and
/// `next` below its terminal, click `next` and read it from the agent's input.
///
/// Example: the stub's input file reads "next\n" after the click.
#[test]
fn workflow_agent_area_has_quick_reply_row() {
    let sandbox = Sandbox::new("wfqr");
    let workspace = sandbox.dir("wfqrws");
    write_fixture(&workspace);
    let input = sandbox.root.join("agent-input.txt");
    sandbox.stub(
        "codex",
        &format!("#!/bin/sh\nexec cat >'{}'\n", input.display()),
    );
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "agent_id": "wf-qr"}]
    }));

    let mut gui = sandbox.launch();
    // 1. Workflow tab, the task's steps, right-click a step -> Agent -> Create.
    wait_for(&mut gui, "workspace outline", 30, |h| {
        find_exact(h, "gsdv-spec", SIDEBAR)
    });
    chord(&mut gui, egui::Modifiers::ALT, egui::Key::Z);
    let task = wait_for(&mut gui, "alpha task row", 30, |h| {
        find_exact(h, "alpha", SIDEBAR)
    });
    click(&mut gui, task.center());
    let step = wait_for(&mut gui, "First step row", 30, |h| {
        find_exact(h, "First step", WINDOW_X)
    });
    click_with(&mut gui, step.center(), PointerButton::Secondary);
    // The menu opens at the step; other "Agent" labels sit in the header and the status bar.
    let agent = wait_for(&mut gui, "Agent menu item", 10, |h| {
        texts(h)
            .into_iter()
            .find(|(text, rect)| {
                text.trim() == "Agent" && rect.top() >= step.top() - 4.0 && rect.top() < 900.0
            })
            .map(|(_, rect)| rect)
    });
    click(&mut gui, agent.center());
    // The form opens with the step's name; its Create button is below the fold of its body.
    let name = wait_for(&mut gui, "the agent form", 10, |h| {
        find(h, "Add Subagent")?;
        texts(h)
            .into_iter()
            .find(|(text, rect)| text.trim() == "First step" && rect.top() > step.bottom())
            .map(|(_, rect)| rect)
    });
    let create = wait_for(&mut gui, "Create button of the agent form", 10, |h| {
        wheel(h, name.center(), 0.0, -400.0);
        find_exact(h, "Create", WINDOW_X)
    });
    click(&mut gui, create.center());
    wait_for(&mut gui, "the agent form closed", 10, |h| {
        find(h, "Add Subagent").is_none().then_some(())
    });

    // 2. The Workflow Agent's area: header (its Markdown button), terminal, then the row.
    let markdown = wait_for(&mut gui, "the Workflow Agent header", 30, |h| {
        find_exact(h, "Markdown", CENTER_X)
    });
    let (ok, next) = wait_for(&mut gui, "ok and next under the terminal", 30, |h| {
        let ok = find_exact(h, "ok", CENTER_X)?;
        let next = find_exact(h, "next", CENTER_X)?;
        (ok.top() > markdown.bottom() + 200.0 && (ok.center().y - next.center().y).abs() < 2.0)
            .then_some((ok, next))
    });
    assert!(
        ok.right() < next.left(),
        "ok {ok:?} must lead next {next:?}"
    );
    println!("PASS row: ok at {ok:?}, next at {next:?} under the Workflow Agent's terminal");

    // 3. next types "next" and Enter into this agent; wait until the terminal is up first.
    wait_for(&mut gui, "next reached the Workflow Agent", 60, |h| {
        if std::fs::read_to_string(&input).is_ok_and(|text| text.contains("next")) {
            return Some(());
        }
        click(h, next.center());
        settle(h, 10);
        std::fs::read_to_string(&input)
            .ok()
            .filter(|text| text.contains("next"))
            .map(|_| ())
    });
    let text = std::fs::read_to_string(&input).unwrap_or_default();
    assert!(
        text.lines().any(|line| line == "next"),
        "the agent read {text:?}"
    );
    println!("PASS reply: the Workflow Agent read {text:?}");
    close(gui);
}

/// A committed single-repo workspace: root, project `core`, task `alpha` with two steps.
///
/// Example: `write_fixture(ws)` -> `ws/gsdv-spec/ps/p001.core/t001.task-alpha.md`.
fn write_fixture(workspace: &Path) {
    let write = |path: &Path, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(&workspace.join("gsdv-spec/r001.root.md"), "# Root\n");
    let project = workspace.join("gsdv-spec/ps/p001.core");
    write(&project.join("root.md"), "# Core\n");
    write(
        &project.join("t001.task-alpha.md"),
        "# Alpha\n\n## [ ]c77e01 First step\nOne.\n\n## [ ]c77e02 Second step\nTwo.\n",
    );
    commit_repo(workspace);
}
