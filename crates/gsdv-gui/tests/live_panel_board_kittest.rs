//! GUI E2E: a drawing board (```` ```svg ````) in a Live Panel, rendered through wgpu as in the real
//! window.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Pos2, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use std::time::Instant;

/// A board 400 wide with a red ball at `x`, and a run that never changes.
fn ball(x: u32) -> String {
    format!(
        "Before 1111\n\n```svg\n<svg viewBox=\"0 0 400 120\"><title>Two pieces</title>\n\
         <rect x=\"10\" y=\"100\" width=\"380\" height=\"8\" fill=\"#1d4ed8\"/>\n\
         <g id=\"ball\"><title>The ball</title><circle cx=\"{x}\" cy=\"50\" r=\"16\" fill=\"#dc2626\"/></g></svg>\n```\n"
    )
}

/// - The board is drawn on white paper, also in the dark theme; its words reach screen readers.
/// - A new version of the text moves the ball there: it is seen between the two places, and the blue
///   bar, which is the same in both, never goes away.
/// - One that comes on the way takes the ball back from where it is.
/// - The pointer on the ball shows its hint; a click opens the board over the screen, Esc leads back.
/// - A board that draws with `currentColor` stands on the page itself, light on dark, and turns dark on
///   light when the theme changes.
/// - A broken one shows the message with its line, and the source.
/// - One higher than three quarters of the panel is looked at in a window; in a taller window of the app it
///   is there whole.
#[test]
fn a_board_in_a_panel_is_drawn_moves_and_says_what_is_wrong() {
    let sandbox = Sandbox::new("panelboard");
    let workspace = sandbox.dir("panelboard-ws");
    let stub = "#!/bin/sh\nprintf 'BOARD AGENT READY\\r\\n'\nexec cat >/dev/null\n";
    sandbox.stub("codex", stub);
    sandbox.stub("claude", stub);
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "dark", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "agent_id": "panel-board"}]
    }));
    let mut gui = sandbox.launch_wgpu_system_fonts();
    wait_for(&mut gui, "stub agent ready", 30, |h| {
        find(h, "BOARD AGENT READY")
    });
    let endpoint = sandbox.hook_endpoint();
    wait_for(&mut gui, "hook socket", 20, |_| {
        endpoint.exists().then_some(())
    });

    // 1. Drawn, on paper.
    let theme = "```svg\n<svg viewBox=\"0 0 400 60\"><rect x=\"40\" y=\"20\" width=\"320\" height=\"20\" \
                 fill=\"currentColor\"/></svg>\n```\n";
    let layout = json!({"op": "layout", "title": "Boards", "layout": "right", "blocks": [
        {"id": "board", "type": "md", "text": ball(40)},
        {"id": "theme", "type": "md", "text": theme}]});
    send(&mut gui, &sandbox, layout);
    let area = wait_for(&mut gui, "the board", 60, |h| {
        let node = h.query_by_label("Drawing: Two pieces")?;
        Some(node.rect())
    });
    let start = wait_for(&mut gui, "the ball", 30, |h| middle(h, area, red));
    assert!(middle(&mut gui, area, blue).is_some(), "the bar");
    let corner = Pos2::new(start, area.top() + 14.0);
    assert!(is(pixel(&mut gui, corner), [255, 255, 255]), "white paper");
    shot(&mut gui, "board_1_start");

    // 2. It moves to its new place.
    send(
        &mut gui,
        &sandbox,
        json!({"op": "set", "id": "board", "text": ball(360)}),
    );
    let (path, end) = follow(&mut gui, area, "board_2_on_the_way", |x| x > start + 100.0);
    assert!(
        path.iter().any(|x| *x > start + 10.0 && *x < end - 10.0),
        "between {start} and {end}: {path:?}"
    );

    // 3. Back again, and forth before it is there: it turns round, it does not jump.
    send(
        &mut gui,
        &sandbox,
        json!({"op": "set", "id": "board", "text": ball(40)}),
    );
    let turn = wait_for(&mut gui, "the ball on its way back", 10, |h| {
        middle(h, area, red).filter(|x| *x < end - 20.0)
    });
    send(
        &mut gui,
        &sandbox,
        json!({"op": "set", "id": "board", "text": ball(360)}),
    );
    let (path, back) = follow(&mut gui, area, "board_3_turned", |x| (x - end).abs() < 1.5);
    assert!((back - end).abs() < 1.5, "{back} {end}");
    assert!(
        path.windows(2)
            .all(|two| (two[1] - two[0]).abs() < (end - start) * 0.8),
        "no jump after {turn}: {path:?}"
    );

    // 4. Hint, full screen and back.
    let ball_at = Pos2::new(end, area.top() + area.height() * 0.45);
    gui.hover_at(ball_at);
    wait_for(&mut gui, "the hint", 10, |h| find(h, "The ball"));
    click(&mut gui, ball_at);
    let full = wait_for(&mut gui, "the board over the screen", 30, |h| {
        let boards = h.query_all_by_label("Drawing: Two pieces");
        boards
            .map(|node| node.rect())
            .find(|rect| rect.width() > area.width() * 1.3)
    });
    wait_for(&mut gui, "the ball there", 30, |h| middle(h, full, red));
    shot(&mut gui, "board_4_full");
    key(&mut gui, egui::Key::Escape);
    wait_for(&mut gui, "back in the panel", 10, |h| {
        let mut boards = h.query_all_by_label("Drawing: Two pieces");
        boards
            .all(|node| node.rect().width() < area.width() * 1.3)
            .then_some(())
    });

    // 5. The page's own colours: light on dark, then dark on light.
    let themed = wait_for(&mut gui, "light ink on dark", 30, |h| {
        let themed = h.query_by_label("Drawing")?.rect();
        let ink = pixel(h, themed.center());
        (ink[0] > 180 && ink[2] > 180).then_some(themed)
    });
    let around = pixel(&mut gui, themed.left_top() + egui::vec2(20.0, 6.0));
    assert!(around[0] < 60, "no paper under it: {around:?}");
    toggle_theme(&mut gui);
    wait_for(&mut gui, "dark ink on light", 30, |h| {
        let themed = h.query_by_label("Drawing")?.rect();
        let ink = pixel(h, themed.center());
        let page = pixel(h, themed.left_top() + egui::vec2(20.0, 6.0));
        (ink[0] < 90 && page[0] > 230).then_some(())
    });
    shot(&mut gui, "board_5_light");

    // 6. A broken one.
    let broken = "```svg\n<svg viewBox=\"0 0 9 9\">\n<g>\n</svg>\n```\n";
    send(
        &mut gui,
        &sandbox,
        json!({"op": "set", "id": "board", "text": broken}),
    );
    wait_for(&mut gui, "the error with its line", 20, |h| {
        find(h, "line 3")
    });
    assert!(find(&gui, "viewBox").is_some(), "the source below it");
    shot(&mut gui, "board_6_error");

    // 7. A high one follows the height of the panel.
    let high = "```svg\n<svg viewBox=\"0 0 300 700\"><title>High</title>\
                <rect x=\"10\" y=\"10\" width=\"280\" height=\"680\" fill=\"#1d4ed8\"/></svg>\n```\n";
    let high = json!({"op": "layout", "title": "Boards", "layout": "right", "blocks": [
        {"id": "high", "type": "md", "text": high}]});
    send(&mut gui, &sandbox, high);
    for (window, wanted) in [(700.0, 400.0..520.0), (1400.0, 700.0..760.0)] {
        gui.set_size(egui::vec2(1600.0, window));
        wait_for(&mut gui, "the high board at its height", 20, |h| {
            let height = h.query_by_label("Drawing: High")?.rect().height();
            wanted.contains(&height).then_some(())
        });
    }
    close(gui);
}

