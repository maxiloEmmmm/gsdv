//! GUI E2E: who waits for a test machine in the tab 机器 of the desktop NMK view (docs/nmk-workflow.md
//! 「测试机排队」): the jobs with what they are for and why they wait, a borrowed machine whose time is
//! over, and a stopped queue. Agents are the offline v2 provider.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;

/// Example: lab1 borrowed by k1 until long ago, still in use -> marked; k2's tests wait for it below.
#[test]
fn the_queue_for_the_machines_shows() {
    let sandbox = Sandbox::new("nmkmachinequeue");
    offline_nmk_agents(&sandbox);
    let steps = "## [ ]sa0001 Alpha\nAlpha.\n\n## [ ]sb0002 Beta\nBeta.\n";
    let whole = json!({"*": "exclusive"});
    let change = |step: &str, title: &str| {
        json!({"ns": "main", "m": "m1", "node": format!("labws#pa01/ta01/{step}"), "text": title, "at": 1,
            "branch": format!("nmk/main/{step}")})
    };
    let tests = |names: &[&str]| json!({"tests": {"repo": "", "commit": "3f2a9c1", "tree": "4be1", "tests": names, "out": ""}});
    let ledger = json!({
        "serials": {"m": 1, "change": 2, "job": 4},
        "agents": {"m1": {"ns": "main", "role": "m", "label": "alpha", "stopped_by_main": true}},
        "changes": {"c1": change("sa0001", "Alpha"), "c2": change("sb0002", "Beta")},
        "queue": [
            {"id": "t1", "change": "c1", "k": "k1", "at": 1_577_836_800_000_u64, "places": ["lab1"], "claims": whole,
             "work": {"borrow": {"minutes": 30, "why": "logs", "told": "over"}},
             "state": {"held": {"place": "lab1", "since": 1_577_836_800_000_u64, "until": 1_577_838_600_000_u64}}},
            {"id": "t2", "change": "c2", "k": "k2", "at": 1_577_836_800_000_u64, "places": ["lab1"], "claims": whole,
             "work": tests(&["upload", "restart"])},
            {"id": "t3", "change": "c1", "k": "k1", "at": 1_577_836_800_000_u64, "places": ["lab1"], "claims": whole,
             "work": tests(&["login"])},
            {"id": "t4", "change": "c1", "k": "k1", "at": 1_577_836_800_000_u64, "places": ["lab1"], "claims": whole,
             "work": tests(&["logout"])}
        ]
    });
    let workspace = nmk_workspace(&sandbox, "labws", steps, &ledger);
    let own = "## gsdv\n\n测试机租约：工作区 Makefile（自带）\n反复验证：gsdv（项目 tests/e2e/ 里的脚本，或一条命令）\n";
    std::fs::write(workspace.join("AGENTS.md"), own).unwrap();
    let make = "lease-acquire lease-release lease-take:\n\t@true\nlease-list:\n\t@cat list.json\n";
    std::fs::write(workspace.join("Makefile"), make).unwrap();
    let list = json!({"machines": [{"name": "lab1", "leases": [{"info": {"holder": "labws/gsdv/t1", "purpose": "c1 k1：logs"},
        "since": "2020-01-01T00:00:00Z", "claims": whole}]}]});
    std::fs::write(workspace.join("list.json"), list.to_string()).unwrap();
    // Something of k1's runs there, as `gsdv verify run` says it: so the machine is not taken back.
    let nmk = gsdv_core::nmk_ledger::store::path(&workspace).unwrap();
    let scene = nmk.parent().unwrap().join("queue/t1");
    std::fs::create_dir_all(&scene).unwrap();
    let busy = std::fs::File::create(scene.join("busy")).unwrap();
    busy.lock_shared().unwrap();

    let mut gui = sandbox.launch();
    let tab = wait_for(&mut gui, "the tab", 60, |h| {
        find_exact(h, "Machines", 0.0..660.0)
    });
    click(&mut gui, tab.center());
    wait_for(&mut gui, "who has lab1 and who waits", 20, |h| {
        find_exact(h, "t1", 0.0..660.0)?;
        find(h, "c1 k1：logs · 借到 ")?;
        find(h, "Queue (2)")?;
        row_with(h, "t2", "c2 k2：upload、restart")?;
        find(h, "等 lab1：t1 占着")?;
        // Those that will run together are one row.
        row_with(h, "t3、t4", "c1 k1：login、logout")
    });
    shot(&mut gui, "nmk_machine_queue");
    println!("PASS machine queue: a borrowed machine, and who waits for it and why");
    drop(busy);
    wait_for(&mut gui, "the machine is taken back", 30, |_| {
        let ledger = read_nmk_ledger(&workspace);
        ledger["queue"]
            .as_array()
            .is_none_or(|queue| queue.iter().all(|job| job["id"] != "t1"))
            .then_some(())
    });
    println!("PASS machine queue: once nothing runs there it goes back");
    close(gui);
}
