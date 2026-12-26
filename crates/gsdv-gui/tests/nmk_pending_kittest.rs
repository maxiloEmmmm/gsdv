//! GUI E2E: a click on a 待确认 item in the desktop NMK view (docs/nmk-v2.md §6), asserted on the
//! journal, the ledger and the painted center: d1, about no document, starts the main dialogue with
//! every such item (d1 and d2 in one go) and shows it; a click on d2 then brings nothing again.
//!
//! Agents are the offline v2 provider.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;

/// Two pending questions of m1 about no document, clicked one after the other.
///
/// Example: click "d1 m1 导出要不要支持 Excel？" -> c-main shown, told [d1, d2].
#[test]
fn nmk_pending_click_opens_the_agent_with_its_items() {
    let sandbox = Sandbox::new("nmkpend");
    offline_nmk_agents(&sandbox);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let ask = |text: &str| {
        json!({"ns": "main", "asker": {"role": "m", "id": "m1"}, "kind": {"kind": "ask"},
               "text": text, "at": now, "state": {"state": "pending"}})
    };
    let mut d1 = ask("导出要不要支持 Excel？");
    d1["options"] = json!(["只要 CSV", "CSV 和 Excel"]);
    d1["recommend"] = json!("只要 CSV");
    d1["detail"] = json!("用户上次说过只要 CSV。");
    let ledger = json!({
        "agents": {"m1": {"ns": "main", "role": "m", "label": "alpha"}},
        "questions": {"d1": d1, "d2": ask("列名用中文还是英文？")},
        "serials": {"m": 1, "question": 2}
    });
    let workspace = nmk_workspace(
        &sandbox,
        "pendws",
        "## [ ]sa0001 Alpha\nAlpha.\n\n### 需要验证如下\n#### Alpha case {#c001}\n可用。\n",
        &ledger,
    );
    let mut gui = sandbox.launch();

    // 1. Click d1 in the global list (the last row painted with that text).
    let d1_row = wait_for(&mut gui, "d1 in the 待确认 list", 60, |h| {
        find(h, "Pending (2)")?;
        last_row(h, "d1 m1 导出要不要支持 Excel？")
    });
    click(&mut gui, d1_row.center());
    wait_for(&mut gui, "journal: c-main started, both given", 60, |_| {
        let started = nmk_events(&workspace, "start")
            .iter()
            .any(|row| row["agent"] == "c-main");
        let given = nmk_events(&workspace, "pending")
            .iter()
            .any(|row| row["agent"] == "c-main" && row["questions"] == json!(["d1", "d2"]));
        (started && given).then_some(())
    });
    wait_for(&mut gui, "c-main shown", 30, |h| find(h, "(c-main)"));
    wait_for(&mut gui, "told in the ledger", 30, |_| {
        (read_nmk_ledger(&workspace)["agents"]["c-main"]["told"] == json!(["d1", "d2"]))
            .then_some(())
    });
    println!("PASS d1: the main dialogue runs, shows and has both");

    let d2_row = wait_for(&mut gui, "d2 row", 20, |h| {
        last_row(h, "d2 in talk m1 列名用中文还是英文？")
    });
    click(&mut gui, d2_row.center());
    settle(&mut gui, 60);
    assert_eq!(nmk_events(&workspace, "pending").len(), 1, "nothing twice");
    println!("PASS d2: already there");
    close(gui);
}

/// Rect of the last visible painted row starting with `prefix`: the global
/// list sits under the tabs, so its row comes last. Example: "d1 m1 …".
fn last_row(harness: &egui_kittest::Harness<'_, Gui>, prefix: &str) -> Option<egui::Rect> {
    texts(harness)
        .into_iter()
        .filter(|(text, _)| text.trim().starts_with(prefix))
        .map(|(_, rect)| rect)
        .max_by(|a, b| a.center().y.total_cmp(&b.center().y))
}
