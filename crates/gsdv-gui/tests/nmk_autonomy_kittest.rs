//! GUI E2E: what the user sees of NMK after the autonomy redesign. The reply area lists only the
//! questions Ns ask the user (`ask-user`), never M's questions, deliveries or gsdv's holds; the
//! document change feed is its own tab, newest first, unread rows strong, its title counting the
//! unread ones; clicking a row opens the change in the right Live Panel and marks it read. The
//! 「Progress」 tab shows the board (the 卡住 wait forest, then 等你). A ledger from before the redesign keeps no
//! drafts: each N that had some gets one upgrade note, which goes to the N that owns its node now
//! (one N per intent; here the workspace N). Agents are offline stubs.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;
use std::path::Path;

/// Restore a workspace whose ledger holds a question to the user, an M question, a gsdv hold,
/// two feed rows (one read) and old drafts, then read the list, open the unread row's diff and
/// switch to Progress.
///
/// Example: rows "Question 导入要跳过表头吗？(recommended: 跳过)"; tab "Document changes 1" (or
/// "Docs 1" when narrow) with "Export：导出加表头 · 5 min ago"; a click on it shows "导出 CSV，带
/// 表头。" in the panel and the tab then reads "Document changes"; Progress shows "Stuck",
/// "Import c2 · Held: …" with "├ Export c3 · Waiting for c2" and "└ Export c4 · Waiting for c2"
/// under it, then "Waiting for you"; the landed c1 is not on the board.
#[test]
fn user_sees_questions_document_changes_and_progress() {
    let sandbox = Sandbox::new("nmkauto");
    let workspace = sandbox.dir("autows");
    offline_nmk_agents(&sandbox);
    let task = "gsdv-spec/ps/p001.data/t001.task-flow.md";
    write_fixture(&workspace, task);
    // The N's spec commit the feed row points at: Export gets a header.
    let edited = std::fs::read_to_string(workspace.join(task))
        .unwrap()
        .replace("导出 CSV。", "导出 CSV，带表头。");
    std::fs::write(workspace.join(task), edited).unwrap();
    git(&workspace, &["commit", "-qam", "spec: Export"]);
    let commit = String::from_utf8(
        std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&workspace)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_owned();
    let export = "n-root-r001-p001-t001-aaaaaa";
    let import = "n-root-r001-p001-t001-bbbbbb";
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let row = |id: u64, why: &str, read: bool| {
        json!({"id": id, "at": now - 5 * 60_000, "n": export, "label": "Export", "repo": "",
               "commit": commit, "paths": [task], "why": why, "read": read})
    };
    let nmk = json!({
        "enabled": true,
        "managers": {"m1": "M1", "m2": "export"},
        "intents": {"export": "m2"},
        "changes": {
            "c1": {"source_n": export, "manager": "m2", "intent": "export", "kind": "development",
                   "text": "导出 CSV", "workers": [], "results": {}, "reviews": [],
                   "landed_at": now},
            "c2": {"source_n": import, "manager": "m2", "intent": "export", "kind": "development",
                   "text": "导入 CSV", "workers": [], "results": {}, "reviews": [],
                   "blocks": [{"id": 7, "action": "land", "reason": "uncommitted edits touch a.rs",
                               "since": now - 20 * 3_600_000}]},
            // Two changes waiting on c2: it blocks 2.
            "c3": {"source_n": export, "manager": "m2", "intent": "export", "kind": "development",
                   "text": "导出表头", "workers": [], "results": {}, "reviews": [],
                   "blocks": [{"id": 8, "action": {"work": {"agent": "m2"}}, "reason": "",
                               "since": now, "waits_for": [{"change": "c2"}]}]},
            "c4": {"source_n": export, "manager": "m2", "intent": "export", "kind": "development",
                   "text": "导出编码", "workers": [], "results": {}, "reviews": [],
                   "blocks": [{"id": 9, "action": {"work": {"agent": "m2"}}, "reason": "",
                               "since": now, "waits_for": [{"change": "c2"}]}]}
        },
        "decisions": {
            "d1": {"source_n": import, "manager": "", "change_id": "", "kind": "user",
                   "question": "导入要跳过表头吗？", "options": ["跳过", "保留"],
                   "recommend": "跳过", "answer": null, "at": now},
            "d2": {"source_n": export, "manager": "m2", "change_id": "c1",
                   "question": "超时定多少？", "answer": null, "at": now}
        },
        "doc_changes": [row(1, "旧说明", true), row(2, "导出加表头", false)],
        // A ledger from before the redesign: drafts waiting for `done`.
        "drafts": {export: [{"id": 11, "action": {"Answer": {"decision": "d2", "text": "30 秒"}},
                              "for_user": "超时定 30 秒"}]}
    });
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "nmk": nmk}]
    }));

    let mut gui = sandbox.launch();
    // 1. Only the question to the user is a reply row; M's question and the hold are not.
    wait_for(&mut gui, "the user's question", 60, |h| {
        find(h, "Question 导入要跳过表头吗？(recommended: 跳过)")
    });
    for absent in ["超时定多少", "uncommitted edits", "Pending", "type done"] {
        assert!(
            find(&gui, absent).is_none(),
            "{absent:?} reached the user's list:\n{}",
            screen(&gui)
        );
    }
    // 2. The feed is its own tab counting the unread rows; newest row first.
    let feed = wait_for(&mut gui, "the feed tab", 30, |h| {
        texts(h)
            .into_iter()
            .find(|(text, _)| ["Document changes 1", "Docs 1"].contains(&text.trim()))
            .map(|(_, rect)| rect)
    });
    assert!(
        find(&gui, "Export：").is_none(),
        "a feed row is in 待确认:\n{}",
        screen(&gui)
    );
    click(&mut gui, feed.center());
    let fresh = wait_for(&mut gui, "the unread feed row", 30, |h| {
        find(h, "Export：导出加表头 · 5 min ago")
    });
    let old = find(&gui, "Export：旧说明 · 5 min ago").expect("the read feed row");
    assert!(fresh.top() < old.top(), "the feed is not newest first");
    // 3. Opening the unread row shows the edited step as a document on the right and reads it.
    click(&mut gui, fresh.center());
    wait_for(&mut gui, "the change in the right panel", 60, |h| {
        texts(h)
            .into_iter()
            .find(|(text, rect)| text.contains("带表头") && rect.left() > fresh.right())
            .map(|(_, rect)| rect)
    });
    wait_for(&mut gui, "the feed tab without unread rows", 30, |h| {
        texts(h)
            .into_iter()
            .find(|(text, _)| ["Document changes", "Docs"].contains(&text.trim()))
            .map(|(_, rect)| rect)
    });
    println!("PASS feed row opened its diff and was read");
    // 4. Progress: one line per change of the intent line; Import's 20-hour hold that c3 and
    // c4 wait on comes first, with its age and how many it blocks.
    // The column is too narrow for "Awaiting reply 1 · Progress · Docs": the tabs take their
    // compact names, and each shows whole inside its clip rect (no tab is cut at the edge).
    let tab = wait_for(&mut gui, "the Progress tab", 30, |h| {
        texts(h)
            .into_iter()
            .find(|(text, _)| ["Progress", "Prog"].contains(&text.trim()))
            .map(|(_, rect)| rect)
    });
    let labels = tab_labels(&gui, tab);
    for (text, rect, clip) in &labels {
        assert!(
            clip.contains_rect(*rect),
            "the reply tab {text:?} at {rect:?} is cut by its clip {clip:?}: {labels:?}"
        );
    }
    assert_eq!(labels.len(), 3, "not three reply tabs: {labels:?}");
    println!(
        "PASS tabs whole: {:?}",
        labels.iter().map(|(text, ..)| text).collect::<Vec<_>>()
    );
    click(&mut gui, tab.center());
    // The board: Import's hold is a 卡住 root (no K, held) with the two changes waiting on it
    // indented under it, then the question as 等你; the landed c1 is not on the board.
    let mut tops = Vec::new();
    for line in [
        "Stuck",
        "Import c2 · Held: uncommitted",
        "├ Export c3 · Waiting for c2",
        "└ Export c4 · Waiting for c2",
        "Waiting for you",
    ] {
        tops.push(wait_for(&mut gui, line, 30, |h| find(h, line)).top());
    }
    println!(
        "OBSERVED progress:\n{}",
        texts(&gui)
            .into_iter()
            .filter(|(_, rect)| rect.left() < 400.0)
            .map(|(text, _)| text)
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(
        tops.windows(2).all(|pair| pair[0] < pair[1]),
        "the board is out of order: {tops:?}\n{}",
        screen(&gui)
    );
    assert!(
        find(&gui, "c1").is_none_or(|rect| rect.left() > 400.0),
        "the landed c1 is on the board:\n{}",
        screen(&gui)
    );
    // The root's hover lists what waits on it.
    let root = find(&gui, "Import c2 · Held: uncommitted").expect("the root row");
    gui.hover_at(root.center());
    wait_for(&mut gui, "the root's hover", 30, |h| {
        find(h, "Blocks: c3、c4")
    });
    println!(
        "PASS progress: 卡住 root Import c2 (held) with c3, c4 under it, then 等你; hover 「Blocks: c3、c4」"
    );
    // 5. The old drafts were dropped into one upgrade note for their N: journaled, gone from
    // the saved ledger, and the note is in Export's news or already mailed to it.
    wait_for(&mut gui, "the upgrade note", 60, |_| {
        let store = sandbox.read_store();
        let nmk = &store["workspaces"][0]["nmk"];
        let journal = journal_text(&sandbox.root);
        let dropped = journal.contains("\"drafts_dropped\"") && journal.contains(export);
        // The old step N's note moved with its node to the N that owns it now.
        let news = nmk["news"]["n-ws"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|note| {
                note.as_str()
                    .is_some_and(|note| note.contains("超时定 30 秒"))
            });
        let mailed = journal.contains("升级说明");
        (nmk.get("drafts").is_none() && dropped && (news || mailed)).then_some(())
    });
    println!("PASS old drafts became one upgrade note");
    close(gui);
}

