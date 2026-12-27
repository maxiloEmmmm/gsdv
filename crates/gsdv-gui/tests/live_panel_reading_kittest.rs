//! GUI E2E: a panel reads like a page. Beside a plain agent it can be dragged wide; a table keeps
//! its columns in line and wraps long cells inside the panel; a web address opens the browser, a
//! picture opens over the screen and Esc leads back.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Event, Key, Modifiers, OutputCommand, PointerButton, Pos2};
use egui_kittest::Harness;
use serde_json::json;

/// The long cell of the table: one line of it is wider than any panel here.
const LONG: &str = "wraps inside its column instead of being cut at the edge of the panel, however \
long the sentence in the cell gets, so that nobody has to drag the text sideways to read it";

#[test]
fn a_panel_beside_an_agent_is_wide_wraps_its_tables_and_opens_links_and_pictures() {
    let sandbox = Sandbox::new("panelread");
    let workspace = sandbox.dir("read-ws");
    let stub = "#!/bin/sh\nprintf 'READ AGENT READY\\r\\n'\nexec cat >/dev/null\n";
    sandbox.stub("codex", stub);
    sandbox.stub("claude", stub);
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "agent_id": "panel-read"}]
    }));
    let picture = workspace.join("shot.png");
    image::RgbaImage::from_pixel(400, 200, image::Rgba([20, 120, 220, 255]))
        .save(&picture)
        .expect("write the picture");

    let mut gui = sandbox.launch();
    wait_for(&mut gui, "stub agent ready", 30, |h| {
        find(h, "READ AGENT READY")
    });
    let endpoint = sandbox.hook_endpoint();
    wait_for(&mut gui, "hook socket", 20, |_| {
        endpoint.exists().then_some(())
    });
    let layout = json!({"op": "layout", "title": "Reading", "layout": "right", "blocks": [
        {"id": "p", "type": "md", "text": "Paragraph **strong** end\n\n| id | text |\n|---|---|\n| 11 | short |\n"},
        {"id": "t", "type": "table", "columns": ["key", "value", "where"],
         "rows": [["k1", LONG, "https://example.com/rfc"], ["k2", "tiny", "nowhere"]]},
        {"id": "i", "type": "image", "path": picture}]});
    let socket = endpoint.display().to_string();
    let sender = std::thread::spawn(move || {
        gsdv_core::panel::client::send_oneshot(&socket, "read", &[layout]).map(|_| ())
    });
    wait_for(&mut gui, "panel acknowledged", 30, |_| {
        sender.is_finished().then_some(())
    });
    sender.join().expect("panel client").expect("panel sent");
    let title = wait_for(&mut gui, "the panel", 20, |h| {
        find_exact(h, "Reading", 0.0..WINDOW.x)
    });

    // 1. Dragged to the left it leaves the agent its 274 points, no more.
    let edge = title.left() - 13.0;
    drag(&mut gui, Pos2::new(edge, 400.0), Pos2::new(300.0, 400.0));
    let title = find_exact(&gui, "Reading", 0.0..WINDOW.x).expect("title after the drag");
    let agent = find(&gui, "READ AGENT READY")
        .expect("the agent stays")
        .left();
    assert!(
        title.left() - agent < 320.0,
        "the agent keeps {} points",
        title.left() - agent
    );
    drag(
        &mut gui,
        Pos2::new(title.left() - 13.0, 400.0),
        Pos2::new(WINDOW.x - 460.0, 400.0),
    );

    // 2. Columns in line, the long cell on several lines and inside the panel.
    let cell = |h: &Harness<'static, Gui>, text: &str| {
        let rows = texts(h).into_iter().filter(|(row, _)| row.trim() == text);
        rows.map(|(_, rect)| rect).next()
    };
    let header = wait_for(&mut gui, "the table", 20, |h| cell(h, "value"));
    let long: Vec<_> = texts(&gui)
        .into_iter()
        .filter(|(row, _)| row.len() > 5 && LONG.contains(row.trim()))
        .collect();
    assert!(long.len() > 2, "the long cell is on {} lines", long.len());
    let tiny = cell(&gui, "tiny").expect("the short cell");
    for (row, rect) in long
        .iter()
        .map(|(row, rect)| (row.as_str(), rect))
        .chain([("tiny", &tiny)])
    {
        assert!(
            (rect.left() - header.left()).abs() < 1.5,
            "{row}: {rect:?}, header {header:?}"
        );
        assert!(rect.right() < WINDOW.x - 8.0, "{row} is cut: {rect:?}");
    }

    // 3. The address in a cell opens the browser.
    let address = find(&gui, "https://example.com/rfc").expect("the address");
    click(&mut gui, address.center());
    let opened = gui.output().platform_output.commands.iter().any(|command| {
        matches!(command, OutputCommand::OpenUrl(open) if open.url == "https://example.com/rfc")
    });
    assert!(opened, "the click opens the address");

    // 4. The picture opens over the whole screen, Esc leads back.
    let below = cell(&gui, "k2").expect("the last row").bottom();
    click(&mut gui, Pos2::new(header.left(), below + 60.0));
    wait_for(&mut gui, "the picture over the screen", 20, |h| {
        find(h, "Full screen")
    });
    key(&mut gui, Key::Escape);
    wait_for(&mut gui, "back in the panel", 20, |h| {
        (find(h, "Full screen").is_none() && cell(h, "tiny").is_some()).then_some(())
    });
    close(gui);
}

/// Drag with the primary button. Example: the panel's edge from 900 to 300.
fn drag(gui: &mut Harness<'static, Gui>, from: Pos2, to: Pos2) {
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    gui.event(Event::PointerMoved(from));
    gui.step();
    gui.event(press(from, true));
    gui.step();
    for step in 1..=8 {
        gui.event(Event::PointerMoved(
            from + (to - from) * (step as f32 / 8.0),
        ));
        gui.step();
    }
    gui.event(press(to, false));
    settle(gui, 10);
}
