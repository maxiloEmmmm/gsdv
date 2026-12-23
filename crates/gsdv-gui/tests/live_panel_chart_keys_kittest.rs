//! GUI E2E: a G2 chart (```chart in a Live Panel md block) never takes the keyboard on a click; the
//! Agent terminal beside it keeps receiving keys. Only the chart's `keys` badge enters keyboard
//! mode, where arrows move a keyboard cursor that shows the hover tooltip, `+` zooms, and Esc leaves
//! (none of them reaching the agent).

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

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

/// Rect of painted text `needle` on the x-axis label row (top at `row_y`).
///
/// Example: `on_axis(&h, "Alpha", alpha.min.y)` -> the axis label, not a tooltip title.
fn on_axis(harness: &egui_kittest::Harness<'_, Gui>, needle: &str, row_y: f32) -> Option<Rect> {
    texts(harness)
        .into_iter()
        .find(|(text, rect)| text.trim() == needle && (rect.min.y - row_y).abs() < 1.0)
        .map(|(_, rect)| rect)
}

/// The tooltip title(s) on screen: band names painted off the x-axis label row.
///
/// Example: keyboard cursor on Bravo -> `["Bravo"]`; no tooltip -> `[]`.
fn tip_titles(harness: &egui_kittest::Harness<'_, Gui>, row_y: f32) -> Vec<String> {
    texts(harness)
        .into_iter()
        .filter(|(text, rect)| {
            ["Alpha", "Bravo", "Charlie"].contains(&text.trim())
                && (rect.min.y - row_y).abs() >= 1.0
        })
        .map(|(text, _)| text.trim().to_string())
        .collect()
}

/// Move the pointer without pressing (one frame). Example: `hover(&mut h, p)` -> badge shows.
fn hover(harness: &mut egui_kittest::Harness<'static, Gui>, at: Pos2) {
    harness.event(Event::PointerMoved(at));
    harness.step();
}

/// Open a panel with a bar chart beside the stub agent; click the chart and type, then enter
/// keyboard mode through the badge, move the keyboard cursor (its bar shows the hover tooltip),
/// zoom with the keyboard, and leave with Esc.
///
/// Example: 2 clicks on the chart + `xq` + Right -> the agent receives `xq^[[C`; badge -> `keys · Esc`;
/// Right -> tooltip `Alpha`, Right x 3 -> `Bravo`, `Charlie`, wraps to `Alpha`; 3 x `+` -> the x axis
/// zooms and nothing reaches the agent; Esc -> tooltip, zoom and keyboard mode gone; `ok` -> agent.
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

    // A click shows the chart over the whole screen and Esc leads back, neither taking the keyboard:
    // text and arrows still reach the agent, Esc does not.
    click(&mut gui, on_chart);
    wait_for(&mut gui, "the full-screen chart", 10, |h| {
        find(h, "Esc closes")
    });
    key(&mut gui, Key::Escape);
    wait_for(&mut gui, "the panel again", 10, |h| {
        find(h, "Esc closes").is_none().then_some(())
    });
    settle(&mut gui, 3);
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
    let row_y = alpha.min.y;
    assert!(
        tip_titles(&gui, row_y).is_empty(),
        "tooltip before the keyboard cursor"
    );
    // Arrows move the chart's keyboard cursor (not the agent's): the bar under it shows the same
    // tooltip a hover would, and the cursor wraps from the last bar to the first.
    for expected in ["Alpha", "Bravo", "Charlie", "Alpha"] {
        key(&mut gui, Key::ArrowRight);
        wait_for(&mut gui, &format!("keyboard tooltip {expected}"), 10, |h| {
            (tip_titles(h, row_y) == [expected]).then_some(())
        });
    }
    // `+` zooms the x window, so the band labels move; text does not reach the agent either.
    for _ in 0..3 {
        key(&mut gui, Key::Plus);
    }
    type_text(&mut gui, "zz");
    wait_for(&mut gui, "keyboard zoom", 10, |h| {
        (on_axis(h, "Alpha", row_y) != Some(alpha)).then_some(())
    });
    assert!(
        exact(&gui, "keys · Esc").is_some(),
        "keyboard mode left by a chart key"
    );

    // Esc leaves keyboard mode and resets the zoom, without reaching the agent.
    key(&mut gui, Key::Escape);
    wait_for(
        &mut gui,
        "keyboard mode left, zoom and tooltip reset",
        10,
        |h| {
            (exact(h, "keys · Esc").is_none()
                && on_axis(h, "Alpha", row_y) == Some(alpha)
                && tip_titles(h, row_y).is_empty())
            .then_some(())
        },
    );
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
