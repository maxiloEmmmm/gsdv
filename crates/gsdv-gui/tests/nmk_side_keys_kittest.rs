//! GUI E2E: the keyboard in the left part of the desktop NMK view, whose tabs lie side by side: Down
//! goes from the NS over the tab bar into the rows, Left and Right change the tab there; and the
//! short Chinese labels of the buttons stand without a space.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use egui::Key;
use serde_json::json;

/// Example: Down, Down, Right, Right -> 文档 shows; Down, Right -> its first row unfolds; Left, Left,
/// Left -> M shows.
#[test]
fn arrows_walk_the_tab_bar_and_the_rows() {
    let sandbox = Sandbox::new("nmksidekeys");
    offline_nmk_agents(&sandbox);
    let ledger = json!({"doc_active": {"keysws": true}, "doc_owner": {"keysws": "m1"},
        "agents": {"m1": {"ns": "main", "role": "m", "label": "alpha"}}, "serials": {"m": 1}});
    let steps = "## [ ]sa0001 Alpha\nAlpha.\n\n### 需要验证如下\n#### Alpha case\n可用。\n";
    nmk_workspace(&sandbox, "keysws", steps, &ledger);
    let mut store = sandbox.read_store();
    store["language"] = json!("chinese");
    sandbox.write_store(&store);
    let mut gui = sandbox.launch();
    let side = 0.0..660.0;
    wait_for(&mut gui, "tab N with its rows", 60, |h| {
        find_exact(h, "文档", side.clone())?;
        find_exact(h, "work", side.clone())
    });
    let press = |gui: &mut egui_kittest::Harness<'static, Gui>, keys: &[Key]| {
        for one in keys {
            key(gui, *one);
            settle(gui, 3);
        }
    };
    let m1 = |h: &egui_kittest::Harness<'_, Gui>| find(h, "m1 · alpha").map(|_| ());

    // The NS, the tab bar, then M and 文档.
    press(&mut gui, &[Key::ArrowDown, Key::ArrowDown]);
    assert!(m1(&gui).is_none(), "Down only goes to the bar");
    press(&mut gui, &[Key::ArrowRight]);
    wait_for(&mut gui, "tab M", 20, |h| m1(h));
    press(&mut gui, &[Key::ArrowRight]);
    let root = |h: &egui_kittest::Harness<'_, Gui>| {
        let mut rows = folded_rows(h).into_iter();
        rows.any(|(label, _)| label == "keysws").then_some(())
    };
    wait_for(&mut gui, "the folded tree of 文档", 20, |h| root(h));
    assert!(m1(&gui).is_none());
    // The last tab, 机器, stays.
    press(&mut gui, &[Key::ArrowRight, Key::ArrowRight]);
    wait_for(&mut gui, "tab 机器", 20, |h| {
        find(h, "这个工作区只在本机测试")
    });
    press(&mut gui, &[Key::ArrowLeft]);
    wait_for(&mut gui, "文档 again", 20, |h| root(h));

    // Into the rows: Right unfolds, Left folds, then goes back to the bar and changes the tab.
    press(&mut gui, &[Key::ArrowDown, Key::ArrowRight]);
    wait_for(&mut gui, "the first row unfolded", 20, |h| {
        root(h).is_none().then_some(())
    });
    press(&mut gui, &[Key::ArrowLeft]);
    wait_for(&mut gui, "folded again", 20, |h| root(h));
    press(&mut gui, &[Key::ArrowLeft, Key::ArrowLeft]);
    wait_for(&mut gui, "tab M again", 20, |h| m1(h));
    println!("PASS keys: over the tab bar with Left and Right, into the rows with Down");

    // The buttons over the outline of the other view.
    press(&mut gui, &[Key::F1]);
    wait_for(&mut gui, "the outline's buttons", 30, |h| {
        find_exact(h, "大纲", 0.0..WINDOW.x)
    });
    assert!(find(&gui, "大 纲").is_none());
    println!("PASS labels: two Chinese characters without a space");
    close(gui);
}
