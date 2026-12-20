//! GUI E2E: a question with a detail (`ask-user --detail-file`): clicking its reply row opens
//! the right Live Panel with the detail. Agents are offline stubs.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;
use std::path::Path;

/// The code line of the detail, e.g. what the panel must paint.
const CODE: &str =
    "db.exec(\"INSERT OR REPLACE INTO tasks(id, title) VALUES (?, ?)\", [7, \"weekly report\"]);";

/// Restore a workspace whose ledger holds Storage's question with a detail, then open its row.
///
/// Example: a click on "Question [detail] Store tasks…" shows `db.exec(…)` on the right.
#[test]
fn question_detail_opens_in_the_right_panel() {
    let sandbox = Sandbox::new("nmkqd");
    let workspace = sandbox.dir("qdws");
    offline_nmk_agents(&sandbox);
    write_fixture(&workspace);
    let storage = "n-root-r001-p001-t001-stor01";
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let detail = format!(
        "K's plan for the task store (SQLite):\n\n```rust\n// -> task-store\nfn save_tasks(tasks = [Task {{ id: 7 }}]) {{\n    let db = sqlite::open(\"$DATA_DIR/tasks.db\");\n    {CODE}\n}}\n```\n"
    );
    let nmk = json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "decisions": {
            "d1": {"source_n": storage, "manager": "", "change_id": "", "kind": "user",
                   "question": "Store tasks in a JSON file or SQLite?",
                   "options": ["JSON file", "SQLite"], "recommend": "SQLite",
                   "detail": detail, "answer": null, "at": now}
        }
    });
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "nmk": nmk}]
    }));

    let mut gui = sandbox.launch();
    let row = wait_for(&mut gui, "the question row", 60, |h| {
        texts(h)
            .into_iter()
            .find(|(text, _)| !text.contains('\n') && text.starts_with("Question [detail] Store"))
            .map(|(_, rect)| rect)
    });
    // Clicking it opens the right panel with the detail.
    click(&mut gui, row.center());
    let code = wait_for(
        &mut gui,
        "the detail's code line in the right panel",
        60,
        |h| {
            texts(h)
                .into_iter()
                .find(|(text, rect)| text.contains("db.exec(") && rect.left() > row.right())
                .map(|(_, rect)| rect)
        },
    );
    println!("PASS panel: the detail's code line at {code:?}");
    close(gui);
}

/// One repository: task tasks with the step Storage, committed on `main`.
///
/// Example: `write_fixture(ws)` -> `ws/gsdv-spec/ps/p001.app/t001.task-tasks.md`.
fn write_fixture(workspace: &Path) {
    let write = |path: &Path, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        &workspace.join("gsdv-spec/r001.root.md"),
        "# Requirements\n\n目标分支：main\n",
    );
    write(&workspace.join("gsdv-spec/ps/p001.app/root.md"), "# App\n");
    write(
        &workspace.join("gsdv-spec/ps/p001.app/t001.task-tasks.md"),
        "# tasks\n\n意图：storage\n\n## [ ]stor01 Storage\nTasks survive a restart.\n",
    );
    commit_repo(workspace);
}
