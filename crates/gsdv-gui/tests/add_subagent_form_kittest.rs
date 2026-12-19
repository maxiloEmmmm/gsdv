//! GUI E2E: the "Add Subagent" form shows its Create button without scrolling (the form
//! scrolls, the button stays below it), and Enter in the name field creates the agent exactly
//! like the button. The agent is a stub that records that it started.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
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

/// Open the form on a step (right-click -> Agent), find Create on screen at once, then focus
/// the name field and press Enter: the form closes and the Workflow Agent starts.
///
/// Example: Enter in "First step" -> the stub writes its start marker.
#[test]
fn add_subagent_form_creates_on_enter_with_create_in_view() {
    let sandbox = Sandbox::new("asf");
    let workspace = sandbox.dir("asfws");
    write_fixture(&workspace);
    let started = sandbox.root.join("agent-started.txt");
    sandbox.stub(
        "codex",
        &format!(
            "#!/bin/sh\necho started >'{}'\nexec cat\n",
            started.display()
        ),
    );
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "agent_id": "asf"}]
    }));

    let mut gui = sandbox.launch();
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
    let name = wait_for(&mut gui, "the agent form", 10, |h| {
        find(h, "Add Subagent")?;
        texts(h)
            .into_iter()
            .find(|(text, rect)| text.trim() == "First step" && rect.top() > step.bottom())
            .map(|(_, rect)| rect)
    });

    // 1. Create is on screen without scrolling, below the form's fields.
    settle(&mut gui, 3);
    let create = find_exact(&gui, "Create", WINDOW_X)
        .unwrap_or_else(|| panic!("Create is not visible without scrolling:\n{}", screen(&gui)));
    assert!(
        create.top() > name.bottom(),
        "Create {create:?} must sit below the name field {name:?}"
    );
    println!("PASS footer: Create at {create:?} without scrolling");

    // 2. Enter in the name field creates the agent like the button.
    click(&mut gui, name.center());
    settle(&mut gui, 2);
    key(&mut gui, egui::Key::Enter);
    wait_for(&mut gui, "Enter closed the agent form", 10, |h| {
        find(h, "Add Subagent").is_none().then_some(())
    });
    wait_for(&mut gui, "the Workflow Agent header", 30, |h| {
        find_exact(h, "Markdown", CENTER_X)
    });
    wait_for(&mut gui, "the created agent started", 30, |h| {
        settle(h, 2);
        started.exists().then_some(())
    });
    println!("PASS enter: Enter in the name field created and started the agent");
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
