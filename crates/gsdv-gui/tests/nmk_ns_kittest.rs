//! GUI E2E: the NS tabs and the menu of the desktop NMK view (docs/nmk-v2.md §7, §11). Behaviour is
//! asserted on the ledger and the journal; the painted text proves the rows and tabs render:
//!   1. Main shows as a tab with its counts, over its tabs N / M / Documents; tab N lists n1, tab M
//!      lists m1;
//!   2. the workspace pause shows its banner; 「Confirm resume」 clears it (ledger + journal);
//!   3. 「New NS」 of the menu creates an NS in the ledger with its main dialogue;
//!   4. before gsdv's lease check answered that starts nothing yet; once it passes, its main dialogue
//!      starts and shows in the center; clicking another NS shows its main dialogue without starting
//!      it, Enter there starts it;
//!   5. tab N lists the documents too: a click on the task creates its N (ledger `node`), starts it
//!      and shows it; its icon then turns green, and another click opens the same N; the task has a
//!      step nobody owns, so its row is marked No M. With two NS nobody claimed the documents: they
//!      show behind the box, marked Unclaimed, until that click makes them Main's;
//!      then names and removal by a right click: a new name on an NS tab and on m1's row, an NS
//!      removed after the question, its main dialogue stopped, the center on the other NS;
//!   6. with 12 NS two rows of tabs show, the chosen NS always one of them, the rest counted and
//!      reached with the wheel; one found that way opens; the counts stand under the names;
//!   7. the menu: on empty center, the overview and a pending row the workspace's actions; on an NS,
//!      an agent's row and its open terminal the agent's first; pause and resume through it.
//!
//! Agents are the offline v2 provider.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Key, PointerButton, Pos2};
use serde_json::json;

/// A place in the center of the view.
const CENTER: Pos2 = Pos2::new(1100.0, 500.0);
/// The names of the NS besides Main in part 6, by ID order.
const NAMES: [&str; 11] = [
    "导出与归档",
    "搜索",
    "billing-reports",
    "权限与登录改造",
    "mobile",
    "同步备份与灾难恢复演练",
    "notifications",
    "数据迁移",
    "admin",
    "多语言支持",
    "release",
];
/// The menu's entries for the workspace.
const OWN: [&str; 4] = ["Overview", "Role settings", "New NS", "Pause workspace"];
/// The menu's entries for a running agent.
const AGENT: [&str; 3] = ["Restart", "New session…", "Stop"];
/// The menu's entries for an NS, on its tab and its main dialogue.
const NS: [&str; 2] = ["Rename NS…", "Remove NS"];

