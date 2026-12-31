//! GUI E2E: the overview page of the desktop NMK view (docs/nmk-v2.md §7), its past seeded in
//! the journal:
//!   1. 「Overview」 of the menu opens it under its title, without starting a process or writing the
//!      ledger: the question's row first, then the stuck one, the running one, the next steps in
//!      the order of their prerequisites, right of now what each waits for; the tab counts and the
//!      steps; a right click on it opens the same menu;
//!   2. a click on a row shows its story; Ctrl + wheel zooms out to work that ended before the
//!      window; a drag pans back, 「Back to now」 returns;
//!   3. a click on 「For you: …」 is the click on d1 in the 待确认 list: the agent that answers it opens;
//!   4. 「Overview」 again comes back to the tab shown last; a tab shows its NS.
//!
//! Agents are the offline v2 provider.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Event, Modifiers, PointerButton, Rect};
use serde_json::{Value, json};

/// Left edge of the center: the lists end there in the default window.
const CENTER: f32 = 660.0;
/// A place in the center.
const EMPTY: egui::Pos2 = egui::pos2(900.0, 700.0);

/// Steps: one per change, and Beta, then Gamma after it.
const STEPS: &str = "## [ ]sa0001 Alpha\nAlpha.\n\n### 需要验证如下\n#### 重名 case {#c001}\n可用。\n\n\
    ## [ ]sb0002 Beta\nBeta.\n\n### 需要验证如下\n#### Beta case {#c002}\n可用。\n\n## [ ]sc0003 Gamma\nGamma.\n\n### 需要验证如下\n#### Gamma case {#c003}\n可用。\n\n## [ ]sd0004 Delta\nDelta.\n\n### 需要验证如下\n#### Delta case {#c004}\n可用。\n\n\
    ## [ ]se0005 Epsilon\nEpsilon.\n\n### 需要验证如下\n#### Epsilon case {#c005}\n可用。\n\n## [x]sf0006 Zeta\nZeta.\n\n\
    ## References\n[1] ovws#sb0002\n[2] ovws#sc0003（前置：[1]）\n";

/// The row title starting with `text` in the center. Example: "c1 Alpha" -> its rect.
fn title(h: &egui_kittest::Harness<'_, Gui>, text: &str) -> Option<Rect> {
    texts(h)
        .into_iter()
        .filter(|(found, rect)| found.starts_with(text) && rect.left() > CENTER)
        .map(|(_, rect)| rect)
        .next()
}

