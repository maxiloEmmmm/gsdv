//! GUI E2E: the settings dialog has its pages as tabs on the left; a click shows that page alone, and the
//! dialog opens on the page it showed last.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;

/// Example: 「字体」 clicked -> the font pickers, no language; closed and opened again -> still the fonts.
#[test]
fn each_tab_shows_its_settings() {
    let sandbox = Sandbox::new("setpages");
    sandbox.stub("codex", "#!/bin/sh\nexec cat\n");
    let workspace = sandbox.dir("ws");
    sandbox.write_store(&json!({
        "active": 0, "language": "chinese", "rail_collapsed": false, "theme_mode": "dark",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex"}],
    }));
    let mut gui = match std::env::var_os("GSDV_KITTEST_SHOTS") {
        Some(_) => sandbox.launch_wgpu_system_fonts(),
        None => sandbox.launch(),
    };
    let whole = 0.0..WINDOW.x;
    let open = |gui: &mut egui_kittest::Harness<'static, Gui>| {
        let settings = wait_for(gui, "设置 in the rail", 30, |h| {
            find_exact(h, "设置", 0.0..300.0)
        });
        click(gui, settings.center());
    };
    open(&mut gui);
    let pages = [
        ("通用", "界面语言"),
        ("Agent", "快捷回复"),
        ("Codex 自带的东西", "只留 imagegen"),
        ("字体", "默认字体"),
        ("网络代理", "启用代理"),
        ("远程服务", "监听地址"),
        ("番茄钟", "工作分钟"),
    ];
    // The dialog is in the middle of the window, its tabs at its left edge.
    let tabs = 400.0..560.0;
    for (at, (tab, inside)) in pages.into_iter().enumerate() {
        let name = wait_for(&mut gui, tab, 10, |h| {
            texts(h)
                .into_iter()
                .find(|(text, rect)| {
                    text.trim() == tab && tabs.contains(&rect.left()) && rect.top() > 200.0
                })
                .map(|(_, rect)| rect)
        });
        click(&mut gui, name.center());
        wait_for(&mut gui, inside, 10, |h| find(h, inside));
        for (_, other) in pages.iter().filter(|(_, other)| *other != inside) {
            assert!(find(&gui, other).is_none(), "{tab} shows {other} as well");
        }
        settle(&mut gui, 10);
        shot(&mut gui, &format!("settings_page_{at}"));
    }
    let close_button = find_exact(&gui, "关闭", whole).expect("the dialog's button");
    click(&mut gui, close_button.center());
    wait_for(&mut gui, "closed", 10, |h| {
        find(h, "工作分钟").is_none().then_some(())
    });
    open(&mut gui);
    wait_for(&mut gui, "the page shown last", 10, |h| find(h, "工作分钟"));
    println!("PASS settings: a tab for each page, and the last one opens again");
    close(gui);
}