/// NS tabs, pause, New NS, opening an NS, many NS, the menu.
///
/// Example: New NS "billing" -> ledger ns.billing and agent c-billing; a click on "billing" ->
/// journal start c-billing, center "(c-billing)".
#[test]
fn nmk_ns_tabs_pause_new_ns_open_and_menu() {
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
    let workspace = nmk_workspace(
        &sandbox,
        "nsws",
        "## [ ]sa0001 Alpha\nAlpha.\n\n### 需要验证如下\n#### Alpha case {#c001}\n可用。\n",
        &ledger,
    );
    lease_gate_hold(&workspace);
    let mut gui = sandbox.launch();

    // 1. The NS and its tabs: Main with tab N (n1) and tab M (m1).
    wait_for(&mut gui, "the NS with its tabs", 60, |h| {
        find_exact(h, "Main", 0.0..1560.0)?;
        find_exact(h, "Documents", 0.0..1560.0)?;
        let n1 = find(h, "n1 · ui")?;
        opener(h, n1)
    });
    let tab = find_exact(&gui, "M", 0.0..1560.0).expect("tab M");
    click(&mut gui, tab.center());
    wait_for(&mut gui, "tab M rows", 20, |h| {
        row_with(h, "m1 · alpha", "Not running")
    });
    assert!(
        find_exact(&gui, "Overview", 0.0..1560.0).is_none(),
        "in the menu only"
    );
    println!("PASS NS: Main with tabs N / M / Documents");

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

    // 3. New NS creates an NS (an empty name takes the ID).
    nmk_menu(&mut gui, CENTER, "New NS");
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
    println!("PASS New NS: billing created with c-billing");

    // 4. The new NS starts its main dialogue and shows it, here once the check is back.
    settle(&mut gui, 30);
    assert!(nmk_events(&workspace, "start").is_empty(), "started early");
    assert!(find(&gui, "try again").is_none(), "the click was refused");
    lease_gate_pass(&workspace);
    wait_for(&mut gui, "c-billing in the center", 60, |h| {
        find(h, "(c-billing)")
    });
    wait_for(&mut gui, "journal: c-billing started", 30, |_| {
        nmk_events(&workspace, "start")
            .iter()
            .any(|row| row["agent"] == "c-billing")
            .then_some(())
    });
    let row = wait_for(&mut gui, "billing row", 30, |h| {
        find_exact(h, "billing", 0.0..1560.0)
    });
    click(&mut gui, row.center());
    wait_for(&mut gui, "billing's tab M", 20, |h| find(h, "No M yet"));
    println!("PASS open NS: c-billing started and shown");

    // 5. Tab N: the documents of Main; the text of the task shows it and starts nothing, its `>_`
    // creates and opens its N.
    let row = find_exact(&gui, "Main", 0.0..1560.0).expect("Main row");
    click(&mut gui, row.center());
    wait_for(&mut gui, "Main shown", 20, |h| find(h, "m1 · alpha"));
    let tab = find_exact(&gui, "N", 0.0..1560.0).expect("tab N");
    click(&mut gui, tab.center());
    // Two NS, and nobody claimed them.
    let shut = wait_for(&mut gui, "the box", 20, |h| {
        labelled(h, "Show finished and unclaimed (3)")
    });
    assert!(find_exact(&gui, "work", 0.0..660.0).is_none());
    click(&mut gui, shut.center());
    let task = wait_for(&mut gui, "the documents in tab N", 20, |h| {
        find_exact(h, "nsws", 0.0..660.0)?;
        // Its only project shows as one with the repository.
        assert!(find_exact(h, "app", 0.0..660.0).is_none());
        row_with(h, "work", "Unclaimed")
    });
    shot(&mut gui, "gui-unclaimed");
    let before = nmk_events(&workspace, "start").len();
    click(&mut gui, task.center());
    wait_for(&mut gui, "the document in a panel", 20, |h| {
        find(h, "Root / work")
    });
    settle(&mut gui, 20);
    assert!(read_nmk_ledger(&workspace)["agents"]["n2"].is_null());
    assert_eq!(nmk_events(&workspace, "start").len(), before);
    // The button at the right end of the same row.
    let task = wait_for(&mut gui, "its row beside the panel", 20, |h| {
        find_exact(h, "work", 0.0..660.0)
    });
    let open = opener(&gui, task).expect("its button");
    click(&mut gui, open.center());
    wait_for(&mut gui, "the task's N in the ledger", 30, |_| {
        let agent = &read_nmk_ledger(&workspace)["agents"]["n2"];
        (agent["node"] == "nsws#pa01/ta01" && agent["label"] == "work").then_some(())
    });
    wait_for(&mut gui, "its terminal in the center", 60, |h| {
        find(h, "(n2)")
    });
    let task = wait_for(&mut gui, "its row again", 20, |h| {
        row_with(h, "work", "No M")?;
        assert!(find(h, "Unclaimed").is_none(), "Main's now");
        find_exact(h, "work", 0.0..660.0)
    });
    assert!(row_with(&gui, "work", "1").is_some(), "one step to do");
    let open = opener(&gui, task).expect("its button");
    click(&mut gui, open.center());
    settle(&mut gui, 20);
    let started = nmk_events(&workspace, "start");
    let started = started.iter().filter(|row| row["agent"] == "n2").count();
    assert_eq!(started, 1, "one N per document, started once");
    println!("PASS tab N: the text shows the document, >_ creates and opens its N");

    // 「仅活跃」 leaves its row and the repository above it, open; unticked, the rest is back.
    let only = labelled(&gui, "Running N only (").expect("the chip");
    click(&mut gui, only.center());
    wait_for(&mut gui, "only what runs", 20, |h| {
        find_exact(h, "nsws", 0.0..660.0)?;
        find_exact(h, "work", 0.0..660.0)?;
        labelled(h, "Show finished").is_none().then_some(())
    });
    assert!(find_exact(&gui, "docs/", 0.0..660.0).is_none());
    shot(&mut gui, "gui-running-only");
    let only = labelled(&gui, "Running N only (").expect("the chip");
    click(&mut gui, only.center());
    settle(&mut gui, 5);
    println!("PASS tab N: only the rows whose N runs");

    // Tab M with m1 opened, then tab N again: n2 is back in the center, its document beside it.
    let tab = find_exact(&gui, "M", 0.0..1560.0).expect("tab M");
    click(&mut gui, tab.center());
    let m = wait_for(&mut gui, "m1's row", 20, |h| find(h, "m1 · alpha"));
    click(&mut gui, m.center());
    wait_for(&mut gui, "m1 in the center", 60, |h| find(h, "(m1)"));
    let tab = find_exact(&gui, "N", 0.0..1560.0).expect("tab N");
    click(&mut gui, tab.center());
    wait_for(&mut gui, "n2 in the center again", 60, |h| find(h, "(n2)"));
    assert!(find(&gui, "Root / work").is_some(), "its document stays");
    println!("PASS back to tab N: its agent and document again");

    // Another NS and Main again: n2 there too; Main clicked once more: its main dialogue.
    let row = find_exact(&gui, "billing", 0.0..660.0).expect("billing row");
    click(&mut gui, row.center());
    wait_for(&mut gui, "billing's agent", 60, |h| find(h, "(c-billing)"));
    let row = find_exact(&gui, "Main", 0.0..660.0).expect("Main row");
    click(&mut gui, row.center());
    wait_for(&mut gui, "n2 of Main again", 60, |h| find(h, "(n2)"));
    find_exact(&gui, "work", 0.0..660.0).expect("tab N with its row");
    assert!(find(&gui, "Root / work").is_some(), "its document stays");
    let row = find_exact(&gui, "Main", 0.0..660.0).expect("Main row");
    click(&mut gui, row.center());
    wait_for(&mut gui, "Main's main dialogue", 60, |h| {
        find(h, "(c-main)")
    });
    println!("PASS back to an NS: its agent; a second click: its main dialogue");

    // Opened after n2, the main dialogue is what tab N comes back to.
    for (tab, agent) in [("M", "(m1)"), ("N", "(c-main)")] {
        let tab = find_exact(&gui, tab, 0.0..1560.0).expect("the tab");
        click(&mut gui, tab.center());
        wait_for(&mut gui, agent, 60, |h| find(h, agent));
    }
    println!("PASS back to tab N: the main dialogue when it was opened last");

    // Another name for billing and for m1: the dialog starts with the old one.
    let rename = |gui: &mut egui_kittest::Harness<'static, Gui>, at: Pos2, entry: &str, name| {
        nmk_menu(gui, at, entry);
        wait_for(gui, "the rename dialog", 20, |h| find(h, "New name · "));
        settle(gui, 3);
        shot(gui, "gui-rename");
        for _ in 0..12 {
            key(gui, Key::Backspace);
        }
        type_text(gui, name);
        key(gui, Key::Enter);
    };
    let row = find_exact(&gui, "billing", 0.0..660.0).expect("billing's tab");
    rename(&mut gui, row.center(), "Rename NS…", "Invoices");
    let row = wait_for(&mut gui, "the new name on the tab", 20, |h| {
        find_exact(h, "Invoices", 0.0..660.0)
    });
    let tab = find_exact(&gui, "M", 0.0..1560.0).expect("tab M");
    click(&mut gui, tab.center());
    let m = wait_for(&mut gui, "m1's row", 20, |h| find(h, "m1 · alpha"));
    rename(&mut gui, m.center(), "Rename…", "engine");
    wait_for(&mut gui, "the new names saved", 30, |h| {
        find(h, "m1 · engine")?;
        let saved = read_nmk_ledger(&workspace);
        (saved["ns"]["billing"]["label"] == "Invoices"
            && saved["agents"]["m1"]["label"] == "engine")
            .then_some(())
    });

    // Invoices goes, with c-billing, which shows; the question names what stops.
    click(&mut gui, row.center());
    wait_for(&mut gui, "its agent", 60, |h| find(h, "(c-billing)"));
    nmk_menu(&mut gui, row.center(), "Remove NS");
    wait_for(&mut gui, "the question", 20, |h| {
        find(h, "Remove NS Invoices? This stops c-billing")
    });
    shot(&mut gui, "gui-remove-ns");
    confirm(&mut gui);
    wait_for(&mut gui, "Main in its place", 30, |h| {
        find(h, "(c-main)")?;
        assert!(find_exact(h, "Main", 0.0..660.0).is_some());
        let saved = read_nmk_ledger(&workspace);
        let gone = find_exact(h, "Invoices", 0.0..660.0).is_none();
        (gone && saved["removed_ns"]["billing"]["agents"]["c-billing"].is_object()).then_some(())
    });
    let stops = nmk_events(&workspace, "stop");
    assert!(stops.iter().any(|row| row["agent"] == "c-billing"));
    let tab = find_exact(&gui, "N", 0.0..1560.0).expect("tab N");
    click(&mut gui, tab.center());
    wait_for(&mut gui, "tab N of Main", 20, |h| find(h, "n1 · ui"));
    println!("PASS names and removal: nothing but the name changes; the NS goes once confirmed");
    close(gui);

    // 6. Twelve NS. The names in sight and how many the arrows say are not.
    let mut ledger = json!({
        "ns": {}, "serials": {"n": 1, "m": 1, "change": 1, "question": 1},
        "agents": {"n1": {"ns": "main", "role": "n", "label": "ui"},
                   "m1": {"ns": "main", "role": "m", "label": "alpha", "stopped_by_main": true}},
        "changes": {"c1": {"ns": "main", "m": "m1", "node": "nsws#pa01/ta01/sa0001",
                           "text": "Alpha", "at": 1, "branch": "nmk/main/c1"}},
        "questions": {"d1": {"ns": "main", "asker": {"role": "m", "id": "m1"},
                             "kind": {"kind": "ask"}, "text": "先做哪个？", "at": 1,
                             "state": {"state": "pending"}}}
    });
    for (at, name) in NAMES.iter().enumerate() {
        let id = format!("s{at:02}");
        ledger["agents"][format!("c-{id}")] = json!({"ns": id, "role": "main", "label": name});
        ledger["ns"][id] = json!({"label": name});
    }
    write_nmk_ledger(&workspace, &ledger);
    let mut gui = sandbox.launch_wgpu_system_fonts();
    let main = wait_for(&mut gui, "Main's tab", 60, |h| {
        // One question, one open change, one stalled M.
        row_with(h, "Main", "1")?;
        row_with(h, "Main", "!")?;
        find_exact(h, "Main", 0.0..660.0)
    });
    // The tabs end where the bar with N / M / Documents begins.
    let tabs_end = find_exact(&gui, "Documents", 0.0..660.0)
        .expect("tabs")
        .top()
        - 8.0;
    let shown = |h: &egui_kittest::Harness<'_, Gui>| -> Vec<String> {
        let rows = texts(h).into_iter();
        rows.filter(|(text, rect)| {
            let name = text == "Main" || NAMES.contains(&text.as_str());
            name && rect.left() < 660.0 && rect.top() < tabs_end
        })
        .map(|(text, _)| text)
        .collect()
    };
    let hidden = |h: &egui_kittest::Harness<'_, Gui>| -> usize {
        let rows = texts(h).into_iter();
        rows.filter(|(_, rect)| (560.0..660.0).contains(&rect.left()) && rect.top() < tabs_end)
            .filter_map(|(text, _)| text.trim().parse::<usize>().ok())
            .sum()
    };
    let mut seen = shown(&gui);
    assert!(hidden(&gui) > 0, "12 NS fit nowhere:\n{}", screen(&gui));
    shot(&mut gui, "gui-12-light");
    for _ in 0..12 {
        wheel(&mut gui, main.center(), 0.0, -40.0);
        settle(&mut gui, 6);
        let now = shown(&gui);
        assert!(now.iter().any(|text| text == "Main"), "Main left: {now:?}");
        assert_eq!(now.len() + hidden(&gui), 12, "{}", screen(&gui));
        seen.extend(now);
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 12, "the wheel reaches every NS: {seen:?}");
    let last = find_exact(&gui, "release", 0.0..660.0).expect("the last NS");
    click(&mut gui, last.center());
    wait_for(&mut gui, "its main dialogue", 60, |h| find(h, "(c-s10)"));
    assert!(shown(&gui).iter().any(|text| text == "release"));
    // It only shows; Enter starts it, no other key. (The journal is the first app's in this process.)
    let line = "The main dialogue isn't running: Enter starts it";
    wait_for(&mut gui, "how to start it", 20, |h| find(h, line));
    type_text(&mut gui, "x");
    settle(&mut gui, 20);
    assert!(
        find(&gui, line).is_some(),
        "a click on an NS starts nothing"
    );
    key(&mut gui, Key::Enter);
    wait_for(&mut gui, "Enter starts it", 60, |h| {
        find(h, "native session c-s10")?;
        find(h, line).is_none().then_some(())
    });
    println!("PASS 12 NS: two rows, the rest counted, the wheel, a click");

    // 7. The menu. With an agent's terminal open "Close" is there wherever the click is.
    let release = find_exact(&gui, "release", 0.0..660.0).expect("release");
    let running: Vec<&str> = AGENT
        .into_iter()
        .chain(NS)
        .chain(OWN)
        .chain(["Close"])
        .collect();
    entries(&mut gui, release.center(), &running);
    entries(&mut gui, CENTER, &running);
    shot(&mut gui, "gui-12-terminal");
    let d1 = find(&gui, "先做哪个？").expect("d1");
    let own: Vec<&str> = OWN.into_iter().chain(["Close"]).collect();
    entries(&mut gui, d1.center(), &own);
    for _ in 0..12 {
        wheel(&mut gui, release.center(), 0.0, 40.0);
    }
    let main = wait_for(&mut gui, "Main in reach", 20, |h| {
        find_exact(h, "Main", 185.0..660.0)
    });
    click(&mut gui, main.center());
    let n1 = wait_for(&mut gui, "n1's row", 60, |h| {
        find(h, "(c-main)")?;
        find(h, "n1 · ui")
    });
    let parked = ["Remove from the N list", "Start", "New session…", "Rename…"]
        .into_iter()
        .chain(OWN);
    let parked: Vec<&str> = parked.chain(["Close"]).collect();
    entries(&mut gui, n1.center(), &parked);
    nmk_menu(&mut gui, CENTER, "Overview");
    wait_for(&mut gui, "the overview", 20, |h| {
        find_exact(h, "Overview", 660.0..1560.0)
    });
    entries(&mut gui, CENTER, &OWN);
    shot(&mut gui, "gui-12-overview");
    nmk_menu(&mut gui, CENTER, "Pause workspace");
    wait_for(&mut gui, "the question", 20, |h| {
        find(h, "Pause this workspace?")
    });
    shot(&mut gui, "gui-12-pause-asked");
    confirm(&mut gui);
    wait_for(&mut gui, "paused by the user", 30, |h| {
        find(h, "NMK paused by you")?;
        (read_nmk_ledger(&workspace)["environment_pause"]["reported_by"] == "user").then_some(())
    });
    settle(&mut gui, 5);
    entries(
        &mut gui,
        CENTER,
        &["Overview", "Role settings", "New NS", "Confirm resume"],
    );
    nmk_menu(&mut gui, CENTER, "Confirm resume");
    wait_for(&mut gui, "resumed", 30, |h| {
        let saved = read_nmk_ledger(&workspace);
        (find(h, "NMK paused by").is_none() && saved.get("environment_pause").is_none())
            .then_some(())
    });
    println!("PASS menu: its entries by place; pause and resume through it");
    close(gui);
}

