//! GUI E2E: the NMK view stays readable in the light theme, in English, in its narrow column.
//! The M tabs (named after their intent lines) all show inside the column, cut with "…" only
//! because three do not fit, each cut name whole on hover; a question row with a detail keeps its
//! 「[detail]」 marker whole while the long "d1 → blocks …" text beside it is cut instead; and
//! every text in the column (tree badges, blocked IDs, the reply tabs and rows in 待确认, 进度 and
//! 文档变更) and in the question panel reads at least 4.5:1 against what it is painted on
//! (WCAG AA). Rendered through wgpu: the pixels are the subject. Agents are offline stubs.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Event, Rect, pos2};
use serde_json::json;
use std::path::Path;

/// WCAG AA for body text.
const AA: f64 = 4.5;
/// M2's caption: its intent line is longer than the tab row leaves it.
const M2: &str = "M2 · dark-mode-settings-page";
/// M3's caption.
const M3: &str = "M3 · export-csv-with-headers";

/// Restore a workspace with three Ms (two named after long intent lines), a question with a
/// detail that four changes wait on, a held change, a landed one and two feed rows; then read
/// the tab row, the question row and the contrast of every tab and the question panel.
///
/// Example: tabs `M1`, `M2 · …`, `M3 · …` left of `NMK Settings`, hovering M3 shows
/// `M3 · export-csv-with-headers`; the row reads `Question [detail]… d1 → blocks c1001, c1002…`.
#[test]
fn nmk_view_reads_in_a_narrow_light_column() {
    let sandbox = Sandbox::new("nmkread");
    let workspace = sandbox.dir("readws");
    offline_nmk_agents(&sandbox);
    write_fixture(&workspace);
    let storage = "n-root-r001-p001-t001-stor01";
    let export = "n-root-r001-p001-t001-expo01";
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let commit = head(&workspace);
    // Four changes on M2's intent line wait for d1; c2 has landed on M3's.
    let waiting = |text: &str| {
        json!({"source_n": export, "manager": "m2", "intent": "dark-mode-settings-page",
               "kind": "development", "text": text, "workers": [], "results": {}, "reviews": [],
               "blocks": [{"id": 8, "action": {"work": {"agent": "m2"}}, "reason": "", "since": now,
                           "waits_for": [{"decision": "d1"}]}]})
    };
    let feed = |id: u64, why: &str, read: bool| {
        json!({"id": id, "at": now - id * 60_000, "n": export, "label": "Export", "repo": "",
               "commit": commit, "paths": ["gsdv-spec/ps/p001.app/t001.task-tasks.md"],
               "why": why, "read": read})
    };
    let nmk = json!({
        "enabled": true,
        "managers": {"m1": "M1", "m2": "dark-mode-settings-page", "m3": "export-csv-with-headers"},
        "intents": {"dark-mode-settings-page": "m2", "export-csv-with-headers": "m3"},
        "changes": {
            "c1001": waiting("Dark palette tokens"),
            "c1002": waiting("Dark chart colors"),
            "c1003": waiting("Dark code blocks"),
            "c1004": waiting("Dark scrollbars"),
            "c2": {"source_n": export, "manager": "m3", "intent": "export-csv-with-headers",
                   "kind": "development", "text": "Header row", "workers": [], "results": {},
                   "reviews": [], "landed_at": now}
        },
        "decisions": {
            "d1": {"source_n": storage, "manager": "", "change_id": "", "kind": "user",
                   "question": "Store tasks in a JSON file or SQLite?",
                   "options": ["JSON file", "SQLite"], "recommend": "SQLite",
                   "detail": "The plan in full.", "answer": null, "at": now}
        },
        "doc_changes": [feed(1, "header row", false), feed(2, "old wording", true)]
    });
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "nmk": nmk}]
    }));

    let mut gui = sandbox.launch_wgpu();
    wait_for(&mut gui, "the question row", 60, |h| {
        find(h, "Question [detail]")
    });
    settle(&mut gui, 5);
    let settings = find_exact(&gui, "NMK Settings", 0.0..WINDOW.x).expect("NMK Settings");
    // The NMK column: right of the rail, left of the work pane (its right edge is the settings').
    let column = Rect::from_min_max(pos2(155.0, 0.0), pos2(settings.right() + 8.0, 950.0));

    // 1. Tabs: every M inside the row, left of NMK Settings; the long names cut with "…".
    let tab = |h: &egui_kittest::Harness<'static, Gui>, id: &str| {
        texts(h).into_iter().find(|(text, rect)| {
            text.starts_with(id) && (rect.center().y - settings.center().y).abs() < 4.0
        })
    };
    let mut row = Vec::new();
    for id in ["M1", "M2", "M3"] {
        let (text, rect) =
            tab(&gui, id).unwrap_or_else(|| panic!("no {id} tab:\n{}", screen(&gui)));
        assert!(
            rect.left() >= column.left() && rect.right() <= settings.left(),
            "{id} tab {text:?} {rect:?} is not inside the row left of NMK Settings {settings:?}"
        );
        row.push((text, rect));
    }
    for (text, _) in &row[1..] {
        assert!(
            text.ends_with('…'),
            "a long M name is not cut with …: {row:?}"
        );
    }
    assert!(
        find(&gui, M3).is_none(),
        "M3's whole name shows before hovering"
    );
    gui.event(Event::PointerMoved(row[2].1.center()));
    wait_for(&mut gui, "M3's whole name on hover", 10, |h| find(h, M3));
    gui.event(Event::PointerMoved(pos2(900.0, 500.0)));
    settle(&mut gui, 5);
    println!(
        "PASS tabs: {:?} inside the row, hovering {:?} shows {M3:?} (M2 is {M2:?})",
        row.iter()
            .map(|(text, _)| text.as_str())
            .collect::<Vec<_>>(),
        row[2].0
    );

    // 2. The question row keeps its marker whole; the blocks text is what gets cut.
    let line = texts(&gui)
        .into_iter()
        .find(|(text, _)| text.starts_with("Question [detail]"))
        .map(|(text, _)| text)
        .expect("question line");
    assert!(
        line.contains("d1 → blocks c1001") && line.trim_end().ends_with('…'),
        "the blocks text is not cut with …: {line:?}"
    );
    // One row: nothing of the line wraps below it.
    let rows: Vec<String> = texts(&gui)
        .into_iter()
        .map(|(text, _)| text)
        .filter(|text| text.contains("in all") || text.trim() == "all")
        .collect();
    assert!(rows.is_empty(), "the question line wraps: {rows:?}");
    println!("PASS marker: {line:?}");

    // 3. Contrast of every tab of the reply area (and the tree and tabs above and below it).
    let mut low = Vec::new();
    for tab in ["Awaiting reply", "Progress", "Document changes"] {
        let at = texts(&gui)
            .into_iter()
            .find(|(text, _)| {
                text.trim().starts_with(tab)
                    || (tab.starts_with("Doc") && text.trim().starts_with("Docs"))
            })
            .map(|(_, rect)| rect)
            .unwrap_or_else(|| panic!("no {tab} tab:\n{}", screen(&gui)));
        click(&mut gui, at.center());
        gui.event(Event::PointerMoved(pos2(900.0, 500.0)));
        settle(&mut gui, 8);
        let image = gui.render().expect("wgpu frame");
        for run in contrast::low_contrast(&gui.output().shapes, &image, WINDOW.x, column, AA) {
            low.push((tab, run));
        }
    }
    assert!(
        low.is_empty(),
        "text below {AA}:1 in the NMK column: {low:#?}"
    );
    println!("PASS contrast: every text in the column reads at least {AA}:1 on all three tabs");

    // 4. The question panel on the right.
    let awaiting = find(&gui, "Awaiting reply").expect("Awaiting reply tab");
    click(&mut gui, awaiting.center());
    let row = wait_for(&mut gui, "the question row again", 10, |h| {
        find(h, "Question [detail]")
    });
    click(&mut gui, row.center());
    let detail = wait_for(&mut gui, "the question panel", 60, |h| {
        find(h, "The plan in full.")
    });
    gui.event(Event::PointerMoved(pos2(900.0, 900.0)));
    settle(&mut gui, 10);
    let image = gui.render().expect("wgpu frame");
    // The panel docked right: from a little left of its text to the window edge.
    let panel = Rect::from_min_max(pos2(detail.left() - 24.0, 0.0), pos2(WINDOW.x, 950.0));
    let low = contrast::low_contrast(&gui.output().shapes, &image, WINDOW.x, panel, AA);
    assert!(
        low.is_empty(),
        "text below {AA}:1 in the question panel: {low:#?}"
    );
    println!("PASS panel: the question panel reads at least {AA}:1");
    close(gui);
}

/// HEAD of `repo`. Example: a fresh fixture -> "3f9c…".
fn head(repo: &Path) -> String {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo)
        .output()
        .expect("git rev-parse");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// One repository: task tasks with the steps Storage and Export, committed on `main`.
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
        "# tasks\n\n## [ ]stor01 Storage\nTasks survive a restart.\n\n## [ ]expo01 Export\nExport.\n",
    );
    commit_repo(workspace);
}
