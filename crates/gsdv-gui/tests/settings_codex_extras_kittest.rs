//! GUI E2E: Settings shows what Codex brings along as its own config.toml has it, and a click there changes
//! that file: one box, then everything but images.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;

/// Example: plugins clicked -> `plugins = false`; "imagegen only" -> three skills off as well.
#[test]
fn codex_extras_are_switched_in_its_own_config() {
    let sandbox = Sandbox::new("codexextras");
    sandbox.stub("codex", "#!/bin/sh\nexec cat\n");
    let workspace = sandbox.dir("ws");
    let home = std::path::PathBuf::from(std::env::var_os("HOME").expect("the sandbox sets it"));
    let config = home.join(".codex/config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(&config, "# mine\n[features]\nhooks = true # keep\n").unwrap();
    sandbox.write_store(&json!({
        "active": 0, "language": "english", "rail_collapsed": false,
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex"}],
    }));
    let mut gui = sandbox.launch();
    let settings = wait_for(&mut gui, "Settings in the rail", 30, |h| {
        find_exact(h, "Settings", 0.0..400.0)
    });
    click(&mut gui, settings.center());
    let page = wait_for(&mut gui, "the page's tab", 30, |h| {
        find_exact(h, "Codex extras", 0.0..WINDOW.x)
    });
    click(&mut gui, page.center());
    wait_for(&mut gui, "the button", 30, |h| {
        find_exact(h, "imagegen only", 0.0..WINDOW.x)
    });
    settle(&mut gui, 30);
    shot(&mut gui, "settings_codex_extras");
    let plugins = find_exact(
        &gui,
        "Plugins (pages, sites, pets, sound, video…)",
        0.0..WINDOW.x,
    )
    .expect("a box for the plugins");
    click(&mut gui, plugins.center());
    wait_for(&mut gui, "plugins off", 20, |_| {
        let text = std::fs::read_to_string(&config).unwrap();
        (text == "# mine\n[features]\nhooks = true # keep\nplugins = false\n").then_some(())
    });
    settle(&mut gui, 10);
    let only = find_exact(&gui, "imagegen only", 0.0..WINDOW.x).expect("still there");
    click(&mut gui, only.center());
    wait_for(&mut gui, "only images", 20, |_| {
        let text = std::fs::read_to_string(&config).unwrap();
        let off = ["openai-docs", "skill-creator", "skill-installer"];
        (text.contains("\nomit_skill_descriptions = false\n")
            && off
                .iter()
                .all(|name| text.contains(&format!(".system/{name}/SKILL.md")))
            && !text.contains("imagegen")
            && text.matches("enabled = false").count() == 3)
            .then_some(())
    });
    settle(&mut gui, 10);
    shot(&mut gui, "settings_codex_extras_off");
    println!("PASS settings: what Codex brings along is switched in its own config");
    close(gui);
}