/// Click the Confirm button of the open question. Example: "Pause this workspace?" -> paused.
fn confirm(gui: &mut egui_kittest::Harness<'static, Gui>) {
    // The dialog's title says Confirm too; its button stands lowest.
    let rows = texts(gui).into_iter();
    let button = rows
        .filter(|(text, _)| text.trim() == "Confirm")
        .max_by(|a, b| a.1.top().total_cmp(&b.1.top()))
        .expect("the Confirm button");
    click(gui, button.1.center());
}

/// Open the menu at `at`, check that it holds exactly `want` in order, and close it. Example: (an
/// NS, [Restart, …, Pause workspace]).
fn entries(gui: &mut egui_kittest::Harness<'static, Gui>, at: Pos2, want: &[&str]) {
    let before = texts(gui);
    click_with(gui, at, PointerButton::Secondary);
    wait_for(gui, "the menu", 20, |h| {
        find_exact(h, "Role settings", 0.0..1560.0)
    });
    settle(gui, 3);
    let known = [
        &AGENT[..],
        &NS[..],
        &OWN[..],
        &[
            "Remove from the N list",
            "Start",
            "Rename…",
            "Confirm resume",
            "Close",
        ],
    ]
    .concat();
    let mut rows: Vec<_> = texts(gui)
        .into_iter()
        .filter(|row| known.contains(&row.0.trim()) && !before.contains(row))
        .collect();
    // Tiles read row by row.
    rows.sort_by(|a, b| {
        let place = |rect: &egui::Rect| (rect.top().round() as i32, rect.left().round() as i32);
        place(&a.1).cmp(&place(&b.1))
    });
    let got: Vec<&str> = rows.iter().map(|(text, _)| text.trim()).collect();
    assert_eq!(got, want, "the menu at {at:?}");
    shot(
        gui,
        &format!("gui-12-menu-{}", want.join("-").replace(' ', "_")),
    );
    key(gui, Key::Escape);
    wait_for(gui, "the menu closed", 20, |h| {
        find_exact(h, "Role settings", 0.0..1560.0)
            .is_none()
            .then_some(())
    });
}