/// Open the page and check it from the first look to an answer.
///
/// Example: c1 (asked), c2 (its landing held), c3 (developing), c4 landed 5 h ago.
#[test]
fn nmk_overview_shows_the_past_what_waits_and_what_comes_next() {
    let sandbox = Sandbox::new("nmkoverview");
    offline_nmk_agents(&sandbox);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let ago = |minutes: u64| now - minutes * 60_000;
    let change = |step: &str, text: &str, since: u64| {
        json!({"ns": "main", "m": "m1", "node": format!("ovws#pa01/ta01/{step}"), "text": text,
               "at": ago(since), "branch": format!("nmk/main/{text}")})
    };
    let mut held = change("sd0004", "Delta", 60);
    held["blocks"] =
        json!([{"id": 7, "action": "land", "reason": "提交或还原 a.go", "since": ago(8)}]);
    let mut landed = change("sf0006", "Zeta", 400);
    landed["landed_at"] = json!(ago(300));
    let ledger = json!({
        "ns": {"search": {"label": "Search"}},
        "agents": {"m1": {"ns": "main", "role": "m", "label": "alpha"},
                   "c-search": {"ns": "search", "role": "main", "label": "Search"}},
        "doc_owner": {"ovws#pa01/ta01": "m1"},
        "changes": {"c1": change("sa0001", "Alpha", 70), "c2": held,
                    "c3": change("se0005", "Epsilon", 40), "c4": landed},
        "declarations": {"m1": {"k1": ["c1"], "k3": ["c3"]}},
        "questions": {"d1": {"ns": "main", "asker": {"role": "k", "m": "m1", "label": "k1"},
                             "kind": {"kind": "ask"}, "change": "c1", "text": "覆盖还是改名？",
                             "at": ago(12), "state": {"state": "pending"}}},
        "serials": {"m": 1, "change": 4, "question": 1}
    });
    let workspace = nmk_workspace(&sandbox, "ovws", STEPS, &ledger);
    lease_gate_hold(&workspace);
    let phase = |of: &str, since: u64, phase: Value, why: Value| {
        json!({"at": ago(since), "ev": "phase", "of": of, "phase": phase, "why": why}).to_string()
    };
    let none = Value::Null;
    let rows = [
        phase("c4", 400, json!("dev"), none.clone()),
        phase("c4", 300, none.clone(), none.clone()),
        phase("c1", 70, json!("dev"), none.clone()),
        phase("c1", 38, json!("verify"), none.clone()),
        phase("c1", 35, json!("dev"), json!({"case": "重名"})),
        phase(
            "c1",
            12,
            json!("you"),
            json!({"question": "覆盖还是改名？"}),
        ),
        // The gsdv before this one quit now.
        json!({"at": now, "ev": "close"}).to_string(),
    ];
    let dir = gsdv_core::nmk_worktree::workspace_dir(&workspace).unwrap();
    std::fs::write(dir.join("events.jsonl"), rows.join("\n") + "\n").unwrap();
    let mut gui = sandbox.launch();

    // 1. The page: nothing starts, nothing is written.
    wait_for(&mut gui, "the view", 60, |h| row_with(h, "Pending", "1"));
    nmk_menu(&mut gui, EMPTY, "Overview");
    let rows = wait_for(&mut gui, "the rows", 60, |h| {
        find(h, "2h")?;
        let names = ["c1 Alpha", "c2 Delta", "c3 Epsilon", "Beta", "Gamma"];
        let rows: Vec<Rect> = names.iter().filter_map(|name| title(h, name)).collect();
        (rows.len() == names.len()).then_some(rows)
    });
    assert!(
        rows.windows(2).all(|two| two[0].bottom() <= two[1].top()),
        "for you, stuck, in progress, next in order:\n{}",
        screen(&gui)
    );
    title(&gui, "Overview").expect("the page's title");
    let ask = title(&gui, "For you: 覆盖还是改名？").expect("what c1 wants");
    let stuck = title(&gui, "Stuck: 提交或还原 a.go").expect("what c2 wants");
    let after = title(&gui, "Waits for Beta").expect("what Gamma waits for");
    assert!((ask.center().y - rows[0].center().y).abs() < 2.0 && ask.left() > rows[0].right());
    assert!((stuck.center().y - rows[1].center().y).abs() < 2.0);
    assert!((after.center().y - rows[4].center().y).abs() < 2.0);
    title(&gui, "1/6").expect("finished of all steps");
    title(&gui, "1 finished earlier").expect("c4 ended before the window");
    assert!(title(&gui, "c4 Zeta").is_none());
    assert_eq!(nmk_events(&workspace, "start"), Vec::<Value>::new());
    let saved = read_nmk_ledger(&workspace);
    assert_eq!(saved["changes"]["c1"]["at"], ledger["changes"]["c1"]["at"]);
    assert!(saved["agents"]["c-main"]["told"].is_null());
    println!("PASS page: order, texts, counts; no process");

    // 2. The story, zoom and pan.
    click(&mut gui, rows[0].center());
    wait_for(&mut gui, "c1's story", 20, |h| {
        title(h, "c1 Alpha · m1 · 1h10m")?;
        title(
            h,
            "Develop 32m  →  Verify 3m failed: case \"重名\"  →  Develop 23m  →  For you 12m",
        )
    });
    let at = egui::pos2(rows[2].right() + 200.0, rows[2].center().y);
    for _ in 0..40 {
        if title(&gui, "c4 Zeta").is_some() {
            break;
        }
        wheel_with(&mut gui, at, 0.0, -30.0, Modifiers::COMMAND);
    }
    wait_for(&mut gui, "c4 in a wider window", 20, |h| {
        title(h, "c4 Zeta")
    });
    assert!(title(&gui, "2h").is_none());
    let drag = |gui: &mut egui_kittest::Harness<'static, Gui>, dx: f32| {
        gui.event(Event::PointerMoved(at));
        for (pressed, to) in [(true, at), (false, at + egui::vec2(dx, 0.0))] {
            gui.event(Event::PointerMoved(to));
            gui.step();
            gui.event(Event::PointerButton {
                pos: to,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            gui.step();
        }
    };
    drag(&mut gui, 160.0);
    let back = wait_for(&mut gui, "Back to now", 20, |h| title(h, "Back to now"));
    click(&mut gui, back.center());
    wait_for(&mut gui, "at now", 20, |h| {
        title(h, "Back to now").is_none().then_some(())
    });
    println!("PASS story, zoom, pan");

    // 3. The click on what c1 wants. The lease gate opens first: agents may start now.
    lease_gate_pass(&workspace);
    let ask = wait_for(&mut gui, "the question", 20, |h| title(h, "For you: 覆盖"));
    click(&mut gui, egui::pos2(ask.left() + 20.0, ask.center().y));
    wait_for(&mut gui, "the agent of d1", 60, |h| {
        nmk_events(&workspace, "pending")
            .iter()
            .any(|row| row["questions"] == serde_json::json!(["d1"]))
            .then_some(())?;
        // Nobody dispatched Alpha: the N of its task answers.
        find(h, "task · work")
    });
    println!("PASS For you: the click of the 待确认 list");

    // 4. Back on the page: its tab, then the other one.
    nmk_menu(&mut gui, EMPTY, "Overview");
    let tab = wait_for(&mut gui, "the page", 20, |h| {
        title(h, "c1 Alpha")?;
        title(h, "Search")
    });
    click(&mut gui, tab.center());
    wait_for(&mut gui, "Search is empty", 20, |h| {
        title(h, "Nothing to do yet")
    });
    println!("PASS tabs");
    close(gui);
}
