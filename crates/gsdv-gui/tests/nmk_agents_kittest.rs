//! GUI E2E: the role settings dialog, an agent's row menu and the pause by hand in the desktop
//! NMK view. Behaviour is asserted on the store, the ledger, the journal and the fake agents'
//! launch arguments; the painted text proves the dialogs and rows render:
//!   1. n1's recorded session was made on another Codex provider: it opens in a new one whose first
//!      prompt sends it to `history`, and the recorded one stays in the ledger until that registers;
//!   2. the settings dialog shows what each role inherits; a changed model of the global M asks
//!      once and names the running M of both workspaces; cancel saves nothing;
//!   3. confirmed, both start again in their sessions with the model; the same settings saved
//!      again ask nothing and restart nothing;
//!   4. n1's row menu: New session asks, then the recorded session is forgotten;
//!   5. m1's reported states (OSC 7501: working, waiting for the user, failed) become its activity;
//!      m1, which never registered its session, says so in the words of `status`; its row menu:
//!      Stop asks, the ledger marks it, its row says Stopped;
//!   6. Pause workspace asks, the ledger has the user's pause, the banner says what it stops.
//!
//! Agents are the offline v2 provider.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Pos2, Rect};
use serde_json::{Value, json};
use std::path::Path;

/// n1's recorded Codex session, made on provider "acme".
const N1_SESSION: &str = "11111111-1111-4111-a111-111111111111";
/// m1's recorded Codex session.
const M1_SESSION: &str = "22222222-2222-4222-a222-222222222222";
/// The recorded Codex session of m2, the M of the other workspace.
const M2_SESSION: &str = "33333333-3333-4333-a333-333333333333";
/// A place in the center of the view.
const CENTER: Pos2 = Pos2::new(1100.0, 500.0);
/// The whole window width.
const WINDOW: std::ops::Range<f32> = 0.0..1560.0;

