//! GUI E2E: the tab 机器 of the desktop NMK view (docs/nmk-v2.md §7): the workspace's own `make
//! lease-list` runs about each second while the tab shows and not at all before and after; who holds
//! what, opened machines, and a command that fails. Agents are the offline v2 provider.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use egui_kittest::Harness;
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};

/// How often the fake `lease-list` ran. Example: three lines in `runs` -> 3.
fn runs(workspace: &Path) -> usize {
    let text = std::fs::read_to_string(workspace.join("runs")).unwrap_or_default();
    text.lines().count()
}

/// Keep the app running for `time` and say how often `lease-list` started in it.
/// Example: 3 s on the tab -> 3.
fn runs_in(gui: &mut Harness<'static, Gui>, workspace: &Path, time: Duration) -> usize {
    let (before, start) = (runs(workspace), Instant::now());
    while start.elapsed() < time {
        gui.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    runs(workspace) - before
}

/// Example: the tab opens -> lab1 free, lab2 with m1/k1; k1 lets go -> both free within a second.
#[test]
fn machines_show_and_are_read_only_while_the_tab_shows() {
    let sandbox = Sandbox::new("nmkmachines");
    offline_nmk_agents(&sandbox);
    let steps = "## [ ]sa0001 Alpha\nAlpha.\n\n### 需要验证如下\n#### Alpha case\n可用。\n";
    let workspace = nmk_workspace(&sandbox, "labws", steps, &json!({}));
    let own = "## gsdv\n\n测试机租约：工作区 Makefile（自带）\n反复验证：gsdv（项目 tests/e2e/ 里的脚本，或一条命令）\n";
    std::fs::write(workspace.join("AGENTS.md"), own).unwrap();
    std::fs::write(
        workspace.join("Makefile"),
        "lease-acquire lease-release lease-take:\n\t@true\nlease-list:\n\t@echo x >> runs\n\t@cat list.json\n",
    )
    .unwrap();
    let since = "2020-01-01T00:00:00Z";
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
    let ago = format!("{} d ago", (now - 1_577_836_800) / 86_400);
    let machine = |name: &str, leases: serde_json::Value| {
        json!({"name": name, "address": "10.0.0.5", "description": "Linux box",
            "disabled": false, "leases": leases})
    };
    let list = |held: bool| {
        let k1 = json!([{"holder": "labws/m1/k1", "info": {"purpose": "try the upload"},
            "resources": {"svc-a": {"mode": "exclusive", "since": since},
                "svc-b": {"mode": "shared", "since": since}}}]);
        let whole = json!([{"holder": "other/m2/k9", "info": {"purpose": "load test"},
            "resources": {"*": {"mode": "exclusive", "since": since}}}]);
        let lab2 = if held { k1 } else { json!([]) };
        let list = json!({"machines": [machine("lab1", json!([])), machine("lab2", lab2),
            machine("lab3", whole)]});
        // (A reader never sees half of it.)
        let next = workspace.join("next.json");
        std::fs::write(&next, list.to_string()).unwrap();
        std::fs::rename(&next, workspace.join("list.json")).unwrap();
    };
    list(true);
    let mut gui = sandbox.launch();
    let side = 0.0..660.0;
    let tab = |gui: &mut Harness<'static, Gui>, name: &str| {
        let at = wait_for(gui, name, 60, |h| find_exact(h, name, side.clone()));
        click(gui, at.center());
    };
    tab(&mut gui, "Documents");
    settle(&mut gui, 20);
    shot(&mut gui, "nmk_documents");
    assert_eq!(runs(&workspace), 0, "read although nobody looks");

    tab(&mut gui, "Machines");
    wait_for(&mut gui, "the machines", 20, |h| {
        row_with(h, "lab1", "Free")?;
        row_with(h, "lab2", "Partly in use")?;
        row_with(h, "lab3", "Whole machine in use")?;
        row_with(h, "m1 / k1", "try the upload")?;
        row_with(h, "m1 / k1", &ago)?;
        row_with(h, "other / m2 / k9", "load test")
    });
    assert!(find(&gui, "10.0.0.5").is_none(), "closed at first");
    let seen = runs_in(&mut gui, &workspace, Duration::from_secs(4));
    assert!((3..=5).contains(&seen), "{seen} looks in 4 s");
    println!("PASS machines: states and holders, read about each second");

    let lab2 = find_exact(&gui, "lab2", side.clone()).unwrap();
    click(&mut gui, lab2.center());
    wait_for(&mut gui, "lab2 opened", 20, |h| {
        find(h, "10.0.0.5 · Linux box")?;
        find(h, "Exclusive: svc-a")?;
        find(h, "Shared: svc-b")
    });
    shot(&mut gui, "nmk_machines");
    list(false);
    wait_for(&mut gui, "lab2 free", 5, |h| row_with(h, "lab2", "Free"));
    assert!(find(&gui, "k1").is_none());
    println!("PASS machines: an opened one says what is held; what is let go of leaves");

    std::fs::remove_file(workspace.join("list.json")).unwrap();
    wait_for(&mut gui, "the reason", 10, |h| {
        find(h, "make lease-list: cat: list.json")
    });
    list(false);
    wait_for(&mut gui, "the machines again", 10, |h| {
        row_with(h, "lab2", "Free")
    });

    tab(&mut gui, "N");
    runs_in(&mut gui, &workspace, Duration::from_millis(1500));
    shot(&mut gui, "nmk_n");
    let after = runs_in(&mut gui, &workspace, Duration::from_secs(3));
    assert_eq!(after, 0, "read after the tab was left");
    println!("PASS machines: not read before the tab shows nor after it is left");
    close(gui);
}
