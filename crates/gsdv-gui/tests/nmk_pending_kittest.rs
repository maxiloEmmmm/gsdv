//! GUI E2E: the 待确认 click flow of docs/nmk-v2.md §6 in the desktop NMK view. Behaviour is
//! asserted on the ledger and the journal; the painted text proves the list and the detail
//! panel render:
//!   1. a click on d1 makes it NS Main's focus, starts the main dialogue (journal `start` and
//!      `pending` with sent), shows it in the center and opens d1's detail panel;
//!   2. a click on d2 moves the focus: only the last click stays focused, d1 stays pending;
//!   3. 「Close」 closes the detail panel.
//!
//! Agents are the offline v2 provider.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;

/// Two pending questions of m1, clicked one after the other.
///
/// Example: click "d1 m1 导出要不要支持 Excel？" -> ledger ns.main.focus "d1", detail
/// "Awaiting reply d1"; click d2 -> focus "d2", "»d2" painted and no "»d1".
#[test]
fn nmk_pending_click_focuses_runs_main_and_opens_detail() {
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
    let workspace = nmk_workspace(&sandbox, "pendws", "## [ ]sa0001 Alpha\nAlpha.\n", &ledger);
    let mut gui = sandbox.launch();

    // 1. Click d1 in the global list (the last row painted with that text).
    let d1_row = wait_for(&mut gui, "d1 in the 待确认 list", 60, |h| {
        find(h, "Pending (2)")?;
        last_row(h, "d1 m1 导出要不要支持 Excel？")
    });
    click(&mut gui, d1_row.center());
    wait_for(&mut gui, "focus d1 in the ledger", 30, |_| {
        (read_nmk_ledger(&workspace)["ns"]["main"]["focus"] == "d1").then_some(())
    });
    wait_for(&mut gui, "journal: c-main started, d1 sent", 60, |_| {
        let started = nmk_events(&workspace, "start")
            .iter()
            .any(|row| row["agent"] == "c-main");
        let sent = nmk_events(&workspace, "pending")
            .iter()
            .any(|row| row["question"] == "d1" && row["agent"] == "c-main" && row["sent"] == true);
        (started && sent).then_some(())
    });
    wait_for(&mut gui, "c-main and d1's detail shown", 30, |h| {
        find(h, "Main · Main dialogue (c-main)")?;
        find(h, "Awaiting reply d1")?;
        find(h, "1. 只要 CSV")?;
        find(h, "用户上次说过只要 CSV。")
    });
    println!("PASS d1: focus, main dialogue running and shown, detail open");

    // 2. Click d2: only the last click stays focused; d1 stays pending.
    let d2_row = wait_for(&mut gui, "d2 row", 20, |h| {
        last_row(h, "d2 m1 列名用中文还是英文？")
    });
    click(&mut gui, d2_row.center());
    wait_for(&mut gui, "focus d2 in the ledger", 30, |_| {
        (read_nmk_ledger(&workspace)["ns"]["main"]["focus"] == "d2").then_some(())
    });
    let saved = read_nmk_ledger(&workspace);
    assert_eq!(saved["questions"]["d1"]["state"]["state"], "pending");
    wait_for(&mut gui, "d2 focused and shown, d1 not", 30, |h| {
        find(h, "Awaiting reply d2")?;
        find(h, "»d2 m1")?;
        find(h, "»d1").is_none().then_some(())
    });
    println!("PASS d2: the last click holds the focus, d1 still pending");

    // 3. Close the detail panel.
    let close_button = texts(&gui)
        .into_iter()
        .filter(|(text, _)| text.trim() == "Close")
        .map(|(_, rect)| rect)
        .max_by(|a, b| a.center().x.total_cmp(&b.center().x))
        .expect("the detail panel's Close");
    click(&mut gui, close_button.center());
    wait_for(&mut gui, "detail closed", 20, |h| {
        find(h, "Awaiting reply").is_none().then_some(())
    });
    close(gui);
}

/// Rect of the last visible painted row starting with `prefix` (after a focus mark): the
/// global list sits under the tabs, so its row comes last. Example: "d1 m1 …".
fn last_row(harness: &egui_kittest::Harness<'_, Gui>, prefix: &str) -> Option<egui::Rect> {
    texts(harness)
        .into_iter()
        .filter(|(text, _)| text.trim().trim_start_matches('»').starts_with(prefix))
        .map(|(_, rect)| rect)
        .max_by(|a, b| a.center().y.total_cmp(&b.center().y))
}