/// Settings, restart, new session, stop and pause through the real clicks.
///
/// Example: M's model "gpt-kit" saved -> m1 starts again with `--model gpt-kit`.
#[test]
fn nmk_role_settings_and_agent_actions() {
    let sandbox = Sandbox::new("nmkagents");
    let peers = offline_nmk_agents(&sandbox);
    let ledger = json!({
        "agents": {
            "n1": {"ns": "main", "role": "n", "label": "ui",
                   "sessions": {"codex": N1_SESSION}, "session_providers": {"codex": "acme"}},
            "m1": {"ns": "main", "role": "m", "label": "alpha",
                   "sessions": {"codex": M1_SESSION}, "session_providers": {"codex": ""}}
        },
        "changes": {"c3": {"ns": "main", "m": "m1", "node": "shop#p1/t1/s1",
                           "text": "s1", "at": 1, "branch": "nmk/main/c3"}},
        "serials": {"n": 1, "m": 1, "change": 3}
    });
    let other = json!({
        "agents": {"m2": {"ns": "main", "role": "m", "label": "beta",
                          "sessions": {"codex": M2_SESSION}, "session_providers": {"codex": ""}}},
        "changes": {"c1": {"ns": "main", "m": "m2", "node": "shop#p1/t1/s1",
                           "text": "s1", "at": 1, "branch": "nmk/main/c1"}},
        "serials": {"m": 2, "change": 1}
    });
    let steps = "## [ ]sa0001 Alpha\nAlpha.\n\n### 需要验证如下\n#### Alpha case {#c001}\n可用。\n";
    let second = nmk_workspace(&sandbox, "otherws", steps, &other);
    let workspace = nmk_workspace(&sandbox, "agentsws", steps, &ledger);
    let mut store = sandbox.read_store();
    let row = json!({"path": second, "agent_kind": "codex", "nmk_settings": {"mode": "nmk"}});
    store["workspaces"].as_array_mut().unwrap().push(row);
    sandbox.write_store(&store);
    // The fake agents' hooks go nowhere here, so the running m1 never registers: 没连上.
    // SAFETY: one test per file; nothing else reads the environment yet.
    unsafe { std::env::set_var("GSDV_NMK_CONNECT_TIMEOUT_SECS", "1") };
    let mut gui = sandbox.launch_wgpu_system_fonts();
    let starts = |id: &str| -> Vec<Value> {
        let at = if id == "m2" { &second } else { &workspace };
        nmk_events(at, "start")
            .into_iter()
            .filter(|row| row["agent"] == id)
            .collect()
    };

    // 1. Both M have work and come back by themselves; n1 leaves its session on "acme".
    for (id, session) in [("m1", M1_SESSION), ("m2", M2_SESSION)] {
        wait_for(&mut gui, "the M back in its session", 60, |_| {
            let rows = starts(id);
            (rows.len() == 1 && rows[0]["session"] == session).then_some(())
        });
    }
    let n1 = wait_for(&mut gui, "n1's row", 30, |h| find(h, "n1 · ui"));
    click(&mut gui, n1.center());
    let args = wait_for(&mut gui, "n1's launch", 60, |_| argv(&peers, "n1"));
    // Its first prompt, after the line with its role file, names the file with what it is told.
    let file = args.split("Read this first: ").nth(2);
    let file = file
        .and_then(|rest| rest.split('"').next())
        .expect("the file");
    let told = std::fs::read_to_string(file).expect("what n1 is told");
    assert!(
        told.contains("nmk history`") && !args.contains(N1_SESSION),
        "{args}\n{told}"
    );
    let row = starts("n1").pop().expect("journal start n1");
    assert!(row["session"].is_null());
    assert_eq!(row["handover"], "acme → 默认");
    let saved = &read_nmk_ledger(&workspace)["agents"]["n1"];
    assert_eq!(saved["sessions"]["codex"], N1_SESSION, "{saved}");
    println!("PASS n1: another provider, a new session told where to read the old one");

    // 2. The dialog: what is inherited, then the global M's model.
    let open_settings = |gui: &mut egui_kittest::Harness<'static, Gui>| {
        nmk_menu(gui, CENTER, "Role settings");
        wait_for(gui, "the settings dialog", 20, |h| {
            find_exact(h, "Global defaults", WINDOW)?;
            find(
                h,
                "Saving restarts the running agents it concerns, after asking",
            )?;
            (rows_of(h, "Inherit (xhigh)").len() == 2).then_some(())
        });
        click_text(gui, "Global defaults");
        settle(gui, 2);
    };
    let save_model = |gui: &mut egui_kittest::Harness<'static, Gui>| {
        open_settings(gui);
        // One row per role, Codex first: Main dialogue / N, then M.
        let model = rows_of(gui, "gpt-6.2-astra")[1];
        click(gui, model.center());
        settle(gui, 2);
        type_text(gui, "gpt-kit");
        settle(gui, 2);
        click_text(gui, "Save");
        wait_for(gui, "the question names both M", 20, |h| {
            find(h, "Save and restart m1, m2 (otherws) now?")
        });
    };
    save_model(&mut gui);
    shot(&mut gui, "nmk_agents_question");
    click_text(&mut gui, "Cancel");
    settle(&mut gui, 20);
    let global = |sandbox: &Sandbox| {
        sandbox.read_store()["nmk_defaults"]["m"]["codex"]["model"]
            .as_str()
            .map(str::to_owned)
    };
    assert_eq!(global(&sandbox), None, "cancel saves nothing");
    assert_eq!((starts("m1").len(), starts("m2").len()), (1, 1));
    println!("PASS settings: rendered; the question names who restarts; cancel saves nothing");

    // 3. Confirmed: saved, both restart in their sessions; then no difference, no question.
    save_model(&mut gui);
    confirm(&mut gui);
    wait_for(&mut gui, "the global model in the store", 30, |_| {
        (global(&sandbox).as_deref() == Some("gpt-kit")).then_some(())
    });
    for (id, session) in [("m1", M1_SESSION), ("m2", M2_SESSION)] {
        wait_for(&mut gui, "the new launch has the model", 60, |_| {
            let args = argv(&peers, id)?;
            (starts(id).len() == 2 && args.contains("gpt-kit") && args.contains(session))
                .then_some(())
        });
    }
    assert_eq!(starts("n1").len(), 1, "n1 is not concerned");
    open_settings(&mut gui);
    shot(&mut gui, "nmk_agents_settings");
    click_text(&mut gui, "Save");
    wait_for(&mut gui, "the dialog closed", 20, |h| {
        find_exact(h, "Global defaults", WINDOW)
            .is_none()
            .then_some(())
    });
    settle(&mut gui, 20);
    assert!(find(&gui, "Save and restart").is_none());
    assert_eq!((starts("m1").len(), starts("m2").len()), (2, 2));
    println!("PASS save: both M restarted with the model; saved again, nothing asked");

    // The NS takes an M model of its own; 「Save to all NS」 on the global set takes it back.
    let own = |sandbox: &Sandbox| {
        let store = sandbox.read_store();
        let row = store["workspaces"].as_array().and_then(|rows| {
            let path = workspace.to_str();
            rows.iter().find(|row| row["path"].as_str() == path)
        });
        row.map(|row| row["nmk_settings"]["ns"]["main"]["m"]["codex"]["model"].clone())
    };
    nmk_menu(&mut gui, CENTER, "Role settings");
    let model = wait_for(&mut gui, "what M inherits", 20, |h| {
        rows_of(h, "gpt-kit").first().copied()
    });
    assert!(
        find(&gui, "Save to all NS").is_none(),
        "only on the global set"
    );
    click(&mut gui, model.center());
    settle(&mut gui, 2);
    type_text(&mut gui, "gpt-own");
    settle(&mut gui, 2);
    click_text(&mut gui, "Save");
    wait_for(&mut gui, "the question", 20, |h| {
        find(h, "Save and restart m1 now?")
    });
    confirm(&mut gui);
    let launched = |gui: &mut egui_kittest::Harness<'static, Gui>, count: usize, model: &str| {
        wait_for(gui, "m1 runs with the model", 60, |_| {
            let args = argv(&peers, "m1")?;
            (starts("m1").len() == count && args.contains(model)).then_some(())
        });
    };
    launched(&mut gui, 3, "gpt-own");
    wait_for(&mut gui, "the NS keeps a model of its own", 20, |_| {
        (own(&sandbox)? == json!("gpt-own")).then_some(())
    });
    open_settings(&mut gui);
    shot(&mut gui, "nmk_agents_settings_all");
    click_text(&mut gui, "Save to all NS");
    wait_for(&mut gui, "the question", 20, |h| {
        find(h, "Save and restart m1 now?")
    });
    confirm(&mut gui);
    launched(&mut gui, 4, "gpt-kit");
    wait_for(&mut gui, "the NS has no model of its own", 20, |_| {
        (own(&sandbox)?.is_null() && global(&sandbox).as_deref() == Some("gpt-kit")).then_some(())
    });
    println!("PASS save to all NS: the NS follows the global set again");

    // 4. n1's row menu: New session.
    menu(&mut gui, "n1 · ui", "New session…");
    wait_for(&mut gui, "the question", 20, |h| {
        find(h, "Start n1 over in a new session?")
    });
    confirm(&mut gui);
    wait_for(
        &mut gui,
        "n1's session forgotten and a new start",
        60,
        |_| {
            let sessions = read_nmk_ledger(&workspace)["agents"]["n1"]["sessions"].clone();
            let rows = starts("n1");
            (sessions.is_null() && rows.len() == 2 && rows[1]["handover"].is_null()).then_some(())
        },
    );
    println!("PASS new session: the recorded one is forgotten");

    // 5. m1's row menu: Stop.
    let tab = find_exact(&gui, "M", WINDOW).expect("tab M");
    click(&mut gui, tab.center());
    wait_for(&mut gui, "m1's row", 20, |h| {
        row_with(h, "m1 · alpha", "Running")
    });
    wait_for(&mut gui, "m1 marked not connected", 30, |h| {
        find(h, "没连上")?;
        find(h, "打开 m1 的终端处理")
    });
    shot(&mut gui, "nmk_agents_marks");
    let edges = |ev: &str| {
        let rows = nmk_events(&workspace, ev);
        rows.iter().filter(|row| row["agent"] == "m1").count()
    };
    let before = (edges("busy"), edges("idle"));
    for state in ["working", "blocked:kind=permission", "error", "idle"] {
        report(&peers, "m1", &format!("state={state}:app=codex"));
        settle(&mut gui, 10);
        shot(
            &mut gui,
            &format!("nmk_agents_m1_{}", state.split(':').next().unwrap()),
        );
    }
    // Working and waiting are one turn; the failure ended it.
    assert_eq!((edges("busy"), edges("idle")), (before.0 + 1, before.1 + 1));
    menu(&mut gui, "m1 · alpha", "Stop");
    wait_for(&mut gui, "the question", 20, |h| find(h, "Stop m1?"));
    confirm(&mut gui);
    wait_for(&mut gui, "m1 stopped in the ledger and its row", 30, |h| {
        row_with(h, "m1 · alpha", "Stopped")?;
        (read_nmk_ledger(&workspace)["agents"]["m1"]["stopped_by_main"] == true).then_some(())
    });
    println!("PASS stop: asked, marked, shown");

    // 6. The pause by hand.
    nmk_menu(&mut gui, CENTER, "Pause workspace");
    wait_for(&mut gui, "the question", 20, |h| {
        find(h, "Pause this workspace?")
    });
    confirm(&mut gui);
    wait_for(&mut gui, "the user's pause", 30, |h| {
        find(h, "NMK paused by you")?;
        find(h, "Landing and --cmd runs wait")?;
        (read_nmk_ledger(&workspace)["environment_pause"]["reported_by"] == "user").then_some(())
    });
    assert_eq!(nmk_events(&workspace, "halt").len(), 1);
    shot(&mut gui, "nmk_agents_paused");
    println!("PASS pause: ledger, journal, banner");
    close(gui);
}

