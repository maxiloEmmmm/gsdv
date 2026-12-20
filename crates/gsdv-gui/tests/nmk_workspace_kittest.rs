//! GUI E2E: a multi-repo NMK workspace restored from the store opens its canvas with the workspace
//! node above the Repo scope and the intent's N tab beside it, coordination marks, one M, the
//! pending list, the workspace aggregate, and a document row's Agent opening its intent's N (one
//! N per intent) with the start offer of that stopped N (O-52). Agents are offline stubs (no
//! real Codex / Claude, no `gsdv nmk connect`).

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use std::path::Path;

/// Restore the NMK canvas of a three-repo workspace and read its rows.
///
/// Example: store with m1, a held c1 for m1, a takeover note for the fav-delete N -> canvas shows
/// `Workspace orbitws` above `coord` with the tab `N · fav-delete` on its row, `Coordination` on
/// fav (no handoff mark), only `M1`; gsdv's hold on c1 is not in the user's list (no
/// `Continue`), the Progress board lists under `Stuck` the root `Delete button c2 · k1 …` with
/// `└ Delete button c3 · Waiting for c2` under it, then `Delete button c1 · Held: Wait for
/// svc-b`; clicking the workspace row lists `svc-b` / `svc-c` with `0/2` / `1/2` steps,
/// `No spec`, `Default branch`, `No default branch`, `Coordination nodes`; the `Local part`
/// step's Agent opens the stopped n-i-fav-delete (the user stopped it), showing `Agent is
/// stopped.` and `Start agent`, which starts it (O-52); no per-node N is ever started.
#[test]
fn nmk_canvas_restores_workspace_row_marks_single_m_and_aggregate() {
    let sandbox = Sandbox::new("nmkws");
    let workspace = sandbox.dir("orbitws");
    offline_nmk_agents(&sandbox);
    write_fixture(&workspace);
    let k1_tree = sandbox.root.join("k1-tree");
    git(
        &workspace,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "nmk/k1-probe",
            k1_tree.to_str().unwrap(),
        ],
    );
    // One N per intent: the fav task's `意图：fav-delete` makes every document under it, and the
    // UI step it lists, the N `n-i-fav-delete`'s.
    let intent_n = "n-i-fav-delete";
    let nmk = json!({
        "enabled": true,
        "managers": {"m1": "M1"},
        "changes": {
            // M1's own work on c1 is held.
            "c1": {"source_n": "n-root-r001-p001-t002-dddddd", "manager": "m1", "kind": "development",
                   "text": "Delete button", "workers": [], "results": {}, "reviews": [],
                   "blocks": [{"id": 7, "action": {"work": {"agent": "m1"}}, "reason": "Wait for svc-b", "since": 0}]},
            "c2": {"source_n": "n-root-r001-p001-t002-dddddd", "manager": "m1", "kind": "development",
                   "text": "Probe work", "workers": ["k1"], "dispatch_rounds": {"k1": 0},
                   "results": {}, "reviews": [], "blocks": []},
            // Waits for c2 (a `depend`): it continues by itself when c2 lands.
            "c3": {"source_n": "n-root-r001-p001-t002-dddddd", "manager": "m1", "kind": "development",
                   "text": "Delete confirm", "workers": [], "results": {}, "reviews": [],
                   "blocks": [{"id": 9, "action": {"work": {"agent": "m1"}}, "reason": "", "since": 0,
                               "waits_for": [{"change": "c2"}]}]}
        },
        "workers": {"k1": {"manager": "m1", "label": "Probe"}},
        "worktrees": {"k1": {"path": k1_tree, "cwd": k1_tree, "change": "c2", "plan": 0}},
        "handoffs": {intent_n: [{"from": "n-ws", "text": "Backend done in svc-b; agree the UI acceptance next", "at": 1}]},
        // The user stopped the fav-delete N in an earlier run (O-52).
        "agent_configs": {intent_n: {"stopped": true}}
    });
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "nmk": nmk}]
    }));

    let mut gui = sandbox.launch();
    // 1. The workspace row sits above the Repo / Project scope; fav carries both marks.
    let (ws_row, scope) = wait_for(&mut gui, "workspace row above the coord scope", 60, |h| {
        let ws = find(h, "Workspace orbitws")?;
        let scope = texts(h)
            .into_iter()
            .filter(|(text, _)| text.trim() == "coord")
            .map(|(_, rect)| rect)
            .min_by(|a, b| a.top().total_cmp(&b.top()))?;
        Some((ws, scope))
    });
    assert!(
        ws_row.top() < scope.top(),
        "workspace row {ws_row:?} must sit above {scope:?}"
    );
    // The intent's N has its tab on the workspace row.
    let tab = wait_for(&mut gui, "the N · fav-delete tab", 30, |h| {
        find_exact(h, "N · fav-delete", 0.0..1600.0)
    });
    assert!(
        (tab.center().y - ws_row.center().y).abs() < 8.0,
        "the intent tab {tab:?} must share the workspace row {ws_row:?}"
    );
    let fav = wait_for(&mut gui, "fav task row", 30, |h| {
        find_exact(h, "fav", 0.0..340.0)
    });
    // The task's badge shares its row: `Coordination 1/2`, no `Handoff`.
    let badge = wait_for(&mut gui, "Coordination on the fav row", 30, |h| {
        texts(h).into_iter().find(|(text, rect)| {
            text.contains("Coordination") && (rect.center().y - fav.center().y).abs() < 8.0
        })
    });
    assert!(
        !badge.0.contains("Handoff"),
        "a handoff mark on fav: {badge:?}"
    );

    // 2. One M; gsdv's hold is the N's, not the user's: no row, no Continue. Progress says it.
    let progress = wait_for(&mut gui, "the Progress tab and the M1 tab", 30, |h| {
        find_exact(h, "M1", 0.0..1560.0)?;
        find_exact(h, "Progress", 0.0..400.0)
    });
    for absent in ["Continue", "Wait for svc-b", "type done"] {
        assert!(
            find(&gui, absent).is_none(),
            "{absent:?} in the user's list:\n{}",
            screen(&gui)
        );
    }
    click(&mut gui, progress.center());
    // The board's 卡住 forest: c2 (k1's) blocks c3, so it is the first root with c3 under it;
    // M1's held c1 is a root of its own, with its hold's reason.
    let mut tops = Vec::new();
    for line in [
        "Stuck",
        "Delete button c2 · k1",
        "└ Delete button c3 · Waiting for c2",
        "Delete button c1 · Held: Wait for svc-b",
    ] {
        tops.push(wait_for(&mut gui, line, 30, |h| find(h, line)).top());
    }
    assert!(
        tops.windows(2).all(|pair| pair[0] < pair[1]),
        "the board is out of order: {tops:?}\n{}",
        screen(&gui)
    );
    // 3. The workspace row opens the aggregate in the work pane.
    let ws_row = find(&gui, "Workspace orbitws").expect("workspace row");
    click(&mut gui, ws_row.center());
    wait_for(&mut gui, "workspace aggregate", 30, |h| {
        let text = screen(h);
        let all = [
            "Coordination nodes",
            "svc-b",
            "svc-c",
            "0/2",
            "1/2",
            "No spec",
            "Default branch",
            "No default branch",
        ];
        all.iter().all(|needle| text.contains(needle)).then_some(())
    });

    // 4. One N per intent: the Local part step's Agent opens n-i-fav-delete, which the user
    // stopped (O-52): the center shows that and a [Start agent] button, which starts it.
    let step = wait_for(&mut gui, "Local part step row", 30, |h| {
        find_exact(h, "Local part", 0.0..400.0)
    });
    let open = gui
        .query_all_by_label("Open Agent")
        .map(|node| node.rect())
        .min_by(|a, b| {
            let gap = |r: &egui::Rect| (r.center().y - step.center().y).abs();
            gap(a).total_cmp(&gap(b))
        })
        .expect("Open Agent button on the Local part row");
    click(&mut gui, open.center());
    let start = wait_for(&mut gui, "stopped N panel with Start agent", 30, |h| {
        find(h, "Agent is stopped.")?;
        find_exact(h, "Start agent", 0.0..1600.0)
    });
    assert_eq!(
        sandbox.read_store()["workspaces"][0]["nmk"]["agent_configs"][intent_n]["stopped"],
        true,
        "opening the stopped N must not start it"
    );
    click(&mut gui, start.center());
    wait_for(&mut gui, "Start agent cleared the stop", 30, |_| {
        let nmk = sandbox.read_store()["workspaces"][0]["nmk"].clone();
        (nmk["agent_configs"][intent_n]["stopped"] != true).then_some(())
    });
    // The step had no N of its own: only the intent's N ran.
    let stopped = sandbox.read_store()["workspaces"][0]["nmk"]["agent_configs"].clone();
    assert!(
        stopped
            .as_object()
            .is_none_or(|configs| configs.keys().all(|id| !id.starts_with("n-root"))),
        "a per-node N got a config: {stopped}"
    );

    close(gui);
}

