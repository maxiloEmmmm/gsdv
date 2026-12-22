//! GUI E2E: the role settings dialog, an agent's row menu and the pause by hand in the desktop
//! NMK view. Behaviour is asserted on the store, the ledger, the journal and the fake agents'
//! launch arguments; the painted text proves the dialogs and rows render:
//!   1. n1 opens in its recorded session on the session's own provider and a toast says so;
//!   2. the settings dialog shows what each role inherits; M's model is saved, the running m1
//!      keeps running and is listed with its restart;
//!   3. that Restart asks (c3 is open), then m1 starts again in the same session with the model;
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
use egui::{PointerButton, Pos2, Rect};
use serde_json::{Value, json};
use std::path::Path;

/// n1's recorded Codex session, made on provider "frank".
const N1_SESSION: &str = "11111111-1111-4111-a111-111111111111";
/// m1's recorded Codex session.
const M1_SESSION: &str = "22222222-2222-4222-a222-222222222222";
/// The whole window width.
const WINDOW: std::ops::Range<f32> = 0.0..1560.0;

/// Settings, restart, new session, stop and pause through the real clicks.
///
/// Example: M's model "gpt-kit" saved -> m1's next launch has `--model gpt-kit`.
#[test]
fn nmk_role_settings_and_agent_actions() {
    let sandbox = Sandbox::new("nmkagents");
    let peers = offline_nmk_agents(&sandbox);
    let ledger = json!({
        "agents": {
            "n1": {"ns": "main", "role": "n", "label": "ui",
                   "sessions": {"codex": N1_SESSION}, "session_providers": {"codex": "frank"}},
            "m1": {"ns": "main", "role": "m", "label": "alpha",
                   "sessions": {"codex": M1_SESSION}, "session_providers": {"codex": ""}}
        },
        "changes": {"c3": {"ns": "main", "m": "m1", "node": "shop#p1/t1/s1",
                           "text": "s1", "at": 1, "branch": "nmk/main/c3"}},
        "serials": {"n": 1, "m": 1, "change": 3}
    });
    let workspace = nmk_workspace(
        &sandbox,
        "agentsws",
        "## [ ]sa0001 Alpha\nAlpha.\n",
        &ledger,
    );
    // The fake agents' hooks go nowhere here, so the running m1 never registers: 没连上.
    // SAFETY: one test per file; nothing else reads the environment yet.
    unsafe { std::env::set_var("GSDV_NMK_CONNECT_TIMEOUT_SECS", "1") };
    let mut gui = sandbox.launch_wgpu_system_fonts();
    let starts = |id: &str| -> Vec<Value> {
        nmk_events(&workspace, "start")
            .into_iter()
            .filter(|row| row["agent"] == id)
            .collect()
    };

    // 1. m1 has work and comes back by itself; n1 opens on its session's provider.
    wait_for(&mut gui, "m1 back in its session", 60, |_| {
        let rows = starts("m1");
        (rows.len() == 1 && rows[0]["session"] == M1_SESSION).then_some(())
    });
    let n1 = wait_for(&mut gui, "n1's row", 30, |h| find(h, "n1 · ui  >_"));
    click(&mut gui, n1.center());
    wait_for(&mut gui, "the provider toast", 30, |h| {
        find(h, "n1 resumes its codex session on provider frank")
    });
    let row = starts("n1").pop().expect("journal start n1");
    assert_eq!(row["session"], N1_SESSION);
    assert_eq!(row["model_provider"], "frank");
    println!("PASS n1: its session's own provider, and a toast");

    // 2. The dialog: what is inherited, then M's model.
    click_text(&mut gui, "Role settings");
    wait_for(&mut gui, "the settings dialog", 20, |h| {
        find_exact(h, "This workspace", WINDOW)?;
        find_exact(h, "Global defaults", WINDOW)?;
        find_exact(h, "Shared Codex provider", WINDOW)?;
        find(h, "Applies at each agent's next start")?;
        (rows_of(h, "Inherit (xhigh)").len() >= 3).then_some(())
    });
    shot(&mut gui, "settings");
    // The role rows come first: Main dialogue, N, M.
    let model = rows_of(&gui, "gpt-6.2-astra")[2];
    click(&mut gui, model.center());
    settle(&mut gui, 2);
    type_text(&mut gui, "gpt-kit");
    settle(&mut gui, 2);
    click_text(&mut gui, "Save");
    wait_for(&mut gui, "M's model in the store", 30, |_| {
        let store = sandbox.read_store();
        let roles = &store["workspaces"][0]["nmk_settings"]["models"]["roles"];
        (roles[2]["codex"]["model"] == "gpt-kit").then_some(())
    });
    let due = wait_for(&mut gui, "m1 listed with its restart", 20, |h| {
        find(h, "m1: Restart to apply the settings")
    });
    assert_eq!(starts("m1").len(), 1, "saving restarts nothing");
    shot(&mut gui, "due");
    println!("PASS settings: rendered, saved, the running m1 only marked");

    // 3. Restart from the dialog: asks, then the same session with the new model.
    let restart = *rows_of(&gui, "Restart")
        .iter()
        .find(|rect| (rect.center().y - due.center().y).abs() < 20.0)
        .expect("m1's Restart button");
    click(&mut gui, restart.center());
    wait_for(&mut gui, "the question names c3", 20, |h| {
        find(h, "Restart m1?")?;
        find(h, "c3")
    });
    shot(&mut gui, "confirm");
    confirm(&mut gui);
    wait_for(&mut gui, "m1 started again", 60, |_| {
        let rows = starts("m1");
        (rows.len() == 2 && rows[1]["session"] == M1_SESSION).then_some(())
    });
    wait_for(&mut gui, "the new launch has the model", 30, |_| {
        let args = argv(&peers, "m1")?;
        (args.contains("gpt-kit") && args.contains(M1_SESSION)).then_some(())
    });
    println!("PASS restart: same session, the saved model");

    // 4. n1's row menu: New session.
    menu(&mut gui, "n1 · ui  >_", "New session…");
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
            (sessions.is_null() && rows.len() == 2 && rows[1]["session"].is_null()).then_some(())
        },
    );
    println!("PASS new session: the recorded one is forgotten");

    // 5. m1's row menu: Stop.
    let tab = find_exact(&gui, "M", WINDOW).expect("tab M");
    click(&mut gui, tab.center());
    wait_for(&mut gui, "m1's row", 20, |h| {
        find(h, "m1 · alpha  >_ Running")
    });
    wait_for(&mut gui, "m1 marked not connected", 30, |h| {
        find(h, "没连上")?;
        find(h, "打开 m1 的终端处理")
    });
    shot(&mut gui, "marks");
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
            &format!("m1_{}", state.split(':').next().unwrap()),
        );
    }
    // Working and waiting are one turn; the failure ended it.
    assert_eq!((edges("busy"), edges("idle")), (before.0 + 1, before.1 + 1));
    menu(&mut gui, "m1 · alpha  >_", "Stop");
    wait_for(&mut gui, "the question", 20, |h| find(h, "Stop m1?"));
    confirm(&mut gui);
    wait_for(&mut gui, "m1 stopped in the ledger and its row", 30, |h| {
        find(h, "m1 · alpha  >_ Stopped")?;
        (read_nmk_ledger(&workspace)["agents"]["m1"]["stopped_by_main"] == true).then_some(())
    });
    println!("PASS stop: asked, marked, shown");

    // 6. The pause by hand.
    click_text(&mut gui, "Pause workspace");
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
    shot(&mut gui, "paused");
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
    click_with(harness, rect.center(), PointerButton::Secondary);
    let item = wait_for(harness, entry, 20, |h| {
        rows_of(h, entry).into_iter().min_by(|a, b| {
            let far = |r: &Rect| r.center().distance(rect.center());
            far(a).total_cmp(&far(b))
        })
    });
    click(harness, item.center());
    settle(harness, 2);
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

/// Save the frame as `<GSDV_KITTEST_SHOTS>/<name>.png` for a person to look at; without that
/// variable nothing happens.
fn shot(harness: &mut egui_kittest::Harness<'static, Gui>, name: &str) {
    if let Some(dir) = std::env::var_os("GSDV_KITTEST_SHOTS") {
        let image = harness.render().expect("render");
        image
            .save(Path::new(&dir).join(format!("nmk_agents_{name}.png")))
            .expect("save the frame");
    }
}