/// Every visible row whose text is exactly `text`, top to bottom. Example: "gpt-6.2-astra" in
/// the settings -> one rect per role that inherits it.
fn rows_of(harness: &egui_kittest::Harness<'_, Gui>, text: &str) -> Vec<Rect> {
    let mut rows: Vec<Rect> = texts(harness)
        .into_iter()
        .filter(|(shown, _)| shown.trim() == text)
        .map(|(_, rect)| rect)
        .collect();
    rows.sort_by(|a, b| a.center().y.total_cmp(&b.center().y));
    rows
}

/// Click the first row that reads exactly `text`. Example: "Save".
fn click_text(harness: &mut egui_kittest::Harness<'static, Gui>, text: &str) {
    let rect = wait_for(harness, text, 20, |h| find_exact(h, text, WINDOW));
    click(harness, rect.center());
    settle(harness, 2);
}

/// Answer the open question with its Confirm button (the lowest text "Confirm").
fn confirm(harness: &mut egui_kittest::Harness<'static, Gui>) {
    let at: Pos2 = rows_of(harness, "Confirm")
        .last()
        .expect("Confirm")
        .center();
    click(harness, at);
    settle(harness, 2);
}

/// Right click the row starting with `row` and pick `entry` of its menu. Example: ("m1 ·
/// alpha", "Stop").
fn menu(harness: &mut egui_kittest::Harness<'static, Gui>, row: &str, entry: &str) {
    let rect = wait_for(harness, row, 20, |h| find(h, row));
    nmk_menu(harness, rect.center(), entry);
}

