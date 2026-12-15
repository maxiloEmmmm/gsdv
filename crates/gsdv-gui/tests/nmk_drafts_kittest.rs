//! GUI E2E: what one `done` of an N will do is listed by gsdv, not by the N's wording. The
//! pending area above an N's terminal lists every draft, numbered in the order `done` runs them
//! (spec writes, then amends, then messages and verdicts), each by the one line gsdv makes from
//! the draft and its target; the reply list names an N's first item by the same line. Agents
//! are offline stubs (no real Codex / Claude, no `gsdv nmk connect`).

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;
use std::path::Path;

/// Restore an NMK workspace whose step Ns hold drafts in drafting order, then read the reply
/// list and the pending area of one N.
///
/// Example: Export holds [answer d1, amend c1, spec edit] -> its pending area reads "Pending ·
/// type done to send 3 items in this order", "1. 改规格 Export：「导出 CSV。」→「导出 CSV，带表头。」",
/// "2. 修订 c1：表头随导出一起", "3. 回答 d1（m1 问：导出要带表头吗？）：要，第一行是列名", top to
/// bottom; Import, holding only [amend c2, spec edit], shows "改规格 Import：…" in its reply row.
/// Report holds spec edits whose lines are long: a change in the middle of a line is quoted
/// by the part that differs ("「…returns 1, then…」→「…returns 0, then…」", the same for a CJK
/// line), a pure insertion by the added line.
#[test]
fn pending_area_lists_drafts_in_run_order_with_gsdv_labels() {
    let sandbox = Sandbox::new("nmkdraft");
    let workspace = sandbox.dir("draftws");
    offline_nmk_agents(&sandbox);
    write_fixture(&workspace);
    let export = "n-root-r001-p001-t001-aaaaaa";
    let import = "n-root-r001-p001-t001-bbbbbb";
    let report = "n-root-r001-p001-t001-cccccc";
    let served = "`python3 server.py` 在 127.0.0.1:18766 启动，GET /count 第一次返回 1，之后每次请求加一并写入日志。\n";
    let change = |source: &str, text: &str| {
        json!({"source_n": source, "manager": "m1", "kind": "development", "text": text,
               "workers": [], "results": {}, "reviews": []})
    };
    let spec = |target: &str, old: &str, new: &str| json!({"Spec": {"target": target, "edit": {"Replace": {"old": old, "new": new}}}});
    let nmk = json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "changes": {"c1": change(export, "导出 CSV"), "c2": change(import, "导入 CSV")},
        "decisions": {"d1": {"source_n": export, "manager": "m1", "change_id": "c1",
                             "question": "导出要带表头吗？\n影响验收。", "answer": null}},
        // Drafting order differs from run order: the spec edit was drafted last.
        "drafts": {
            export: [
                {"id": 11, "action": {"Answer": {"decision": "d1", "text": "要，第一行是列名"}}},
                {"id": 12, "action": {"Amend": {"change": "c1", "plan": 0, "deliveries": 0,
                                                "text": "表头随导出一起\n验收加一条"}}},
                {"id": 13, "action": spec(export, "导出 CSV。\n", "导出 CSV，带表头。\n")}
            ],
            import: [
                {"id": 21, "action": {"Amend": {"change": "c2", "plan": 0, "deliveries": 0,
                                                "text": "导入也认表头"}}},
                {"id": 22, "action": spec(import, "导入 CSV。\n", "导入 CSV，跳过表头。\n")}
            ],
            report: [
                {"id": 31, "action": spec(report,
                    "The server listens on 127.0.0.1:18766 and the first GET /count returns 1, then adds one per call.\n",
                    "The server listens on 127.0.0.1:18766 and the first GET /count returns 0, then adds one per call.\n")},
                {"id": 32, "action": spec(report, "导出报表。\n",
                    "导出报表。\n文件名带上日期，例如 report-2026-12-16.csv。\n")},
                {"id": 33, "action": spec(report, served, &served.replace("返回 1", "返回 0"))}
            ]
        }
    });
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "nmk": nmk}]
    }));

    let mut gui = sandbox.launch();
    // 1. Import's reply row names its first item in run order: the spec edit, not the amend
    // drafted before it.
    wait_for(
        &mut gui,
        "Import's reply row names its spec edit",
        60,
        |h| find(h, "改规格 Import：「导入 CSV。」→「导入 CSV，跳过表头。」"),
    );
    // 2. Export's pending area: every draft, numbered in run order, by gsdv's labels.
    let reply = wait_for(&mut gui, "the Export reply row", 30, |h| {
        texts(h)
            .into_iter()
            .find(|(text, _)| text.contains("Export") && text.contains("(4)"))
            .map(|(_, rect)| rect)
    });
    click(&mut gui, reply.center());
    let heading = wait_for(&mut gui, "the pending heading", 30, |h| {
        find(h, "Pending · type done to send 3 items in this order")
    });
    let lines = [
        "1. 改规格 Export：「导出 CSV。」→「导出 CSV，带表头。」",
        "2. 修订 c1：表头随导出一起",
        "3. 回答 d1（m1 问：导出要带表头吗？）：要，第一行是列名",
    ];
    let rows = wait_for(&mut gui, "the three drafts under the heading", 30, |h| {
        let found: Option<Vec<egui::Rect>> = lines
            .iter()
            .map(|line| {
                texts(h)
                    .into_iter()
                    .find(|(text, rect)| text == line && rect.left() >= heading.left() - 40.0)
                    .map(|(_, rect)| rect)
            })
            .collect();
        found
    });
    for pair in rows.windows(2) {
        assert!(
            pair[0].top() < pair[1].top() && pair[0].top() > heading.top(),
            "drafts not in run order below the heading: {rows:?} (heading {heading:?})"
        );
    }
    // 3. Report's spec edits on long lines: each label shows what differs, one bounded line.
    let reply = wait_for(&mut gui, "the Report reply row", 30, |h| {
        texts(h)
            .into_iter()
            .find(|(text, _)| text.contains("Report") && text.contains("(3)"))
            .map(|(_, rect)| rect)
    });
    click(&mut gui, reply.center());
    let lines = [
        "1. 改规格 Report：「…returns 1, then…」→「…returns 0, then…」",
        "2. 改规格 Report：加「文件名带上日期，例如 report-2026-12-16.csv。」",
        "3. 改规格 Report：「…第一次返回 1，之后每次请求加一并…」→「…第一次返回 0，之后每次请求加一并…」",
    ];
    wait_for(&mut gui, "Report's three spec drafts", 30, |h| {
        let painted = texts(h);
        lines
            .iter()
            .all(|line| painted.iter().any(|(text, _)| text == line))
            .then_some(())
    });
    close(gui);
}

/// One repository: task Flow with steps Export and Import, committed on `main`.
///
/// Example: `write_fixture(ws)` -> `ws/gsdv-spec/ps/p001.data/t001.task-flow.md`.
fn write_fixture(workspace: &Path) {
    let write = |path: &Path, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        &workspace.join("gsdv-spec/r001.root.md"),
        "# Requirements\n\n目标分支：main\n",
    );
    let project = workspace.join("gsdv-spec/ps/p001.data");
    write(&project.join("root.md"), "# Data\n");
    write(
        &project.join("t001.task-flow.md"),
        "# Flow\n\n## [ ]aaaaaa Export\n导出 CSV。\n\n## [ ]bbbbbb Import\n导入 CSV。\n\n## [ ]cccccc Report\n导出报表。\n",
    );
    commit_repo(workspace);
}