/// The orbit-shaped workspace: a root spec with a coordinating task, `svc-b` (nested repo with
/// one ticked and one open step) and `svc-c` (a repo without spec), all committed on `main`.
///
/// Example: `write_fixture(ws)` -> `ws/gsdv-spec/ps/p001.coord/t001.task-fav.md` references svc-b.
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
        "# Delete\n\n## [x]bbbbbb Delete API\nDone.\n\n## [ ]eeeeee Delete UI\nOpen.\n",
    );
    commit_repo(&svc_b);
    let svc_c = workspace.join("svc-c");
    write(&svc_c.join("README.md"), "c\n");
    commit_repo(&svc_c);
    write(&workspace.join(".gitignore"), "svc-b/\nsvc-c/\n");
    write(
        &workspace.join("gsdv-spec/r001.root.md"),
        "# Requirements\n\n目标分支：main\n",
    );
    let project = workspace.join("gsdv-spec/ps/p001.coord");
    write(&project.join("root.md"), "# Coord\n");
    write(
        &project.join("t001.task-fav.md"),
        "# Fav\n\n意图：fav-delete\n\n删除收藏横跨两个仓库 [1] [2]。\n\n## [ ]aaaaaa Local part\nRoot side.\n\n\
         ## References\n[1] svc-b#bbbbbb — 后端删除\n[2] orbitws#dddddd — 前端（前置：[1]）\n",
    );
    write(
        &project.join("t002.task-ui.md"),
        "# UI\n\n## [ ]dddddd Delete button\nOpen.\n",
    );
    commit_repo(workspace);
}
