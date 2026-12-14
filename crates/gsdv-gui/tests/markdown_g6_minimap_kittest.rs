//! GUI E2E: the G6 `minimap` plugin of a ```g6 block in the Markdown preview. The block shows a
//! 240 x 160 thumbnail at the right bottom of the graph (always, not only while browsing), with the
//! graph's nodes drawn in it and a mask over the visible part; dragging the mask pans the main
//! view, dragging elsewhere on the thumbnail does nothing (G6 behavior). Rendered through wgpu.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

/// Window x band of the center view (the rail and the outline are left of it).
const CENTER: std::ops::Range<f32> = 340.0..1560.0;

/// Screen rect of the AccessKit node labelled `label`. Example: `rect_of(h, "minimap")`.
fn rect_of(h: &Harness<'_, Gui>, label: &str) -> Option<Rect> {
    h.query_by_label(label).map(|node| node.rect())
}

/// Press at `from`, move by `by` in 8 steps (one frame each), release.
///
/// Example: `drag(&mut h, mask.center(), vec2(80.0, 0.0))` -> the mask follows the pointer.
fn drag(h: &mut Harness<'static, Gui>, from: Pos2, by: Vec2) {
    h.event(Event::PointerMoved(from));
    h.step();
    let button = |pos: Pos2, pressed: bool| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(button(from, true));
    h.step();
    for i in 1..=8 {
        h.event(Event::PointerMoved(from + by * (i as f32 / 8.0)));
        h.step();
    }
    h.event(button(from + by, false));
    settle(h, 3);
}

/// Pixels of the rendered frame inside `r` (logical points) counted by `pick`.
///
/// Example: `count(&image, ppp, rect, |[r, g, b, _]| b > 200 && r < 120)` -> blue pixels.
fn count(image: &image::RgbaImage, ppp: f32, r: Rect, pick: impl Fn([u8; 4]) -> bool) -> usize {
    let mut n = 0;
    for y in (r.top() * ppp) as u32..(r.bottom() * ppp) as u32 {
        for x in (r.left() * ppp) as u32..(r.right() * ppp) as u32 {
            if x < image.width() && y < image.height() && pick(image.get_pixel(x, y).0) {
                n += 1;
            }
        }
    }
    n
}

/// Sum of the pixel channels inside `r` (a fingerprint of what is painted there).
///
/// Example: a white 10 x 10 rect at ppp 1 -> `10 * 10 * 3 * 255`.
fn fingerprint(image: &image::RgbaImage, ppp: f32, r: Rect) -> u64 {
    let mut sum = 0u64;
    for y in (r.top() * ppp) as u32..(r.bottom() * ppp) as u32 {
        for x in (r.left() * ppp) as u32..(r.right() * ppp) as u32 {
            let [r, g, b, _] = image.get_pixel(x, y).0;
            sum += u64::from(r) + u64::from(g) + u64::from(b);
        }
    }
    sum
}

