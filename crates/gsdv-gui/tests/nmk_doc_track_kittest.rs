//! GUI E2E: the 文档变更 feed of the desktop NMK view (docs/nmk-v2.md §7): the ledger's
//! document changes show under the global 待确认 list, newest first, unread ones counted; a
//! click on a row shows the tracked revision of its commit in the center (inserted text,
//! struck deleted text, the size against the user's words), opened at the first change, and
//! marks the row read. Agents are the offline v2 provider.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use egui::Shape;
use serde_json::json;
use std::path::Path;

/// The task document the rows' commits change, from the repository root.
const TASK: &str = "gsdv-spec/ps/pa01.app/ta01.task-work.md";

/// Commit `from` -> `to` in the task document and return the commit's ID.
///
/// Example: ("跳过表头。", "保留表头。") -> "3f2a…".
fn commit_edit(workspace: &Path, from: &str, to: &str) -> String {
    let path = workspace.join(TASK);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(from), "{from:?} is not in the document");
    std::fs::write(&path, text.replace(from, to)).unwrap();
    git(workspace, &["commit", "-qam", "edit"]);
    let head = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(workspace)
        .output()
        .unwrap();
    String::from_utf8(head.stdout).unwrap().trim().to_owned()
}

/// Painted text runs that are struck through, e.g. [" 和 Excel"] for a deleted " 和 Excel".
fn struck(shape: &Shape, out: &mut Vec<String>) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| struck(shape, out)),
        Shape::Text(text) => {
            let job = &text.galley.job;
            for section in &job.sections {
                if section.format.strikethrough.width > 0.0 {
                    let range = section.byte_range.start.0..section.byte_range.end.0;
                    out.push(job.text[range].to_string());
                }
            }
        }
        _ => {}
    }
}

/// Three feed rows -> newest first; each opens its revision in the center and becomes read.
///
/// Example: a click on "n1 Export: 只留 CSV" -> the changed line in view with " 和 Excel" struck;
/// on "c-main Import: …" -> its reason and "you typed 8 chars → +2 chars"; on a row whose
/// commit is gone -> git's error.
#[test]
fn doc_change_rows_open_their_revision() {
    let sandbox = Sandbox::new("nmktrack");
    offline_nmk_agents(&sandbox);
    // Export's change sits far below its heading, Import's right under it.
    let long: String = (1..=60).map(|n| format!("第 {n} 段说明。\n\n")).collect();
    let workspace = nmk_workspace(
        &sandbox,
        "trackws",
        &format!(
            "## [ ]aaaaaa Export\n\n{long}只导出 CSV 和 Excel。\n\n## [ ]bbbbbb Import\n\n读取文件。\n"
        ),
        &json!({}),
    );
    let export = commit_edit(&workspace, "只导出 CSV 和 Excel。", "只导出 CSV，带表头。");
    let import = commit_edit(&workspace, "读取文件。", "读取文件首行。");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let row = |id: u64, n: &str, label: &str, why: &str, commit: &str| {
        json!({"id": id, "at": now - 60_000 + id, "n": n, "label": label, "repo": "",
               "commit": commit, "paths": [TASK], "why": why,
               "growth": {"said": 8, "added": 2, "steps": 0}})
    };
    write_nmk_ledger(
        &workspace,
        &json!({
            "agents": {"n1": {"ns": "main", "role": "n", "label": "ui"}},
            "doc_changes": [
                row(1, "n1", "Lost", "提交没了", "0000000000000000000000000000000000000000"),
                row(2, "n1", "Export", "只留 CSV", &export),
                row(3, "c-main", "Import", "读首行", &import),
            ],
            "serials": {"n": 1}
        }),
    );
    let mut gui = sandbox.launch();
    let (header, newer, older, lost) = wait_for(&mut gui, "the feed rows", 60, |h| {
        Some((
            find_exact(h, "Document changes · Unread 3", 0.0..1560.0)?,
            find(h, "c-main Import: 读首行")?,
            find(h, "n1 Export: 只留 CSV")?,
            find(h, "n1 Lost: 提交没了")?,
        ))
    });
    assert!(
        header.bottom() <= newer.top()
            && newer.bottom() <= older.top()
            && older.bottom() <= lost.top(),
        "feed not newest first under its header: {header:?} {newer:?} {older:?} {lost:?}"
    );
    println!("PASS feed: newest first under Document changes, three unread");

    // A short document: its reason stays in view above the change.
    click(&mut gui, newer.center());
    wait_for(&mut gui, "Import's revision", 30, |h| {
        find(h, "Document changes · Import")?;
        find(h, "you typed 8 chars → +2 chars (<1×), steps added 0")?;
        let change = find(h, "读取文件首行。")?;
        (change.left() > newer.right()).then_some(())
    });
    println!("PASS Import: reason, size against the user's words and the change");

    // A long one opens at its first change, the deleted text struck where it was.
    click(&mut gui, older.center());
    wait_for(&mut gui, "Export's revision at its change", 30, |h| {
        find(h, "Document changes · Export")?;
        find(h, "带表头")?;
        let mut runs = Vec::new();
        for clipped in &h.output().shapes {
            struck(&clipped.shape, &mut runs);
        }
        runs.iter()
            .any(|run| run.contains("和 Excel"))
            .then_some(())
    });
    assert!(
        find(&gui, "第 1 段说明。").is_none(),
        "the revision did not open at its first change:\n{}",
        screen(&gui)
    );
    println!("PASS Export: opened at the change, the deleted text struck");

    // A commit git does not have says so.
    click(&mut gui, lost.center());
    wait_for(&mut gui, "git's error", 30, |h| {
        find(h, "Document changes · Lost")?;
        find(h, "git cat-file")
    });
    wait_for(&mut gui, "nothing unread", 20, |h| {
        find_exact(h, "Document changes", 0.0..1560.0)
    });

    // Closing leaves the center empty; the ledger and the journal agree.
    let close_button = wait_for(&mut gui, "Close", 20, |h| {
        find_exact(h, "Close", newer.right()..1560.0)
    });
    click(&mut gui, close_button.center());
    wait_for(&mut gui, "an empty center", 20, |h| {
        find(h, "Click an NS to open its main dialogue")
    });
    let shown: Vec<_> = nmk_events(&workspace, "center")
        .iter()
        .map(|row| row["revision"].as_u64())
        .collect();
    assert_eq!(shown, [Some(3), Some(2), Some(1), None], "journal `center`");
    wait_for(&mut gui, "the rows saved as read", 30, |_| {
        let ledger = read_nmk_ledger(&workspace);
        let rows = ledger["doc_changes"].as_array()?;
        rows.iter().all(|row| row["read"] == true).then_some(())
    });
    println!("PASS closed: rows read in the ledger, each center change in the journal");
    close(gui);
}
