//! GUI E2E: a question with a detail (`ask-user --detail-file`). Its reply row stays one line,
//! marked 「[detail]」; clicking it selects the N and opens the right Live Panel with the
//! question, its options and pick, and the detail Markdown with its code block rendered (the
//! code in the code font, no fences). Agents are offline stubs.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;
use std::path::Path;

/// The code line of the detail, e.g. what the panel must paint in the code font.
const CODE: &str =
    "db.exec(\"INSERT OR REPLACE INTO tasks(id, title) VALUES (?, ?)\", [7, \"weekly report\"]);";

/// Restore a workspace whose ledger holds Storage's question with a detail, then read its row
/// and open it.
///
/// Example: row "Question [detail] Store tasks in a JSON file or SQ…" (one row);
/// a click shows "Question · N · storage" (the question of the old Storage step N, now the
/// storage intent's N's) and `db.exec(…)` in the code font on the right.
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
    // 1. One painted row: the word, the marker, the question cut with "…" where the column
    // ends; nothing of it wraps onto a second row.
    let row = wait_for(&mut gui, "the question row", 60, |h| {
        texts(h)
            .into_iter()
            .find(|(text, _)| !text.contains('\n') && text.starts_with("Question [detail] Store"))
            .map(|(_, rect)| rect)
    });
    let rows: Vec<_> = texts(&gui)
        .into_iter()
        .filter(|(text, _)| {
            !text.contains('\n')
                && (text.contains("Store tasks") || text.contains("SQLite") || text.contains("…"))
                && !text.starts_with("Storage")
        })
        .collect();
    assert_eq!(rows.len(), 1, "the question spans rows: {rows:?}");
    println!("PASS one row: {:?}", rows[0].0);
    // 2. Clicking it opens the right panel with the question, its pick and the detail.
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
    for needle in [
        "Question · N · storage",
        "Options：JSON file / SQLite(recommended: SQLite)",
        "plan for the task store (SQLite):",
    ] {
        wait_for(&mut gui, needle, 30, |h| find(h, needle));
    }
    assert!(
        find(&gui, "```").is_none(),
        "the fences are painted as text:\n{}",
        screen(&gui)
    );
    // The code block is painted in the app's code font, not the prose font of the detail.
    let sections = painted_sections(&gui);
    let family = |needle: &str| {
        sections
            .iter()
            .find(|(text, _)| text.contains(needle))
            .map(|(_, family)| family.clone())
    };
    let (code_font, prose_font) = (family("db.exec("), family("plan for the task store"));
    assert!(
        code_font.is_some()
            && code_font != prose_font
            && code_font != Some(egui::FontFamily::Proportional),
        "the code line is drawn like prose: {sections:?}"
    );
    println!(
        "PASS panel: code line at {code:?} in {code_font:?} (prose {prose_font:?}), no fences"
    );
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
