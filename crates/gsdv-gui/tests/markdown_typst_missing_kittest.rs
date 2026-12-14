//! GUI E2E: without the `gsdv-typst` component a ```` ```typst ```` block shows a "Typst component
//! not installed" notice above its source instead of a figure; the rest of the document renders.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui_kittest::kittest::Queryable;
use serde_json::json;

/// Window x band of the center view.
const CENTER: std::ops::Range<f32> = 340.0..1560.0;

/// The block: a display equation that would compile.
const BLOCK: &str = "$ x^2 + 1 $\n";

/// `GSDV_TYPST_BIN` names a file that does not exist:
/// - the block gets the notice (naming the missing path) and its source below it, no figure;
/// - the text after the block is still drawn, below the source.
///
/// Example: a README with one ```` ```typst ```` block -> notice, source, then the next paragraph.
#[test]
fn preview_shows_typst_not_installed_notice() {
    let sandbox = Sandbox::new("typstmissing");
    let missing = sandbox.root.join("components/typst/1/gsdv-typst");
    // SAFETY: as in `Sandbox::new`: no app or helper thread exists yet.
    unsafe { std::env::set_var("GSDV_TYPST_BIN", &missing) };
    let ws = sandbox.dir("typstmissing-ws");
    std::fs::write(
        ws.join("README.md"),
        format!("# Missing 7777\n\n```typst\n{BLOCK}```\n\nafter the block 8888\n"),
    )
    .unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": ws, "agent_kind": "codex", "agent_id": "typstmissing",
                        "selected_file": "README.md"}]
    }));

    let mut gui = sandbox.launch_wgpu();
    let md = wait_for(&mut gui, "Md button", 30, |h| find_exact(h, "Md", CENTER));
    click(&mut gui, md.center());
    wait_for(&mut gui, "README in the center", 30, |h| {
        find(h, "Missing 7777")
    });
    if find_exact(&gui, "# Missing 7777", CENTER).is_some() {
        chord(&mut gui, egui::Modifiers::ALT, egui::Key::E);
    }
    let notice = wait_for(&mut gui, "the not-installed notice", 30, |h| {
        find(h, "Typst component not installed")
    });
    assert!(
        find(&gui, &missing.display().to_string()).is_some(),
        "the notice names the missing executable"
    );
    let source = find(&gui, "x^2 + 1").expect("the block's source");
    let after = find(&gui, "after the block 8888").expect("the text after the block");
    assert!(
        notice.bottom() <= source.top() && source.bottom() <= after.top(),
        "notice, then source, then text: {notice:?} {source:?} {after:?}"
    );
    assert!(
        gui.query_by_label("Typst figure").is_none(),
        "no figure without the component"
    );
    close(gui);
}
