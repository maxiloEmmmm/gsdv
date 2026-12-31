//! GUI E2E: a Live Panel sent over the hook socket (`gsdv panel` protocol) docks beside the Agent
//! chat, renders bold beside full-width CJK punctuation, scrolls its wide canvas sideways under
//! the wheel and from its edge arrows, hides / shows from the keyboard without the Agent
//! terminal receiving those keys, and colors the status dot by the panel's state (interrupted ->
//! warning, finished -> success).

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Key, Modifiers, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use std::sync::mpsc;
use std::time::Duration;

/// Label of the arrow that pages the canvas left.
const LEFT: &str = "Scroll panel left";
/// Label of the arrow that pages the canvas right.
const RIGHT: &str = "Scroll panel right";

/// Rect of a panel edge arrow by its AccessKit label, while it is shown.
///
/// Example: `edge(&h, RIGHT)` -> `Some(rect)` while canvas waits to the right of the view.
fn edge(harness: &Harness<'static, Gui>, label: &str) -> Option<Rect> {
    harness.query_by_label(label).map(|node| node.rect())
}

/// Fill of the status badge dot painted just left of the text containing `needle`.
///
/// Example: `status_dot(&h, "interrupted")` -> `Some(warning)` for a killed producer's panel.
fn status_dot(harness: &Harness<'static, Gui>, needle: &str) -> Option<egui::Color32> {
    /// Walk nested shapes and keep the fill of a 3-point dot on the label's row, left of it.
    ///
    /// Example: `Vec([Circle(r 3 @ label.left - 8)])` -> `Some(fill)`.
    fn walk(shape: &egui::Shape, label: Rect, out: &mut Option<egui::Color32>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, label, out)),
            egui::Shape::Circle(dot)
                if dot.radius == 3.0
                    && (label.min.y..=label.max.y).contains(&dot.center.y)
                    && (label.min.x - 16.0..label.min.x).contains(&dot.center.x) =>
            {
                *out = Some(dot.fill);
            }
            _ => {}
        }
    }
    let label = find(harness, needle)?;
    let mut out = None;
    for clipped in &harness.output().shapes {
        walk(&clipped.shape, label, &mut out);
    }
    out
}

/// Theme token as an egui color. Example: `palette::warning()` -> the light theme's amber.
fn token(value: gsdv_core::workspace::palette::Rgba) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(value.r(), value.g(), value.b(), value.a())
}

/// Open a streaming (`gsdv watch`-style) producer for `panel` and send its layout.
///
/// Example: `producer(&socket, "killed", "Killed run")` -> panel "Killed run" running; dropping the
/// connection without `bye` interrupts it, `finish()` ends it cleanly.
fn producer(socket: &str, panel: &str, title: &str) -> gsdv_core::panel::client::PanelConnection {
    let hello = gsdv_core::panel::client::PanelHello {
        scope: None,
        panel: panel.into(),
        producer: "watch".into(),
        oneshot: false,
        cwd: None,
        ack: false,
    };
    let mut connection =
        gsdv_core::panel::client::PanelConnection::connect(socket, &hello, Duration::from_secs(5))
            .expect("panel producer connects");
    connection
        .send_events(&[json!({"op": "layout", "title": title, "layout": "right"})])
        .expect("panel layout");
    connection
}