/// A wide G6 graph (24 nodes over ~2900 px) with `plugins: [{type: "minimap"}]` in a Markdown
/// file: the thumbnail is 240 x 160 at the graph's right bottom, holds the blue nodes and a mask
/// narrower than the thumbnail; dragging the mask 80 px right moves the mask and pans the graph
/// (the pixels left of the thumbnail change); dragging the thumbnail away from the mask changes
/// nothing.
///
/// Example: mask at x 0..88 of the thumbnail, drag +80 -> mask at x 80..168, graph panned right.
#[test]
fn g6_minimap_plugin_shows_the_graph_and_dragging_its_mask_pans_the_view() {
    let sandbox = Sandbox::new("g6mini");
    let workspace = sandbox.dir("g6mini-ws");
    let nodes: Vec<_> = (0..24)
        .map(|i| json!({"id": format!("n{i}"), "style": {"x": i * 120, "y": (i % 5) * 100}}))
        .collect();
    let edges: Vec<_> = (1..24)
        .map(|i| json!({"source": format!("n{}", i - 1), "target": format!("n{i}")}))
        .collect();
    let spec = json!({
        "data": {"nodes": nodes, "edges": edges},
        "node": {"style": {"size": 60, "labelText": {"expr": "d.id"}}},
        "plugins": [{"type": "minimap"}]
    });
    std::fs::write(
        workspace.join("README.md"),
        format!("# Graph 1111\n\n```g6\n{spec}\n```\n\nAfter 2222\n"),
    )
    .unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.stub("claude", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "agent_id": "g6mini",
                        "selected_file": "README.md"}]
    }));

    let mut gui = sandbox.launch_wgpu();
    let md = wait_for(&mut gui, "Md button", 30, |h| find_exact(h, "Md", CENTER));
    click(&mut gui, md.center());
    wait_for(&mut gui, "README in the center", 30, |h| {
        find_exact(h, "Graph 1111", CENTER).or_else(|| find_exact(h, "# Graph 1111", CENTER))
    });
    if find_exact(&gui, "# Graph 1111", CENTER).is_some() {
        chord(&mut gui, Modifiers::ALT, Key::E);
    }

    // The thumbnail is there without any browsing, at its G6 default size, with the mask inside.
    let mini = wait_for(&mut gui, "minimap", 60, |h| rect_of(h, "minimap"));
    settle(&mut gui, 20);
    let mini = rect_of(&gui, "minimap").unwrap_or(mini);
    assert!(
        (mini.width() - 240.0).abs() < 1.0 && (mini.height() - 160.0).abs() < 1.0,
        "minimap size {mini:?}"
    );
    let mask = rect_of(&gui, "minimap viewport").expect("minimap mask");
    assert!(
        mini.contains_rect(mask) && mask.width() < mini.width() * 0.6 && mask.width() > 4.0,
        "mask {mask:?} inside minimap {mini:?}"
    );

    // Pixels: a white box holding the graph's blue nodes.
    let image = gui.render().expect("wgpu frame");
    let ppp = gui.ctx.pixels_per_point();
    let blue = count(&image, ppp, mini, |[r, g, b, _]| {
        b > 180 && i32::from(b) - i32::from(r) > 80 && g > 60
    });
    assert!(
        blue > 20,
        "nodes in the minimap: {blue} blue px in {mini:?}"
    );
    let white = count(&image, ppp, mini, |[r, g, b, _]| {
        r > 250 && g > 250 && b > 250
    });
    assert!(
        white as f32 > mini.area() * ppp * ppp * 0.3,
        "white minimap box: {white} px"
    );

    // Dragging the mask right pans the graph: the mask moves with the pointer and the graph left
    // of the minimap shows other content.
    let strip = Rect::from_min_max(
        pos2(mini.min.x - 600.0, mini.min.y),
        pos2(mini.min.x - 20.0, mini.max.y),
    );
    let before = fingerprint(&image, ppp, strip);
    drag(&mut gui, mask.center(), vec2(80.0, 0.0));
    let moved = wait_for(&mut gui, "mask moved", 10, |h| {
        rect_of(h, "minimap viewport").filter(|m| m.min.x > mask.min.x + 40.0)
    });
    assert!(
        (60.0..=84.0).contains(&(moved.min.x - mask.min.x))
            && (moved.min.y - mask.min.y).abs() < 1.0,
        "mask followed the pointer: {mask:?} -> {moved:?}"
    );
    settle(&mut gui, 5);
    let image = gui.render().expect("wgpu frame");
    let after = fingerprint(&image, ppp, strip);
    assert_ne!(before, after, "the graph left of the minimap did not pan");

    // Dragging the thumbnail away from the mask does nothing (G6: only the mask is draggable).
    let off_mask = if moved.max.x + 40.0 < mini.max.x {
        pos2(moved.max.x + 30.0, mini.center().y)
    } else {
        pos2(mini.min.x + 10.0, mini.center().y)
    };
    drag(&mut gui, off_mask, vec2(-60.0, 0.0));
    let still = rect_of(&gui, "minimap viewport").expect("minimap mask");
    assert!(
        (still.min.x - moved.min.x).abs() < 0.5,
        "a drag beside the mask moved the view: {moved:?} -> {still:?}"
    );
    close(gui);
}
