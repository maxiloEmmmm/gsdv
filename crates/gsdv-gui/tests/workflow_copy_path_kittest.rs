//! GUI E2E: Workflow "Copy path" copies the workspace-relative task file with the step's stable
//! ID as anchor (one rule in gsdv-core for GUI and TUI), Cmd+C in the Workflow quick modal copies
//! the same path for the selected step, and Merge steps pre-fills the first selected step's title.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Event, Key, Modifiers, OutputCommand, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use std::path::Path;

/// Window x band of the rail and the outline (the center view starts right of it).
const SIDEBAR: std::ops::Range<f32> = 0.0..340.0;
/// The whole window width.
const WINDOW_X: std::ops::Range<f32> = 0.0..1560.0;
/// Workspace-relative path of the fixture task.
const TASK: &str = "gsdv-spec/ps/p001.core/t001.task-alpha.md";

/// Right-click a step -> `Copy path` copies `<task>.md#c77e02`; Ctrl-click two steps and
/// `Merge steps` opens the form with `First step` pre-filled; in the quick modal (outline
/// collapsed, Alt+Z) selecting `First step` and pressing Cmd+C copies `<task>.md#c77e01`.
///
/// Example: `gsdv-spec/ps/p001.core/t001.task-alpha.md#c77e02` (was `core > alpha > Second step`).
#[test]
fn workflow_copy_path_uses_task_file_and_stable_step_id() {
    let sandbox = Sandbox::new("wfcopy");
    let workspace = sandbox.dir("wfws");
    write_fixture(&workspace);
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "agent_id": "wf-copy"}]
    }));

    let mut gui = sandbox.launch();
    // 1. Alt+Z switches the visible outline to its Work-flow tab; the task opens its step tree.
    wait_for(&mut gui, "workspace outline", 30, |h| {
        find_exact(h, "gsdv-spec", SIDEBAR)
    });
    chord(&mut gui, Modifiers::ALT, Key::Z);
    let task = wait_for(&mut gui, "alpha task row", 30, |h| {
        find_exact(h, "alpha", SIDEBAR)
    });
    click(&mut gui, task.center());
    let second = wait_for(&mut gui, "Second step row", 30, |h| {
        find_exact(h, "Second step", WINDOW_X)
    });

    // 2. Right-click -> Copy path: the task file plus the step's stable ID.
    click_with(&mut gui, second.center(), PointerButton::Secondary);
    let copy = wait_for(&mut gui, "Copy path menu item", 10, |h| {
        find_exact(h, "Copy path", WINDOW_X)
    });
    let copied = copy_after(&mut gui, |h| click(h, copy.center()));
    assert_eq!(copied, format!("{TASK}#c77e02"), "right-click Copy path");

    // 3. Ctrl-click both steps -> Merge steps -> the title field holds the first step's title.
    let first = wait_for(&mut gui, "First step row", 10, |h| {
        find_exact(h, "First step", WINDOW_X)
    });
    click_modified(&mut gui, first.center(), Modifiers::CTRL);
    let second = find_exact(&gui, "Second step", WINDOW_X).expect("Second step row");
    click_modified(&mut gui, second.center(), Modifiers::CTRL);
    click_with(&mut gui, second.center(), PointerButton::Secondary);
    let merge = wait_for(&mut gui, "Merge steps menu item", 10, |h| {
        find_exact(h, "Merge steps", WINDOW_X)
    });
    click(&mut gui, merge.center());
    wait_for(&mut gui, "merge form", 10, |h| {
        find(h, "Merge workflow steps")
    });
    assert!(
        gui.query_by(|node| {
            node.role() == egui::accesskit::Role::TextInput
                && node.value().as_deref() == Some("First step")
        })
        .is_some(),
        "merge title pre-filled with the first selected step; visible: {:?}",
        texts(&gui).into_iter().map(|(t, _)| t).collect::<Vec<_>>()
    );
    key(&mut gui, Key::Escape);
    wait_for(&mut gui, "merge form closed", 10, |h| {
        find(h, "Merge workflow steps").is_none().then_some(())
    });

    // 4. Quick modal: collapse the outline, Alt+Z opens the modal; select a step, Cmd+C copies.
    let collapse = gui
        .query_by_label("Collapse outline")
        .map(|node| node.rect())
        .expect("collapse outline button");
    click(&mut gui, collapse.center());
    settle(&mut gui, 3);
    chord(&mut gui, Modifiers::ALT, Key::Z);
    wait_for(&mut gui, "First step in the quick modal", 30, |h| {
        find_exact(h, "First step", WINDOW_X)
    });
    // The modal reloads the tree and restores the last task; select the step after that.
    settle(&mut gui, 40);
    // The modal's Step column is the rightmost `First step` (the task view behind it also lists it).
    let first = texts(&gui)
        .into_iter()
        .filter(|(text, _)| text.trim() == "First step")
        .map(|(_, rect)| rect)
        .max_by(|a, b| a.center().x.total_cmp(&b.center().x))
        .expect("First step row in the modal");
    click(&mut gui, first.center());
    // The step editor shows the selected step's body.
    wait_for(&mut gui, "First step selected", 10, |h| {
        find_exact(h, "One.", WINDOW_X)
    });
    let copied = copy_after(&mut gui, |h| {
        // One frame per event: the copy may land in the key-press frame itself.
        let press = |pressed| Event::Key {
            key: Key::C,
            physical_key: Some(Key::C),
            pressed,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        for event in [
            Event::ModifiersChanged(Modifiers::COMMAND),
            press(true),
            press(false),
            Event::ModifiersChanged(Modifiers::NONE),
        ] {
            h.event(event);
            h.step();
            if copied_text(h).is_some() {
                return;
            }
        }
    });
    assert_eq!(copied, format!("{TASK}#c77e01"), "quick modal Cmd+C");
    close(gui);
}

/// Click with modifiers held through press and release (one frame per event).
///
/// Example: `click_modified(h, p, Modifiers::CTRL)` toggles a step in the multi-selection.
fn click_modified(harness: &mut Harness<'static, Gui>, at: Pos2, modifiers: Modifiers) {
    harness.event(Event::ModifiersChanged(modifiers));
    harness.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        });
    }
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.step();
    settle(harness, 2);
}

/// Run `act`, then step frames until one asks the platform to copy text; return that text.
///
/// Example: `copy_after(h, |h| click(h, item))` -> `"gsdv-spec/…/t.md#c77e02"`.
fn copy_after(
    harness: &mut Harness<'static, Gui>,
    act: impl FnOnce(&mut Harness<'static, Gui>),
) -> String {
    act(harness);
    if let Some(text) = copied_text(harness) {
        return text;
    }
    wait_for(harness, "text copied", 10, copied_text)
}

/// The text the last frame copied, if any. Example: after `Copy path` -> `Some("…#c77e02")`.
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

/// A committed single-repo workspace: root, project `core`, task `alpha` with two steps.
///
/// Example: `write_fixture(ws)` -> `ws/gsdv-spec/ps/p001.core/t001.task-alpha.md` (`c77e01`, `c77e02`).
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
