//! GUI E2E: the NMK view's cross-repository document tree. Two repositories (orbitws with a
//! coordination task whose References name a step in svc-b), one change in flight (k1 develops
//! orbitws's Local part) and one question for the user. Agents are offline stubs.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::accesskit::Toggled;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use std::path::Path;

/// The owner N of everything under the fav task (its `意图：fav-delete`).
const INTENT_N: &str = "n-i-fav-delete";

/// Restore the workspace and use the tree: rows and status, no Progress tab, fold, `↗` jump,
/// a row opening its document and 「改」 telling the owner N.
///
/// Example: "Local part" shows "K1 Developing"; folding orbitws shows "(1) K1 Developing";
/// `↗ svc-b#bbbbbb` selects "bbbbbb Delete API"; 「Change」 + "Backend first" + Enter ->
/// n-i-fav-delete gets 「用户对 orbitws#p001/t001 fav 说：Backend first」 and opens.
#[test]
fn nmk_tree_rows_fold_jump_open_and_tell() {
    let sandbox = Sandbox::new("nmktree");
    let workspace = sandbox.dir("orbitws");
    offline_nmk_agents(&sandbox);
    write_fixture(&workspace);
    let k1_tree = sandbox.root.join("k1-tree");
    let tree_path = k1_tree.to_str().unwrap();
    git(
        &workspace,
        &["worktree", "add", "-q", "-b", "nmk/k1-tree", tree_path],
    );
    let nmk = json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "changes": {
            "c1": {"source_n": "n-root-r001-p001-t001-aaaaaa", "manager": "m1",
                   "kind": "development", "text": "Local part", "workers": ["k1"],
                   "dispatch_rounds": {"k1": 0}, "results": {}, "reviews": [], "blocks": []}
        },
        "workers": {"k1": {"manager": "m1", "label": "K1"}},
        "worktrees": {"k1": {"path": k1_tree, "cwd": k1_tree, "change": "c1", "plan": 0}},
        "decisions": {
            "d5": {"source_n": "n-ws", "manager": "", "change_id": "", "kind": "user",
                   "question": "Keep the cache?", "answer": null}
        },
        // The owner N stays stopped: opening it shows the stop instead of starting a process.
        "agent_configs": {INTENT_N: {"stopped": true}}
    });
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "nmk": nmk}]
    }));
    // The rail and the left NMK panel.
    let tree = 0.0..620.0;
    let mut gui = sandbox.launch();

    // 1. Every repository in one tree with full titles; the developing step shows its K and
    // stage; the coordination task lists svc-b's part as a ↗ row.
    wait_for(&mut gui, "tree rows and status", 60, |h| {
        find_exact(h, "orbitws", tree.clone())?;
        find_exact(h, "svc-b", tree.clone())?;
        find_exact(h, "svc-b#bbbbbb", tree.clone())?;
        let step = find_exact(h, "Local part", tree.clone())?;
        // The status sits on the step's own row.
        texts(h).into_iter().find(|(text, rect)| {
            text.trim() == "K1 Developing" && (rect.center().y - step.center().y).abs() < 4.0
        })
    });

    // 2. The reply area keeps Awaiting reply and Document changes; Progress is gone.
    wait_for(&mut gui, "reply tabs", 30, |h| find(h, "Awaiting reply"));
    for gone in ["Progress", "Prog"] {
        assert!(
            find_exact(&gui, gone, 0.0..WINDOW.x).is_none(),
            "the {gone} tab is still there:\n{}",
            screen(&gui)
        );
    }

    // 3. Folding orbitws hides its rows and shows its in-flight count with the status;
    // unfolding brings them back.
    let fold = gui.get_by_label("▾ orbitws").rect();
    click(&mut gui, fold.center());
    wait_for(&mut gui, "orbitws folded", 30, |h| {
        (find_exact(h, "Local part", tree.clone()).is_none()).then_some(())?;
        find_exact(h, "(1) K1 Developing", tree.clone())
    });
    let unfold = gui.get_by_label("▸ orbitws").rect();
    click(&mut gui, unfold.center());
    wait_for(&mut gui, "orbitws unfolded", 30, |h| {
        find_exact(h, "Local part", tree.clone())
    });

    // 4. The ↗ row jumps: svc-b's folded project and task open and bbbbbb is selected.
    assert!(
        find_exact(&gui, "Delete API", tree.clone()).is_some(),
        "the ↗ row names its target's title"
    );
    assert!(
        gui.query_by_label("bbbbbb Delete API").is_none(),
        "svc-b's project should start folded:\n{}",
        screen(&gui)
    );
    let reference = find_exact(&gui, "svc-b#bbbbbb", tree.clone()).unwrap();
    click(&mut gui, reference.center());
    wait_for(&mut gui, "bbbbbb selected after the jump", 30, |h| {
        let row = h.query_by_label("bbbbbb Delete API")?;
        (row.accesskit_node().toggled() == Some(Toggled::True)).then_some(())
    });

    // 5. A click on a row opens its document in the center and selects the row.
    let fav = find_exact(&gui, "fav", tree.clone()).expect("fav task row");
    click(&mut gui, fav.center());
    wait_for(&mut gui, "the fav document in the center", 30, |h| {
        let row = h.query_by_label("t001 fav")?;
        (row.accesskit_node().toggled() == Some(Toggled::True)).then_some(())?;
        find(h, "Delete favourites across two repositories")
    });

    // 6. 「Change」 on the selected row, text and Enter tell the owner N, which opens.
    let change = gui
        .query_all_by_label("Change")
        .map(|node| node.rect())
        .filter(|rect| tree.contains(&rect.center().x))
        .min_by(|a, b| {
            let gap = |r: &egui::Rect| (r.center().y - fav.center().y).abs();
            gap(a).total_cmp(&gap(b))
        })
        .expect("Change on the selected fav row");
    click(&mut gui, change.center());
    wait_for(&mut gui, "the Change input", 30, |h| {
        find(h, "Tell orbitws#t001 fav: ")
    });
    type_text(&mut gui, "Backend first");
    key(&mut gui, egui::Key::Enter);
    let note = "用户对 orbitws#p001/t001 fav 说：Backend first";
    let nmk_dir = sandbox.store.parent().unwrap().join("nmk");
    wait_for(&mut gui, "the note in the owner N's mail", 30, |_| {
        mailed(&nmk_dir, INTENT_N, note).then_some(())
    });
    wait_for(&mut gui, "the owner N in the center", 30, |h| {
        find(h, "Agent is stopped.")
    });

    close(gui);
}