/// Follow the ball until it is `there` and rests; where it was seen, and where it stays. A frame on
/// the way is saved as `name`. The blue bar has to be there in every frame.
fn follow(
    gui: &mut Harness<'static, Gui>,
    area: Rect,
    name: &str,
    there: impl Fn(f32) -> bool,
) -> (Vec<f32>, f32) {
    let mut path: Vec<f32> = Vec::new();
    let mut saved = false;
    let begun = Instant::now();
    loop {
        gui.step();
        assert!(middle(gui, area, blue).is_some(), "the bar went away");
        let x = middle(gui, area, red).expect("the ball went away");
        let rests = path.iter().rev().take(6).all(|last| (last - x).abs() < 0.2);
        if !saved && path.last().is_some_and(|last| (last - x).abs() > 3.0) {
            shot(gui, name);
            saved = true;
        }
        path.push(x);
        if path.len() > 8 && rests && there(x) {
            return (path, x);
        }
        assert!(begun.elapsed().as_secs() < 20, "still on the way: {path:?}");
    }
}

/// Click the light / dark switch, and its question when an agent runs.
fn toggle_theme(gui: &mut Harness<'static, Gui>) {
    let dark = gui.ctx.global_style().visuals.dark_mode;
    click(gui, Pos2::new(22.0, 16.0));
    let confirm = wait_for(gui, "theme switch or its confirmation", 10, |h| {
        if h.ctx.global_style().visuals.dark_mode != dark {
            return Some(None);
        }
        find_exact(h, "Switch", 0.0..1560.0).map(Some)
    });
    if let Some(switch) = confirm {
        click(gui, switch.center());
    }
}

