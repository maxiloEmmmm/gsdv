//! GUI E2E: a multi-repo NMK workspace restored from the store: the workspace row opens the
//! workspace aggregate, and a document row's Agent opens its intent's N (one N per intent) with
//! the start offer of that stopped N (O-52). Agents are offline stubs (no real Codex / Claude,
//! no `gsdv nmk connect`).

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use std::path::Path;

/// Restore the NMK canvas of a three-repo workspace and use its rows.
///
/// Example: clicking `Workspace orbitws` opens the aggregate (`Coordination nodes`); the
/// `Delete button` step's Agent opens the stopped n-i-fav-delete (the user stopped it), showing
/// `Agent is stopped.` and `Start agent`, which starts it (O-52); no per-node N is ever started.
#[test]
fn nmk_canvas_workspace_aggregate_and_intent_n_start() {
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
    // 1. The workspace row opens the aggregate in the work pane.
    let ws_row = wait_for(&mut gui, "workspace row", 60, |h| {
        find(h, "Workspace orbitws")
    });
    click(&mut gui, ws_row.center());
    wait_for(&mut gui, "workspace aggregate", 30, |h| {
        find(h, "Coordination nodes")
    });

    // 2. One N per intent: the Delete button step (the UI part fav lists) opens n-i-fav-delete,
    // which the user stopped (O-52): the center shows that and a [Start agent] button, which
    // starts it.
    let step = wait_for(&mut gui, "Delete button step row", 30, |h| {
        find_exact(h, "Delete button", 0.0..620.0)
    });
    let open = gui
        .query_all_by_label("Open Agent")
        .map(|node| node.rect())
        .min_by(|a, b| {
            let gap = |r: &egui::Rect| (r.center().y - step.center().y).abs();
            gap(a).total_cmp(&gap(b))
        })
        .expect("Open Agent button on the Delete button row");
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