/// Make fake agent `id` print one OSC 7501 report and wait until it did.
/// Example: (peers, "m1", "state=error:app=codex").
fn report(peers: &Path, id: &str, body: &str) {
    let (facts, _) = facts(peers, id).expect("the agent's launch facts");
    let done = facts.with_extension("status-done");
    let _ = std::fs::remove_file(&done);
    let fresh = facts.with_extension("status.new");
    std::fs::write(&fresh, json!([body]).to_string()).unwrap();
    std::fs::rename(&fresh, facts.with_extension("status")).unwrap();
    for _ in 0..200 {
        if done.exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("{id} printed nothing");
}

/// The launch facts file of fake agent `id` and what it holds, e.g. (<peers>/3f9c….json,
/// {"GSDV_AGENT_ID": "m1", …}).
fn facts(peers: &Path, id: &str) -> Option<(std::path::PathBuf, Value)> {
    std::fs::read_dir(peers).ok()?.flatten().find_map(|entry| {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            return None;
        }
        let facts: Value = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
        (facts["GSDV_AGENT_ID"] == id).then_some((path, facts))
    })
}

/// The last launch arguments of fake agent `id` as JSON text, e.g. "[\"--no-daemon\", …]".
fn argv(peers: &Path, id: &str) -> Option<String> {
    let (_, facts) = facts(peers, id)?;
    Some(facts["argv"].as_str().unwrap_or_default().to_owned())
}
