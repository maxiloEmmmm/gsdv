//! GUI E2E: the 文档变更 feed brings a change's committer to the center. With the flow intent's
//! N in the center (its question, taken over from Import's old per-step N, clicked), clicking a
//! feed row committed by the workspace N brings that committer to the center and opens the
//! edited step. Agents are offline stubs.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;
use std::path::Path;

/// Export's long sentence before the edit; the edit turns 创建 into 修改 in its middle.
const SENTENCE: &str =
    "导出时把每一条记录按照创建时间从早到晚排好顺序后写入同一个逗号分隔文件并在第一行写上列名。";

/// The paragraph the edit adds.
const ADDED: &str = "导出完成后在状态栏提示文件路径。";

/// The task file of the fixture: steps Export and Import.
const TASK: &str = "gsdv-spec/ps/p001.data/t001.task-flow.md";

/// The workspace N, which committed the change (not the N of Export's intent).
const TASK_N: &str = "n-ws";

/// The N of the steps' intent `flow`, which owns Import's question.
const FLOW_N: &str = "n-i-flow";

/// Open Import's question, then the feed row.
///
/// Example: the row 「Export：改成修改时间」 -> center 「codex native session n-ws」.
#[test]
fn feed_row_opens_its_committer() {
    let sandbox = Sandbox::new("nmktrack");
    let workspace = sandbox.dir("trackws");
    offline_nmk_agents(&sandbox);
    let commit = write_fixture(&workspace);
    let import = "n-root-r001-p001-t001-bbbbbb";
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let nmk = json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        // gsdv holds the target branch: no `目标分支：` line migrates into a second feed row.
        "branches": {"repos": {"": "main"}},
        "decisions": {
            "d1": {"source_n": import, "manager": "", "change_id": "", "kind": "user",
                   "question": "导入要跳过表头吗？", "options": ["跳过", "保留"],
                   "recommend": "跳过", "answer": null, "at": now}
        },
        "doc_changes": [{"id": 1, "at": now - 60_000, "n": TASK_N, "label": "Export", "repo": "",
                         "commit": commit, "paths": [TASK], "why": "改成修改时间", "read": false}]
    });
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "nmk": nmk}]
    }));

    let mut gui = sandbox.launch();
    let question = wait_for(&mut gui, "the question row", 60, |h| {
        find(h, "Question 导入要跳过表头吗？")
    });
    // 1. The intent's N (which took Import's question over from its old per-step N) comes to
    // the center with it.
    click(&mut gui, question.center());
    wait_for(&mut gui, "the flow N in the center", 30, |h| {
        exact(h, &format!("codex native session {FLOW_N}"))
    });
    // 2. The feed row brings its committer (the task N) to the center and shows the change
    // (the tab is found again: the question's panel moved the layout).
    settle(&mut gui, 5);
    let tab = wait_for(&mut gui, "the feed tab", 30, |h| {
        exact(h, "Document changes 1").or_else(|| exact(h, "Docs 1"))
    });
    click(&mut gui, tab.center());
    let row = wait_for(&mut gui, "the feed row", 30, |h| {
        find(h, "Export：改成修改时间")
    });
    click(&mut gui, row.center());
    wait_for(&mut gui, "the committer in the center", 30, |h| {
        exact(h, &format!("codex native session {TASK_N}"))
    });
    assert!(
        exact(&gui, &format!("codex native session {FLOW_N}")).is_none(),
        "the flow N is still in the center"
    );
    wait_for(&mut gui, "the edited step", 60, |h| find(h, "状态栏提示"));
    println!("PASS center: the feed row brought its committer {TASK_N} to the center");
    close(gui);
}

/// Rect of the first visible painted text that is exactly `text` (trimmed).
///
/// Example: `exact(&h, "Document changes 1")` -> the tab, not 「Document changes 10」.
fn exact(harness: &egui_kittest::Harness<'_, Gui>, text: &str) -> Option<egui::Rect> {
    texts(harness)
        .into_iter()
        .find(|(painted, _)| painted.trim() == text)
        .map(|(_, rect)| rect)
}

/// The fixture repository: task Flow with Export (a long sentence and two bullets) and Import,
/// then a commit that changes one word mid-sentence, adds a paragraph and deletes a bullet.
/// Returns that commit.
///
/// Example: `write_fixture(ws)` -> "3f2a…".
fn write_fixture(workspace: &Path) -> String {
    let write = |path: &Path, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        &workspace.join("gsdv-spec/r001.root.md"),
        "# Requirements\n",
    );
    write(
        &workspace.join("gsdv-spec/ps/p001.data/root.md"),
        "# Data\n",
    );
    let base = format!(
        "# Flow\n\n意图：flow\n\n## [ ]aaaaaa Export\n\n{SENTENCE}\n\n- 保留原始编码\n- 跳过已删除的记录\n\n## [ ]bbbbbb Import\n\n导入 CSV。\n"
    );
    write(&workspace.join(TASK), &base);
    commit_repo(workspace);
    let edited = base
        .replace(
            SENTENCE,
            &format!("{}\n\n{ADDED}", SENTENCE.replace("创建", "修改")),
        )
        .replace("- 跳过已删除的记录\n", "");
    write(&workspace.join(TASK), &edited);
    git(workspace, &["commit", "-qam", "spec: Export"]);
    let out = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(workspace)
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}