/// Whether the journal under `nmk_dir` records mail to `agent` whose first line holds `text`.
///
/// Example: (…/nmk, "n-i-fav-delete", "用户对 … 说：Backend first") -> true after the send.
fn mailed(nmk_dir: &Path, agent: &str, text: &str) -> bool {
    let Ok(dirs) = std::fs::read_dir(nmk_dir) else {
        return false;
    };
    dirs.flatten().any(|dir| {
        let events = std::fs::read_to_string(dir.path().join("events.jsonl")).unwrap_or_default();
        events.lines().any(|line| {
            let event: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
            event["ev"] == "mail"
                && event["agent"] == agent
                && event["head"]
                    .as_str()
                    .is_some_and(|head| head.contains(text))
        })
    })
}

/// The two-repository workspace: orbitws's coordination task fav (intent fav-delete) with its
/// own step Local part and a Reference to svc-b's bbbbbb; svc-b (nested, gitignored) with one
/// project, one task and two open steps. Both committed on `main`.
///
/// Example: `write_fixture(ws)` -> `ws/gsdv-spec/ps/p001.coord/t001.task-fav.md` lists svc-b#bbbbbb.
fn write_fixture(workspace: &Path) {
    let write = |path: &Path, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let svc_b = workspace.join("svc-b");
    write(
        &svc_b.join("gsdv-spec/r002.root.md"),
        "# Service B\n\n目标分支：main\n",
    );
    write(&svc_b.join("gsdv-spec/ps/p002.api/root.md"), "# API\n");
    write(
        &svc_b.join("gsdv-spec/ps/p002.api/t002.task-del.md"),
        "# Delete\n\n## [ ]bbbbbb Delete API\nOpen.\n\n## [ ]eeeeee Delete UI\nOpen.\n",
    );
    commit_repo(&svc_b);
    write(&workspace.join(".gitignore"), "svc-b/\n");
    write(
        &workspace.join("gsdv-spec/r001.root.md"),
        "# Requirements\n\n目标分支：main\n",
    );
    let project = workspace.join("gsdv-spec/ps/p001.coord");
    write(&project.join("root.md"), "# Coord\n");
    write(
        &project.join("t001.task-fav.md"),
        "# Fav\n\n意图：fav-delete\n\nDelete favourites across two repositories [1].\n\n\
         ## [ ]aaaaaa Local part\nRoot side.\n\n## References\n[1] svc-b#bbbbbb — backend delete\n",
    );
    commit_repo(workspace);
}