/// Font sizes of every painted text section whose run equals `needle`.
///
/// Example: `text_sizes(&h, "8642")` -> `[20.0]` for a compact Statistic value.
fn text_sizes(harness: &Harness<'static, Gui>, needle: &str) -> Vec<f32> {
    /// Walk nested shapes and keep the matching runs' sizes.
    ///
    /// Example: `Vec([Text("8642" @ 20)])` -> `[20.0]`.
    fn walk(shape: &egui::Shape, needle: &str, out: &mut Vec<f32>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, needle, out)),
            egui::Shape::Text(text) => {
                let job = &text.galley.job;
                for section in &job.sections {
                    let range = section.byte_range.start.0..section.byte_range.end.0;
                    if &job.text[range] == needle {
                        out.push(section.format.font_id.size);
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &harness.output().shapes {
        walk(&clipped.shape, needle, &mut out);
    }
    out
}

/// Open a panel whose row of two fixed-width blocks is wider than the dock, page it with the edge
/// arrows, scroll it sideways with Shift+wheel and with a horizontal wheel, then hide it with F3
/// and show it again. An md block `**TFM（TeX Font Metric）**是一个文件` shows bold with no
/// literal `**`.
///
/// Example: `Lemon` visible, `Walnut` off-screen, only the right arrow -> click it until it goes
/// -> `Walnut` visible, only the left arrow -> click that until it goes -> back at `Lemon`;
/// Shift+wheel down -> `Walnut` visible, `Lemon` gone -> Shift+wheel up -> back; wheel left ->
/// `Walnut` visible, `Lemon` gone;
/// F3 -> no panel text; F3 -> panel back; the stub agent's PTY saw none of it.
#[test]
fn live_panel_docks_scrolls_sideways_and_toggles_without_reaching_the_agent() {
    let sandbox = Sandbox::new("panel");
    let workspace = sandbox.dir("panelws");
    let keylog = sandbox.root.join("agent-keys.bin");
    let stub = format!(
        "#!/bin/sh\nstty raw -echo\nprintf 'PANEL AGENT READY\\r\\n'\nexec cat > '{}'\n",
        keylog.display()
    );
    sandbox.stub("codex", &stub);
    sandbox.stub("claude", &stub);
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "agent_id": "panel-gui"}]
    }));

    let mut gui = sandbox.launch();
    wait_for(&mut gui, "stub agent ready", 30, |h| {
        find(h, "PANEL AGENT READY")
    });
    let endpoint = sandbox.hook_endpoint();
    wait_for(&mut gui, "hook socket", 20, |_| {
        endpoint.exists().then_some(())
    });

    // `gsdv panel send --id wide`: the client blocks on acks, so it runs beside the frames.
    let layout = json!({"op": "layout", "title": "Wide canvas", "layout": "right", "blocks": [
        {"id": "lead", "type": "md", "text": "Leadline fits the viewport"},
        {"id": "cjk", "type": "md", "text": "**TFM（TeX Font Metric）**是一个文件"},
        {"id": "rate", "type": "stat", "label": "Throughput", "value": "8642"},
        {"type": "row", "children": [
            {"id": "west", "type": "md", "width": 560, "text": "Lemon field on the left"},
            {"id": "east", "type": "md", "width": 400, "text": "Walnut field on the right"}]}]});
    let (tx, rx) = mpsc::channel();
    let socket = endpoint.display().to_string();
    let sender = std::thread::spawn(move || {
        let outcome = gsdv_core::panel::client::send_oneshot(&socket, "wide", &[layout]);
        let _ = tx.send(outcome.map(|_| ()).map_err(|error| error.to_string()));
    });
    let left = wait_for(&mut gui, "docked panel", 30, |h| {
        find(h, "Leadline").and(find(h, "Lemon field"))
    });
    sender.join().expect("panel client");
    wait_for(&mut gui, "CJK bold closed in the panel", 20, |h| {
        strong_beside_plain(h, "TFM（TeX Font Metric）", "是一个文件")
    });
    rx.recv().expect("panel outcome").expect("panel send");
    // gsdv installs egui-antd's compact metrics with 13-point text: the stat value takes their
    // 22-point Heading 3.
    let stat = wait_for(&mut gui, "stat value", 20, |h| {
        Some(text_sizes(h, "8642")).filter(|sizes| !sizes.is_empty())
    });
    assert!(
        stat.iter().all(|size| *size == 22.0),
        "stat value sizes {stat:?}"
    );
    assert!(
        find(&gui, "Walnut").is_none(),
        "east block visible before scrolling"
    );

    // Edge arrows: only the right one while the view sits at the left end; each click pages one
    // viewport right until the end, where the right arrow goes and the left one stays.
    wait_for(&mut gui, "right edge arrow", 20, |h| edge(h, RIGHT));
    assert!(edge(&gui, LEFT).is_none(), "left arrow at the left end");
    for _ in 0..6 {
        let Some(arrow) = edge(&gui, RIGHT) else {
            break;
        };
        click(&mut gui, arrow.center());
        settle(&mut gui, 10);
    }
    wait_for(&mut gui, "right end after paging", 20, |h| {
        (edge(h, RIGHT).is_none() && edge(h, LEFT).is_some() && find(h, "Walnut field").is_some())
            .then_some(())
    });
    assert!(
        find(&gui, "Lemon field").is_none(),
        "west block visible after paging right"
    );
    for _ in 0..6 {
        let Some(arrow) = edge(&gui, LEFT) else {
            break;
        };
        click(&mut gui, arrow.center());
        settle(&mut gui, 10);
    }
    wait_for(&mut gui, "left end after paging back", 20, |h| {
        (edge(h, LEFT).is_none() && edge(h, RIGHT).is_some() && find(h, "Lemon field").is_some())
            .then_some(())
    });

    // Shift+wheel down over the panel scrolls sideways (egui turns it horizontal); Shift+wheel up
    // brings the west block back.
    wheel_with(&mut gui, left.center(), 0.0, -1200.0, Modifiers::SHIFT);
    wait_for(&mut gui, "east block after Shift+wheel", 20, |h| {
        (find(h, "Walnut field").is_some() && find(h, "Lemon field").is_none()).then_some(())
    });
    wheel_with(&mut gui, left.center(), 0.0, 1200.0, Modifiers::SHIFT);
    wait_for(&mut gui, "west block after Shift+wheel up", 20, |h| {
        (find(h, "Lemon field").is_some() && find(h, "Walnut field").is_none()).then_some(())
    });

    // A horizontal wheel over the panel moves the canvas left: the east block comes into view.
    wheel(&mut gui, left.center(), -1200.0, 0.0);
    wait_for(&mut gui, "east block after the wheel", 20, |h| {
        (find(h, "Walnut field").is_some() && find(h, "Lemon field").is_none()).then_some(())
    });

    // F3 hides the panel and shows it again; the Agent keeps the chat.
    key(&mut gui, Key::F3);
    wait_for(&mut gui, "panel hidden", 20, |h| {
        (find(h, "Walnut").is_none() && find(h, "Leadline").is_none()).then_some(())
    });
    assert!(
        find(&gui, "PANEL AGENT READY").is_some(),
        "the Agent chat left the screen"
    );
    key(&mut gui, Key::F3);
    wait_for(&mut gui, "panel shown again", 20, |h| {
        find(h, "Walnut").or(find(h, "Lemon"))
    });
    settle(&mut gui, 5);
    let received = std::fs::read(&keylog).unwrap_or_default();
    assert!(
        received.is_empty(),
        "panel keys reached the Agent PTY: {received:?}"
    );

    // Status dot colors come from the shared state tone: a producer that disconnects without
    // `bye` is interrupted (warning); one that reports `status ok` and says bye is done (success).
    let socket = endpoint.display().to_string();
    drop(producer(&socket, "killed", "Killed run"));
    let dot = wait_for(&mut gui, "interrupted status dot", 20, |h| {
        status_dot(h, "interrupted")
    });
    assert_eq!(
        dot,
        token(gsdv_core::workspace::palette::warning()),
        "interrupted dot is the warning color"
    );
    let mut finished = producer(&socket, "finished", "Finished run");
    finished
        .send_events(&[json!({"op": "status", "state": "ok", "text": "exit 0"})])
        .expect("panel status");
    finished.finish().expect("panel bye");
    let dot = wait_for(&mut gui, "finished status dot", 20, |h| {
        status_dot(h, "done · exit 0")
    });
    assert_eq!(
        dot,
        token(gsdv_core::workspace::palette::success()),
        "finished dot is the success color"
    );
    close(gui);
}
