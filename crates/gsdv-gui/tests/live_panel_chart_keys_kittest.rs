//! GUI E2E: a G2 chart (```chart in a Live Panel md block) never takes the keyboard on a click; the
//! Agent terminal beside it keeps receiving keys. Only the chart's `keys` badge enters keyboard
//! mode, where arrows / `+` go to the chart and Esc leaves (none of them reaching the agent).

mod common;

use common::*;
use egui::{Event, Key, Pos2, Rect};
use serde_json::json;
use std::sync::mpsc;

/// Rect of the first visible painted row whose trimmed text is exactly `needle`.
///
/// Example: `exact(&h, "keys")` -> the badge, not a paragraph that mentions keys.
fn exact(harness: &egui_kittest::Harness<'_, Gui>, needle: &str) -> Option<Rect> {
    texts(harness)
        .into_iter()
        .find(|(text, _)| text.trim() == needle)
        .map(|(_, rect)| rect)
}

/// Move the pointer without pressing (one frame). Example: `hover(&mut h, p)` -> badge shows.
fn hover(harness: &mut egui_kittest::Harness<'static, Gui>, at: Pos2) {
    harness.event(Event::PointerMoved(at));
    harness.step();
}

/// Open a panel with a bar chart beside the stub agent; click the chart and type, then enter
/// keyboard mode through the badge, zoom with the keyboard, and leave with Esc.
///
/// Example: 2 clicks on the chart + `xq` + Right -> the agent receives `xq^[[C`; badge -> `keys · Esc`;
/// Right, 3 x `+` -> the x axis zooms and nothing reaches the agent; Esc -> zoom reset, keyboard mode
/// gone; `ok` -> agent.
#[test]
fn chart_clicks_keep_the_agent_keyboard_and_the_keys_badge_enters_keyboard_mode() {
    let sandbox = Sandbox::new("chartkeys");
    let workspace = sandbox.dir("chartws");
    let keylog = sandbox.root.join("agent-keys.bin");
    // Raw PTY: every byte is appended to the log at once.
    let stub = format!(
        "#!/bin/sh\nstty raw -echo\nprintf 'CHART AGENT READY\\r\\n'\nexec perl -e 'open(my $f, \">>\", $ARGV[0]) or die; \
         binmode $f; $| = 1; while (sysread(STDIN, my $b, 1)) {{ syswrite($f, $b); }}' '{}'\n",
        keylog.display()
    );
    sandbox.stub("codex", &stub);
    sandbox.stub("claude", &stub);
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "agent_id": "chart-gui"}]
    }));
    let received = || std::fs::read(&keylog).unwrap_or_default();

    let mut gui = sandbox.launch();
    wait_for(&mut gui, "stub agent ready", 30, |h| {
        find(h, "CHART AGENT READY")
    });
    let endpoint = sandbox.hook_endpoint();
    wait_for(&mut gui, "hook socket", 20, |_| {
        endpoint.exists().then_some(())
    });

    let spec = r#"{"type": "interval", "height": 260,
 "data": [{"k": "Alpha", "v": 37}, {"k": "Bravo", "v": 52}, {"k": "Charlie", "v": 18}],
 "encode": {"x": "k", "y": "v"}}"#;
    let text = format!("Sales by team\n\n```chart\n{spec}\n```\n\nAfter the chart");
    let layout = json!({"op": "layout", "title": "Sales", "layout": "right", "blocks": [
        {"id": "md", "type": "md", "text": text}]});
    let (tx, rx) = mpsc::channel();
    let socket = endpoint.display().to_string();
    let sender = std::thread::spawn(move || {
        let outcome = gsdv_core::panel::client::send_oneshot(&socket, "sales", &[layout]);
        let _ = tx.send(outcome.map(|_| ()).map_err(|error| error.to_string()));
    });
    let (alpha, after) = wait_for(&mut gui, "chart in the panel", 30, |h| {
        exact(h, "Alpha").zip(find(h, "After the chart"))
    });
    sender.join().expect("panel client");
    rx.recv().expect("panel outcome").expect("panel send");
    settle(&mut gui, 5);
    // Inside the plot above the `Alpha` axis label; outside: below the chart, on the paragraph.
    let on_chart = Pos2::new(alpha.center().x, alpha.min.y - 40.0);
    let off_chart = after.center();

    // Clicks on the chart only interact (the first locks the tooltip, the second unlocks it) and
    // do not take the keyboard: text and arrows still reach the agent.
    for _ in 0..2 {
        click(&mut gui, on_chart);
        settle(&mut gui, 3);
    }
    type_text(&mut gui, "xq");
    key(&mut gui, Key::ArrowRight);
    wait_for(&mut gui, "the agent received xq and Right", 10, |_| {
        let bytes = received();
        (bytes.starts_with(b"xq") && bytes.len() > 2).then_some(())
    });
    assert!(
        exact(&gui, "keys · Esc").is_none(),
        "a click put the chart in keyboard mode"
    );

    // Hovering shows the `keys` badge; pressing it enters keyboard mode.
    hover(&mut gui, on_chart);
    let badge = wait_for(&mut gui, "keys badge", 10, |h| exact(h, "keys"));
    click(&mut gui, badge.center());
    wait_for(&mut gui, "keyboard mode", 10, |h| exact(h, "keys · Esc"));
    // Pointer off the chart: what changes now can only come from the keyboard.
    hover(&mut gui, off_chart);
    settle(&mut gui, 5);
    let before = received();
    // Arrows move the chart's keyboard cursor (not the agent's); `+` zooms the x window, so the
    // band labels move; text does not reach the agent either.
    key(&mut gui, Key::ArrowRight);
    for _ in 0..3 {
        key(&mut gui, Key::Plus);
    }
    type_text(&mut gui, "zz");
    wait_for(&mut gui, "keyboard zoom", 10, |h| {
        (exact(h, "Alpha") != Some(alpha)).then_some(())
    });
    assert!(
        exact(&gui, "keys · Esc").is_some(),
        "keyboard mode left by a chart key"
    );

    // Esc leaves keyboard mode and resets the zoom, without reaching the agent.
    key(&mut gui, Key::Escape);
    wait_for(&mut gui, "keyboard mode left, zoom reset", 10, |h| {
        (exact(h, "keys · Esc").is_none() && exact(h, "Alpha") == Some(alpha)).then_some(())
    });
    settle(&mut gui, 5);
    assert_eq!(
        received(),
        before,
        "keyboard-mode keys reached the Agent PTY"
    );
    type_text(&mut gui, "ok");
    wait_for(&mut gui, "the agent received ok", 10, |_| {
        received().ends_with(b"ok").then_some(())
    });
    close(gui);
}