/// The reply tabs painted on `tab`'s row: (text, rect, clip rect) of each text shape whose row
/// meets that row inside the left column.
///
/// Example: a narrow column -> `[("Replies 1", r, c), ("Prog", r, c), ("Docs", r, c)]`.
fn tab_labels(
    harness: &egui_kittest::Harness<'static, Gui>,
    tab: egui::Rect,
) -> Vec<(String, egui::Rect, egui::Rect)> {
    /// Collect the text shapes of one clipped shape.
    fn walk(
        shape: &egui::Shape,
        clip: egui::Rect,
        out: &mut Vec<(String, egui::Rect, egui::Rect)>,
    ) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, clip, out)),
            egui::Shape::Text(text) => out.push((
                text.galley.text().to_owned(),
                text.visual_bounding_rect(),
                clip,
            )),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &harness.output().shapes {
        walk(&clipped.shape, clipped.clip_rect, &mut out);
    }
    out.retain(|(text, rect, _)| {
        !text.trim().is_empty()
            && (rect.center().y - tab.center().y).abs() < 4.0
            && rect.left() < 400.0
    });
    out
}

/// Every NMK journal (`events.jsonl`) under `root`, concatenated, e.g. the sandbox's store dir.
fn journal_text(root: &Path) -> String {
    let mut out = String::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.file_name().is_some_and(|name| name == "events.jsonl") {
                out.push_str(&std::fs::read_to_string(&path).unwrap_or_default());
            }
        }
    }
    out
}

/// One repository: task Flow with steps Export and Import, committed on `main`.
///
/// Example: `write_fixture(ws, task)` -> `ws/gsdv-spec/ps/p001.data/t001.task-flow.md`.
fn write_fixture(workspace: &Path, task: &str) {
    let write = |path: &Path, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        &workspace.join("gsdv-spec/r001.root.md"),
        "# Requirements\n\n目标分支：main\n",
    );
    write(
        &workspace.join("gsdv-spec/ps/p001.data/root.md"),
        "# Data\n",
    );
    write(
        &workspace.join(task),
        "# Flow\n\n## [ ]aaaaaa Export\n导出 CSV。\n\n## [ ]bbbbbb Import\n导入 CSV。\n",
    );
    commit_repo(workspace);
}
