//! GUI E2E: what one `done` of an N will do is listed by gsdv, not by the N's wording. The
//! pending area above an N's terminal lists every draft, numbered in the order `done` runs them
//! (spec writes, then amends, then messages and verdicts): its title (action and receiver), the
//! N's words for the user (`给你`, or a note for a draft from an older ledger) and where it comes
//! from. Clicking a title opens the drafts Live Panel docked right, with the whole text of every
//! draft as Markdown, scrolled to the clicked one; the reply list names an N's first item by
//! gsdv's one line. Kind words take their kind's color, the rest of their line does not: the
//! reply rows' Question / Pending, the pending heading's Pending, and Ship's Handoff line and
//! Blocked heading. Agents are offline stubs (no real Codex / Claude, no `gsdv nmk connect`).

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;
use std::path::Path;

/// Restore an NMK workspace whose step Ns hold drafts in drafting order, read the reply list
/// and the pending area of one N, then open the answer's detail.
///
/// Example: Export holds [answer d1 (给你 "先带表头，验收再加一条"), amend c1, a long spec edit]
/// -> its pending area reads "1. 改规格 Export", "2. 修订 c1 → m1", "3. 回答 d1 → m1" top to
/// bottom, "给你：先带表头，验收再加一条" under the answer; clicking "3. 回答 d1 → m1" opens the
/// drafts panel scrolled past the long spec edit to the answer, whose last paragraph shows after
/// wheeling down. Import, holding only [amend c2, spec edit], shows "改规格 Import：…" in its
/// reply row. Ship, with a handoff and a `--user` hold, shows "Handoff" in amber and its
/// "Blocked · …" heading's "Blocked" in rose above its terminal; "Pending" is violet and
/// "Question" blue, each beside runs in the text color. Report and Log hold one spec edit each
/// in the middle of a long line; their reply rows quote the part that differs ("「…returns 1,
/// then…」→「…returns 0, then…」", the same for a CJK line).
#[test]
fn pending_area_lists_drafts_in_run_order_with_gsdv_labels() {
    let sandbox = Sandbox::new("nmkdraft");
    let workspace = sandbox.dir("draftws");
    offline_nmk_agents(&sandbox);
    write_fixture(&workspace);
    let export = "n-root-r001-p001-t001-aaaaaa";
    let import = "n-root-r001-p001-t001-bbbbbb";
    let ship = "n-root-r001-p001-t001-cccccc";
    let report = "n-root-r001-p001-t001-dddddd";
    let log = "n-root-r001-p001-t001-eeeeee";
    let served = "`python3 server.py` 在 127.0.0.1:18766 启动，GET /count 第一次返回 1，之后每次请求加一并写入日志。\n";
    let change = |source: &str, text: &str| {
        json!({"source_n": source, "manager": "m1", "kind": "development", "text": text,
               "workers": [], "results": {}, "reviews": []})
    };
    let spec = |target: &str, old: &str, new: &str| json!({"Spec": {"target": target, "edit": {"Replace": {"old": old, "new": new}}}});
    // A spec edit of 60 lines, so the answer after it starts below the panel's first screen.
    let long_old: String = (1..=60).map(|i| format!("导出第 {i} 列。\n")).collect();
    let long_new: String = (1..=60)
        .map(|i| format!("导出第 {i} 列，带表头。\n"))
        .collect();
    // The answer as the N wrote it for M: paragraphs and a list, ending in a marked paragraph.
    let answer = "要，第一行是列名。\n\n理由：\n- 验收脚本按列名取值\n- 导入方也认表头\n\n\
                  其余列保持原顺序，空值写空字符串。\n\n最后一段：表头随导出一起发布。";
    let nmk = json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "changes": {"c1": change(export, "导出 CSV"), "c2": change(import, "导入 CSV"),
                    "c3": {"source_n": ship, "manager": "m1", "kind": "development",
                           "text": "发布", "workers": [], "results": {}, "reviews": [],
                           "blocks": [{"id": 7, "action": {"work": {"agent": "m1"}},
                                       "reason": "等用户确认发布窗口", "since": 0}]}},
        "handoffs": {ship: [{"id": 9, "from": "n-ws", "text": "背景：Ship 负责发布",
                             "at": 0, "created": false}]},
        "decisions": {"d1": {"source_n": export, "manager": "m1", "change_id": "c1",
                             "question": "导出要带表头吗？\n影响验收。", "answer": null}},
        // Drafting order differs from run order: the spec edit was drafted last. Only the
        // answer carries the N's words for the user; the others come from an older ledger.
        "drafts": {
            export: [
                {"id": 11, "action": {"Answer": {"decision": "d1", "text": answer}},
                 "for_user": "先带表头，验收再加一条"},
                {"id": 12, "action": {"Amend": {"change": "c1", "plan": 0, "deliveries": 0,
                                                "text": "表头随导出一起\n验收加一条"}}},
                {"id": 13, "action": spec(export, &long_old, &long_new)}
            ],
            import: [
                {"id": 21, "action": {"Amend": {"change": "c2", "plan": 0, "deliveries": 0,
                                                "text": "导入也认表头"}}},
                {"id": 22, "action": spec(import, "导入 CSV。\n", "导入 CSV，跳过表头。\n")}
            ],
            // Spec edits in the middle of long lines: the label quotes the part that differs.
            report: [
                {"id": 31, "action": spec(report,
                    "The server listens on 127.0.0.1:18766 and the first GET /count returns 1, then adds one per call.\n",
                    "The server listens on 127.0.0.1:18766 and the first GET /count returns 0, then adds one per call.\n")}
            ],
            log: [{"id": 41, "action": spec(log, served, &served.replace("返回 1", "返回 0"))}]
        }
    });
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "nmk": nmk}]
    }));

    let mut gui = sandbox.launch();
    // 1. Import's reply row names its first item in run order: the spec edit, not the amend
    // drafted before it (no 给你 in an older ledger: gsdv's own line).
    wait_for(
        &mut gui,
        "Import's reply row names its spec edit",
        60,
        |h| find(h, "改规格 Import：「导入 CSV。」→「导入 CSV，跳过表头。」"),
    );
    // A change in the middle of a long line names the part that differs (ASCII and CJK).
    for label in [
        "改规格 Report：「…returns 1, then…」→「…returns 0, then…」",
        "改规格 Log：「…第一次返回 1，之后每次请求加一并…」→「…第一次返回 0，之后每次请求加一并…」",
    ] {
        wait_for(&mut gui, label, 30, |h| find(h, label));
    }
    // 2. Export's pending area: every draft, numbered in run order, by title; 给你 below.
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
        "1. 改规格 Export",
        "2. 修订 c1 → m1",
        "3. 回答 d1 → m1",
        "给你：先带表头，验收再加一条",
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
    // Kind words: the heading's and the reply rows' (Export's row is selected).
    let light = |hex: u32| egui::Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    let (primary, accent) = (light(0x2563EB), light(0x7C3AED));
    let runs = colored_runs(&gui.output().shapes);
    for (word, color, line) in [
        (
            "Pending",
            accent,
            "Pending · type done to send 3 items in this order",
        ),
        ("Pending", accent, "Pending 改规格 Import"),
        ("Question", primary, "Question d1  导出要带表头吗？"),
    ] {
        let row = word_in_color(&runs, word, color, line)
            .unwrap_or_else(|| panic!("no {line:?} with only {word:?} in {color:?}: {runs:?}"));
        println!("PASS 「{word}」 {color:?}: {row:?}");
    }
    for pair in rows.windows(2) {
        assert!(
            pair[0].top() < pair[1].top() && pair[0].top() > heading.top(),
            "drafts not in run order below the heading: {rows:?} (heading {heading:?})"
        );
    }
    assert!(
        find(&gui, "给你：（未提供，展开看原文）").is_some(),
        "a draft from an older ledger shows no note for 给你:\n{}",
        screen(&gui)
    );
    // 3. The answer's title opens the drafts panel, scrolled past the long spec edit to it.
    click(&mut gui, rows[2].center());
    let detail = wait_for(&mut gui, "the drafts panel shows the answer", 30, |h| {
        texts(h)
            .into_iter()
            .find(|(text, rect)| text.contains("3. 回答 d1 → m1") && rect.left() > rows[2].right())
            .map(|(_, rect)| rect)
    });
    settle(&mut gui, 10);
    let left = detail.left() - 4.0;
    assert_eq!(
        in_panel(&gui, left, "1. 改规格 Export"),
        0,
        "the panel did not scroll to the clicked draft:\n{}",
        screen(&gui)
    );
    assert!(
        in_panel(&gui, left, "导出要带表头吗") > 0
            && in_panel(&gui, left, "验收脚本按列名取值") > 0,
        "the answer's question and list are not in the panel:\n{}",
        screen(&gui)
    );
    // 4. The end of the long draft after wheeling down the panel.
    for _ in 0..20 {
        if in_panel(&gui, left, "最后一段：表头随导出一起发布") > 0 {
            break;
        }
        wheel(&mut gui, detail.center(), 0.0, -300.0);
        settle(&mut gui, 3);
    }
    assert!(
        in_panel(&gui, left, "最后一段：表头随导出一起发布") > 0,
        "the end of the answer never showed in the panel:\n{}",
        screen(&gui)
    );
    // 5. Ship's handoff line and hold heading above its terminal, each kind word in its color.
    // Ship's row sits below Report and Log: wheel the reply list down until it shows.
    for _ in 0..10 {
        let rows = texts(&gui);
        if rows
            .iter()
            .any(|(t, _)| t.contains("Ship") && t.contains("(2)"))
        {
            break;
        }
        let Some((_, at)) = rows.into_iter().find(|(t, _)| t.starts_with("Log  (1)")) else {
            break;
        };
        wheel(&mut gui, at.center(), 0.0, -200.0);
        settle(&mut gui, 3);
    }
    let reply = wait_for(&mut gui, "the Ship reply row", 30, |h| {
        texts(h)
            .into_iter()
            .find(|(text, _)| text.contains("Ship") && text.contains("(2)"))
            .map(|(_, rect)| rect)
    });
    click(&mut gui, reply.center());
    wait_for(&mut gui, "Ship's hold heading", 30, |h| {
        find(h, "Blocked · Continue or type done to retry 1 item")
    });
    let (warning, danger) = (light(0xD97706), light(0xDC2626));
    // Panel lines only: Ship's two-line reply row holds the same handoff line under its title.
    let runs: Vec<_> = colored_runs(&gui.output().shapes)
        .into_iter()
        .filter(|galley| galley.iter().all(|(run, _)| !run.contains('\n')))
        .collect();
    for (word, color, line) in [
        ("Handoff", warning, "Handoff Ship：背景：Ship 负责发布"),
        (
            "Blocked",
            danger,
            "Blocked · Continue or type done to retry 1 item",
        ),
    ] {
        let row = word_in_color(&runs, word, color, line)
            .unwrap_or_else(|| panic!("no {line:?} with only {word:?} in {color:?}: {runs:?}"));
        println!("PASS 「{word}」 {color:?}: {row:?}");
    }
    close(gui);
}

/// Painted rows right of `left` (the drafts panel) that contain `needle`.
///
/// Example: `in_panel(&h, 900.0, "最后一段")` -> 1 once the panel shows it.
fn in_panel(harness: &egui_kittest::Harness<'_, Gui>, left: f32, needle: &str) -> usize {
    texts(harness)
        .into_iter()
        .filter(|(text, rect)| text.contains(needle) && rect.left() >= left)
        .count()
}

/// One repository: task Flow with steps Export, Import, Ship, Report and Log, committed on `main`.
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
        "# Flow\n\n## [ ]aaaaaa Export\n导出 CSV。\n\n## [ ]bbbbbb Import\n导入 CSV。\n\n\
         ## [ ]cccccc Ship\n发布。\n\n## [ ]dddddd Report\n报表。\n\n## [ ]eeeeee Log\n日志。\n",
    );
    commit_repo(workspace);
}
