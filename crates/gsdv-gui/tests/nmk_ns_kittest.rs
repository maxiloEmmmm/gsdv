//! GUI E2E: the NS list of the desktop NMK view (docs/nmk-v2.md §7, §11). Behaviour is asserted
//! on the ledger and the journal; the painted text proves the rows and tabs render:
//!   1. the NS list shows Main with its tabs N / M / Documents; tab N lists n1, tab M lists m1;
//!   2. the workspace pause shows its banner; 「Confirm resume」 clears it (ledger + journal);
//!   3. 「+ NS」 creates an NS in the ledger with its main dialogue;
//!   4. clicking that NS before gsdv's lease check answered starts nothing yet; once it passes,
//!      its main dialogue starts and shows in the center without another click;
//!   5. tab N lists the documents too: a click on the task creates its N (ledger `node`), starts it
//!      and shows it; its row then reads In use, and another click opens the same N; the task has a
//!      step nobody owns, so its row is marked No M.
//!
//! Agents are the offline v2 provider.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use egui::Key;
use serde_json::json;

/// NS list, tabs, pause, + NS, opening an NS.
///
/// Example: + NS "billing" -> ledger ns.billing and agent c-billing; a click on "billing" ->
/// journal start c-billing, center "billing · Main dialogue (c-billing)".
#[test]
fn nmk_ns_list_tabs_pause_new_ns_and_open() {
    let sandbox = Sandbox::new("nmkns");
    offline_nmk_agents(&sandbox);
    let ledger = json!({
        "agents": {
            "n1": {"ns": "main", "role": "n", "label": "ui"},
            "m1": {"ns": "main", "role": "m", "label": "alpha"}
        },
        "environment_pause": {"reported_by": "m1:k13", "reason": "disk full", "at": 1},
        "serials": {"n": 1, "m": 1}
    });
    let workspace = nmk_workspace(&sandbox, "nsws", "## [ ]sa0001 Alpha\nAlpha.\n", &ledger);
    lease_gate_hold(&workspace);
    let mut gui = sandbox.launch();

    // 1. NS list and tabs: Main with tab N (n1) and tab M (m1).
    wait_for(&mut gui, "NS list with tabs", 60, |h| {
        find_exact(h, "Main", 0.0..1560.0)?;
        find_exact(h, "+ NS", 0.0..1560.0)?;
        find_exact(h, "Overview", 0.0..1560.0)?;
        find_exact(h, "Documents", 0.0..1560.0)?;
        find_exact(h, "Main / N", 0.0..1560.0)?;
        find(h, "n1 · ui")?;
        find_exact(h, "Parked >_", 0.0..1560.0)
    });
    let tab = find_exact(&gui, "M", 0.0..1560.0).expect("tab M");
    click(&mut gui, tab.center());
    wait_for(&mut gui, "tab M rows", 20, |h| {
        find_exact(h, "Main / M", 0.0..1560.0)?;
        find(h, "m1 · alpha  >_ Not running")
    });
    println!("PASS NS list: Main with tabs N / M / Documents");

    // 2. The pause banner; Confirm resume lifts it.
    find(&gui, "NMK paused by m1:k13: disk full").expect("pause banner");
    let resume = find_exact(&gui, "Confirm resume", 0.0..1560.0).expect("Confirm resume");
    click(&mut gui, resume.center());
    wait_for(&mut gui, "pause cleared in the ledger", 30, |_| {
        let saved = read_nmk_ledger(&workspace);
        (saved.is_object() && saved.get("environment_pause").is_none()).then_some(())
    });
    let resumed = nmk_events(&workspace, "resume");
    assert!(
        resumed.iter().any(|row| row["reported_by"] == "m1:k13"),
        "journal has no resume row: {resumed:?}"
    );
    wait_for(&mut gui, "banner gone", 20, |h| {
        find(h, "NMK paused by").is_none().then_some(())
    });
    println!("PASS pause: Confirm resume cleared the ledger pause");

    // 3. + NS creates an NS (an empty name takes the ID).
    let add = find_exact(&gui, "+ NS", 0.0..1560.0).expect("+ NS");
    click(&mut gui, add.center());
    wait_for(&mut gui, "New NS dialog", 20, |h| {
        find(h, "NS ID (a-z, 0-9, -)")
    });
    settle(&mut gui, 3);
    type_text(&mut gui, "billing");
    key(&mut gui, Key::Enter);
    wait_for(&mut gui, "NS billing in the ledger", 30, |_| {
        let saved = read_nmk_ledger(&workspace);
        (saved["ns"]["billing"]["label"] == "billing"
            && saved["agents"]["c-billing"]["role"] == "main")
            .then_some(())
    });
    println!("PASS + NS: billing created with c-billing");

    // 4. Clicking the new NS starts its main dialogue and shows it, here once the check is back.
    let row = wait_for(&mut gui, "billing row", 30, |h| {
        find_exact(h, "billing", 0.0..1560.0)
    });
    click(&mut gui, row.center());
    settle(&mut gui, 30);
    assert!(nmk_events(&workspace, "start").is_empty(), "started early");
    assert!(find(&gui, "try again").is_none(), "the click was refused");
    lease_gate_pass(&workspace);
    wait_for(&mut gui, "c-billing in the center", 60, |h| {
        find(h, "billing · Main dialogue (c-billing)")
    });
    wait_for(&mut gui, "journal: c-billing started", 30, |_| {
        nmk_events(&workspace, "start")
            .iter()
            .any(|row| row["agent"] == "c-billing")
            .then_some(())
    });
    wait_for(&mut gui, "billing tabs shown", 20, |h| {
        find_exact(h, "billing / M", 0.0..1560.0)
    });
    println!("PASS open NS: c-billing started and shown");

    // 5. Tab N: the documents of Main; a click on the task creates and opens its N.
    let row = find_exact(&gui, "Main", 0.0..1560.0).expect("Main row");
    click(&mut gui, row.center());
    wait_for(&mut gui, "Main shown", 20, |h| {
        find_exact(h, "Main / M", 0.0..1560.0)
    });
    let tab = find_exact(&gui, "N", 0.0..1560.0).expect("tab N");
    click(&mut gui, tab.center());
    let task = wait_for(&mut gui, "the documents in tab N", 20, |h| {
        find_exact(h, "nsws", 0.0..560.0)?;
        find_exact(h, "app", 0.0..560.0)?;
        find_exact(h, "No M >_", 0.0..1560.0)?;
        find_exact(h, "work", 0.0..560.0)
    });
    click(&mut gui, task.center());
    wait_for(&mut gui, "the task's N in the ledger", 30, |_| {
        let agent = &read_nmk_ledger(&workspace)["agents"]["n2"];
        (agent["node"] == "nsws#pa01/ta01" && agent["label"] == "work").then_some(())
    });
    wait_for(&mut gui, "its terminal in the center", 60, |h| {
        find(h, "Main · N work (n2)")
    });
    let task = wait_for(&mut gui, "its row again", 20, |h| {
        find_exact(h, "work", 0.0..560.0)
    });
    click(&mut gui, task.center());
    settle(&mut gui, 20);
    let started = nmk_events(&workspace, "start");
    let started = started.iter().filter(|row| row["agent"] == "n2").count();
    assert_eq!(started, 1, "one N per document, started once");
    println!("PASS tab N: a click on a document creates and opens its N");
    close(gui);
}
