//! GUI E2E: the 概览 (Overview) document tree of the desktop NMK view (docs/nmk-v2.md §7):
//! only unfinished nodes, every node folded until its caret unfolds it, and a click on a node
//! opens its document in the center (the runtime's center owner shows it). Agents are the
//! offline v2 provider.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;

/// The open step of task work.
const OPEN_STEP: &str = "未完成步骤";

/// Tree folded at first; unfolding shows the open step only; the step opens its document.
///
/// Example: "ovws" folded -> unfold down to "未完成步骤"; "已完成步骤" and task "finished"
/// never show; a click on "未完成步骤" -> "未完成的说明。" in the center.
#[test]
fn nmk_overview_tree_unfinished_folded_and_opens_docs() {
    let sandbox = Sandbox::new("nmkov");
    offline_nmk_agents(&sandbox);
    let steps = format!(
        "## [x]aaaaa1 已完成步骤\n\n已完成的说明。\n\n## [ ]bbbbb2 {OPEN_STEP}\n\n未完成的说明。\n"
    );
    let workspace = nmk_workspace(&sandbox, "ovws", &steps, &json!({}));
    // A task whose every step is done: it never shows.
    std::fs::write(
        workspace.join("gsdv-spec/ps/pa01.app/ta02.task-finished.md"),
        "# finished\n\n全部做完的任务。\n\n## [x]ccccc3 全部完成\n\n做完了。\n",
    )
    .unwrap();
    git(&workspace, &["add", "-A"]);
    git(&workspace, &["commit", "-qm", "finished task"]);
    let mut gui = sandbox.launch();

    let tab = wait_for(&mut gui, "the Overview tab", 60, |h| {
        find_exact(h, "Overview", 0.0..1560.0)
    });
    click(&mut gui, tab.center());
    wait_for(&mut gui, "the folded tree", 60, |h| {
        find_exact(h, "Documents", 0.0..1560.0)?;
        folded_rows(h)
            .into_iter()
            .find(|(label, _)| label == "ovws")
    });
    assert!(
        find(&gui, OPEN_STEP).is_none(),
        "the tree did not start folded:\n{}",
        screen(&gui)
    );

    // Unfold folded nodes one at a time until the open step shows.
    for _ in 0..8 {
        if find(&gui, OPEN_STEP).is_some() {
            break;
        }
        let (label, caret) = folded_rows(&gui).into_iter().next().expect("a folded node");
        click(&mut gui, caret);
        wait_for(&mut gui, "the node unfolded", 20, |h| {
            folded_rows(h)
                .iter()
                .all(|(other, _)| *other != label)
                .then_some(())
        });
    }
    let step = wait_for(&mut gui, "the open step", 20, |h| {
        find_exact(h, OPEN_STEP, 0.0..1560.0)
    });
    let text = screen(&gui);
    assert!(
        !text.contains("已完成步骤") && !text.contains("finished") && !text.contains("全部完成"),
        "finished nodes are in the tree:\n{text}"
    );
    println!("PASS tree: unfinished only, folded until unfolded");

    // A click on the step opens its document in the center.
    click(&mut gui, step.center());
    wait_for(&mut gui, "the step's document in the center", 30, |h| {
        let body = find(h, "未完成的说明。")?;
        (body.left() > step.right()).then_some(())
    });
    println!("PASS doc: the node's document opened in the center");
    close(gui);
}
