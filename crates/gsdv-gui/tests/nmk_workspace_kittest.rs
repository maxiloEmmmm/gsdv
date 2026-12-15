//! GUI E2E: a multi-repo NMK workspace restored from the store opens its canvas with the workspace
//! node above the Repo scope, coordination and handoff marks, one M, the pending list, and the
//! workspace aggregate, and the start offer of a stopped N (O-52). Agents are offline stubs (no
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
/// Example: store with m1, a held c1 for m1, a handoff to the Fav task -> canvas shows
/// `Workspace orbitws` above `coord`, `Coordination` and `Handoff` on fav, only `M1`, a
/// `Continue` in the pending list; clicking the workspace row lists `svc-b` / `svc-c` with
/// `0/2` / `1/2` steps, `No spec`, `Default branch`, `No default branch`, `Coordination nodes`;
/// opening the stopped fav N shows `Agent is stopped.` and `Start agent`, which starts it (O-52);
/// the Delete button N's block list above its terminal holds exactly its hold awaiting the user
/// (c1, which waits for nothing, with `Continue`), headed `Blocked · Continue or type done to
/// retry 1 item`; c3, which waits for c2, is not there (it is no item awaiting the user).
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
    let task_n = "n-root-r001-p001-t001";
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
        "handoffs": {task_n: [{"from": "n-ws", "text": "Backend done in svc-b; agree the UI acceptance next", "at": 1}]},
        // The user stopped the fav task's N in an earlier run (O-52).
        "agent_configs": {task_n: {"stopped": true}}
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
    let fav = wait_for(&mut gui, "fav task row", 30, |h| {
        find_exact(h, "fav", 0.0..340.0)
    });
    // The task's badges share its row: `Handoff  Coordination 1/2`.
    wait_for(
        &mut gui,
        "Coordination and Handoff on the fav row",
        30,
        |h| {
            texts(h).into_iter().find(|(text, rect)| {
                text.contains("Handoff")
                    && text.contains("Coordination")
                    && (rect.center().y - fav.center().y).abs() < 8.0
            })
        },
    );

    // 2. One M: the pending list and the M1 tab together.
    // The pending list names the hold under m1 (`c1 m1 的工作被挡：Wait for svc-b`).
    wait_for(&mut gui, "pending list and the M1 tab", 30, |h| {
        let held = texts(h)
            .into_iter()
            .any(|(text, _)| text.contains("c1 m1") && text.contains("Wait for svc-b"));
        (held && find(h, "Continue").is_some() && find_exact(h, "M1", 0.0..1560.0).is_some())
            .then_some(())
    });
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

    // 4. O-52: the fav task's N was stopped by the user; opening it shows that and a
    // [Start agent] button (not a blank terminal), which starts it.
    let fav = wait_for(&mut gui, "fav task row again", 30, |h| {
        find_exact(h, "fav", 0.0..340.0)
    });
    let open = gui
        .query_all_by_label("Open Agent")
        .map(|node| node.rect())
        .min_by(|a, b| {
            let gap = |r: &egui::Rect| (r.center().y - fav.center().y).abs();
            gap(a).total_cmp(&gap(b))
        })
        .expect("Open Agent button on the fav row");
    click(&mut gui, open.center());
    let start = wait_for(&mut gui, "stopped N panel with Start agent", 30, |h| {
        find(h, "Agent is stopped.")?;
        find_exact(h, "Start agent", 0.0..1600.0)
    });
    assert_eq!(
        sandbox.read_store()["workspaces"][0]["nmk"]["agent_configs"][task_n]["stopped"],
        true,
        "opening the stopped N must not start it"
    );
    click(&mut gui, start.center());
    wait_for(&mut gui, "Start agent cleared the stop", 30, |_| {
        let nmk = sandbox.read_store()["workspaces"][0]["nmk"].clone();
        (nmk["agent_configs"][task_n]["stopped"] != true).then_some(())
    });

    // 5. The Delete button N's reply row counts only c1 (a hold waiting for c2 is no item
    // awaiting the user) and opens its terminal; the block list above it lists exactly c1.
    let reply = wait_for(&mut gui, "the Delete button reply row", 30, |h| {
        texts(h)
            .into_iter()
            .find(|(text, _)| text.contains("Delete button") && text.contains("(1)"))
            .map(|(_, rect)| rect)
    });
    click(&mut gui, reply.center());
    let heading = wait_for(&mut gui, "the hold list heading", 30, |h| {
        find(h, "Blocked · Continue or type done to retry 1 item")
    });
    // The block list sits in the center pane, right of the canvas side panel.
    let center = heading.left() - 1.0;
    let listed = |h: &egui_kittest::Harness<'_, Gui>, needle: &str| {
        texts(h)
            .into_iter()
            .any(|(text, rect)| text.contains(needle) && rect.left() >= center)
    };
    wait_for(&mut gui, "c1 listed with its Continue", 30, |h| {
        let continues = h
            .query_all_by_label("Continue")
            .any(|node| node.rect().left() >= center && node.rect().top() > heading.top());
        (listed(h, "c1 m1") && continues).then_some(())
    });
    assert!(
        !listed(&gui, "c3 m1"),
        "the hold waiting for c2 is listed above the N terminal: {:?}",
        texts(&gui)
    );
    assert!(
        find(&gui, "Blocked · 2 items").is_none(),
        "the block list counts the waiting hold"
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