/// Whether a colour is this one, about.
fn is(seen: [u8; 4], wanted: [u8; 3]) -> bool {
    (0..3).all(|i| seen[i].abs_diff(wanted[i]) < 30)
}

/// The ball's colour.
fn red(seen: [u8; 4]) -> bool {
    is(seen, [220, 38, 38])
}

/// The bar's colour.
fn blue(seen: [u8; 4]) -> bool {
    is(seen, [29, 78, 216])
}

/// The colour at a point of the window.
fn pixel(gui: &mut Harness<'static, Gui>, at: Pos2) -> [u8; 4] {
    let ppp = gui.ctx.pixels_per_point();
    let image = gui.render().expect("wgpu frame");
    image.get_pixel((at.x * ppp) as u32, (at.y * ppp) as u32).0
}

/// The middle, from left to right, of what has a colour in `area`; None when nothing has.
fn middle(gui: &mut Harness<'static, Gui>, area: Rect, wanted: fn([u8; 4]) -> bool) -> Option<f32> {
    let ppp = gui.ctx.pixels_per_point();
    let image = gui.render().expect("wgpu frame");
    let (mut sum, mut count) = (0.0, 0.0);
    for y in (area.top() * ppp) as u32..(area.bottom() * ppp) as u32 {
        for x in (area.left() * ppp) as u32..(area.right() * ppp) as u32 {
            if x < image.width() && y < image.height() && wanted(image.get_pixel(x, y).0) {
                sum += x as f32;
                count += 1.0;
            }
        }
    }
    (count > 20.0).then(|| sum / count / ppp)
}

/// Send one panel event as `gsdv panel` does and wait for its outcome.
fn send(gui: &mut Harness<'static, Gui>, sandbox: &Sandbox, event: Value) {
    let socket = sandbox.hook_endpoint().display().to_string();
    let sender = std::thread::spawn(move || {
        gsdv_core::panel::client::send_oneshot(&socket, "boards", &[event])
            .map(|_| ())
            .map_err(|error| error.to_string())
    });
    wait_for(gui, "panel event acknowledged", 30, |_| {
        sender.is_finished().then_some(())
    });
    let sent = sender.join().expect("panel client");
    sent.expect("panel event sent");
}
