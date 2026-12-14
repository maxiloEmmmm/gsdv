//! GUI E2E: the G6 `minimap` plugin of a ```g6 block in the Markdown preview. The block shows a
//! 240 x 160 thumbnail at the right bottom of the graph (always, not only while browsing), with the
//! graph's nodes drawn in it and a mask over the visible part; dragging the mask pans the main
//! view, dragging elsewhere on the thumbnail does nothing (G6 behavior). Rendered through wgpu.
//! The thumbnail's edges are as thin as G6 draws them (the main view scaled down, line widths
//! included) on both the GPU and the CPU (`GSDV_CHART_GPU=0`) path.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use std::time::{Duration, Instant};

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

/// Is the pixel a node of the default G6 palette (`#1783FF`, also under the 10% mask)?
///
/// Example: `[23, 131, 255, 255]` -> `true`; the edge colour `#99ADD1` -> `false`.
fn node_px([r, g, b, _]: [u8; 4]) -> bool {
    b > 180 && i32::from(b) - i32::from(r) > 80 && g > 60
}

/// Centers (physical pixels) of the node blobs inside `r` (logical points), sorted by x.
///
/// Example: two 5 px blue dots at x 10 and 30 -> `[(10.0, y0), (30.0, y1)]`; a dot cut by a 1 px
/// line -> one center.
fn node_centers(image: &image::RgbaImage, ppp: f32, r: Rect) -> Vec<(f32, f32)> {
    let (x0, y0) = ((r.left() * ppp) as i64, (r.top() * ppp) as i64);
    let (x1, y1) = ((r.right() * ppp) as i64, (r.bottom() * ppp) as i64);
    let w = (x1 - x0) as usize;
    let at = |x: i64, y: i64| (y - y0) as usize * w + (x - x0) as usize;
    let mut seen = vec![false; w * (y1 - y0) as usize];
    let mut centers = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            if seen[at(x, y)] || !node_px(image.get_pixel(x as u32, y as u32).0) {
                continue;
            }
            // Flood fill one blob (4-neighbourhood) and average its pixel positions.
            seen[at(x, y)] = true;
            let (mut stack, mut sum, mut n) = (vec![(x, y)], (0.0, 0.0), 0.0);
            while let Some((px, py)) = stack.pop() {
                sum = (sum.0 + px as f32 + 0.5, sum.1 + py as f32 + 0.5);
                n += 1.0;
                for (qx, qy) in [(px + 1, py), (px - 1, py), (px, py + 1), (px, py - 1)] {
                    if qx < x0 || qx >= x1 || qy < y0 || qy >= y1 || seen[at(qx, qy)] {
                        continue;
                    }
                    if node_px(image.get_pixel(qx as u32, qy as u32).0) {
                        seen[at(qx, qy)] = true;
                        stack.push((qx, qy));
                    }
                }
            }
            centers.push((sum.0 / n, sum.1 / n, n));
        }
    }
    centers.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The mask's 1 px border can cut a node in two: merge blobs closer than 4 px.
    let mut merged: Vec<(f32, f32, f32)> = Vec::new();
    for (x, y, n) in centers {
        match merged.last_mut() {
            Some(m) if (m.0 - x).hypot(m.1 - y) < 4.0 => {
                let t = m.2 + n;
                *m = ((m.0 * m.2 + x * n) / t, (m.1 * m.2 + y * n) / t, t);
            }
            _ => merged.push((x, y, n)),
        }
    }
    merged.into_iter().map(|(x, y, _)| (x, y)).collect()
}

/// Edge ink of the thumbnail and what G6 would paint, both per physical pixel of edge length.
///
/// The chain edges run between consecutive node blobs (sorted by x = `n0..n23`). For each edge
/// whose middle stays clear of the mask, darkness (`765 - r - g - b` on the white box) is summed
/// over pixels within 3 px of the middle 40% of the segment and divided by that length: the
/// stroke's width times its colour's darkness, whatever the antialiasing. G6 scales the 1 px
/// `#99ADD1` stroke (darkness 230) by the thumbnail zoom `k` (node spacing / 120 world units).
///
/// Example: k 0.08 at ppp 1 -> `(measured, 18.4)`; a 0.6 px stroke measures ~138.
fn edge_ink(image: &image::RgbaImage, ppp: f32, mini: Rect, mask: Rect) -> (f32, f32) {
    let nodes = node_centers(image, ppp, mini.shrink(2.0));
    assert_eq!(nodes.len(), 24, "node blobs in the minimap: {nodes:?}");
    let k = (nodes[23].0 - nodes[0].0) / (23.0 * 120.0);
    let mask = mask.expand(2.0);
    let mask = Rect::from_min_max(mask.min * ppp, mask.max * ppp);
    let mut inks = Vec::new();
    for pair in nodes.windows(2) {
        let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
        let (dx, dy) = (bx - ax, by - ay);
        let len = dx.hypot(dy);
        let band = Rect::from_two_pos(
            pos2(ax + dx * 0.3, ay + dy * 0.3),
            pos2(ax + dx * 0.7, ay + dy * 0.7),
        )
        .expand(3.0);
        if band.intersects(mask) {
            continue;
        }
        let mut sum = 0.0;
        for y in band.top() as u32..=band.bottom() as u32 {
            for x in band.left() as u32..=band.right() as u32 {
                // Position along the segment (0 at a, 1 at b) and distance from its line.
                let (px, py) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);
                let t = (px * dx + py * dy) / (len * len);
                let off = (px * dy - py * dx).abs() / len;
                if (0.3..=0.7).contains(&t) && off <= 3.0 {
                    let [r, g, b, _] = image.get_pixel(x, y).0;
                    sum += 765.0 - f32::from(r) - f32::from(g) - f32::from(b);
                }
            }
        }
        inks.push(sum / (len * 0.4));
    }
    assert!(inks.len() >= 8, "edges clear of the mask: {}", inks.len());
    (inks.iter().sum::<f32>() / inks.len() as f32, k * 230.0)
}

/// Write the Markdown file with the wide graph, the stub agents and the store that opens it.
///
/// Example: `write_graph(&sandbox, &ws)` -> `ws/README.md` holds one ```g6 block with the plugin.
fn write_graph(sandbox: &Sandbox, workspace: &std::path::Path) {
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
}

/// Launch the app on the preview of the graph and wait for its minimap. With `gpu`, also wait
/// (up to 30 s) for the chart GPU backend to draw the graph: node labels stop being egui text.
/// Returns the harness, the minimap and its mask, and whether the graph is GPU-drawn.
///
/// Example: `open_graph(&sandbox, true)` -> `(gui, 240 x 160 rect, mask, true)` on a GPU machine.
fn open_graph(sandbox: &Sandbox, gpu: bool) -> (Harness<'static, Gui>, Rect, Rect, bool) {
    let mut gui = sandbox.launch_wgpu();
    let md = wait_for(&mut gui, "Md button", 30, |h| find_exact(h, "Md", CENTER));
    click(&mut gui, md.center());
    wait_for(&mut gui, "README in the center", 30, |h| {
        find_exact(h, "Graph 1111", CENTER).or_else(|| find_exact(h, "# Graph 1111", CENTER))
    });
    if find_exact(&gui, "# Graph 1111", CENTER).is_some() {
        chord(&mut gui, Modifiers::ALT, Key::E);
    }
    wait_for(&mut gui, "minimap", 60, |h| rect_of(h, "minimap"));
    settle(&mut gui, 20);
    // The GPU backend compiles its pipelines in the background; until then the graph is CPU-drawn.
    let deadline = Instant::now() + Duration::from_secs(if gpu { 30 } else { 0 });
    let gpu_drawn = loop {
        let drawn = find_exact(&gui, "n0", CENTER).is_none();
        if drawn || Instant::now() >= deadline {
            break drawn;
        }
        settle(&mut gui, 5);
    };
    settle(&mut gui, 5);
    let mini = rect_of(&gui, "minimap").expect("minimap");
    let mask = rect_of(&gui, "minimap viewport").expect("minimap mask");
    (gui, mini, mask, gpu_drawn)
}

/// A wide G6 graph (24 nodes over ~2900 px) with `plugins: [{type: "minimap"}]` in a Markdown
/// file: the thumbnail is 240 x 160 at the graph's right bottom, holds the blue nodes and a mask
/// narrower than the thumbnail; dragging the mask 80 px right moves the mask and pans the graph
/// (the pixels left of the thumbnail change); dragging the thumbnail away from the mask changes
/// nothing. The thumbnail's edges carry the ink G6 paints (1 px scaled by the thumbnail zoom) on
/// the path the environment selects and on the other one, and the two paths agree.
///
/// Example: mask at x 0..88 of the thumbnail, drag +80 -> mask at x 80..168, graph panned right;
/// edge ink ~18 per px on both paths (the CPU path used to paint ~138).
#[test]
fn g6_minimap_plugin_shows_the_graph_and_dragging_its_mask_pans_the_view() {
    let sandbox = Sandbox::new("g6mini");
    let workspace = sandbox.dir("g6mini-ws");
    write_graph(&sandbox, &workspace);
    // This run takes the path the environment selects (`GSDV_CHART_GPU=0`: CPU); the edge check
    // at the end runs the other path too.
    let env_cpu = std::env::var_os("GSDV_CHART_GPU").is_some_and(|v| v == "0");
    let (mut gui, mini, mask, gpu_drawn) = open_graph(&sandbox, !env_cpu);

    // The thumbnail is there without any browsing, at its G6 default size, with the mask inside.
    assert!(
        (mini.width() - 240.0).abs() < 1.0 && (mini.height() - 160.0).abs() < 1.0,
        "minimap size {mini:?}"
    );
    assert!(
        mini.contains_rect(mask) && mask.width() < mini.width() * 0.6 && mask.width() > 4.0,
        "mask {mask:?} inside minimap {mini:?}"
    );

    // Pixels: a white box holding the graph's blue nodes.
    let image = gui.render().expect("wgpu frame");
    let ppp = gui.ctx.pixels_per_point();
    let blue = count(&image, ppp, mini, node_px);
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
    let first_ink = edge_ink(&image, ppp, mini, mask);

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

    // The other path paints the same thumbnail edges: the main view scaled down with its line
    // widths (G6), not the CPU main view's minimum stroke width.
    // SAFETY: the first app is closed and this is the file's only test; no other test thread
    // reads the environment.
    unsafe {
        if env_cpu {
            std::env::remove_var("GSDV_CHART_GPU");
        } else {
            std::env::set_var("GSDV_CHART_GPU", "0");
        }
    }
    let (mut gui, mini, mask, other_gpu) = open_graph(&sandbox, env_cpu);
    let image = gui.render().expect("wgpu frame");
    let other_ink = edge_ink(&image, gui.ctx.pixels_per_point(), mini, mask);
    close(gui);
    let path = |gpu: bool| if gpu { "GPU" } else { "CPU" };
    eprintln!(
        "thumbnail edge ink per px: {} {:.1}, {} {:.1}, G6 {:.1}",
        path(gpu_drawn),
        first_ink.0,
        path(other_gpu),
        other_ink.0,
        first_ink.1,
    );
    for (gpu, (ink, g6)) in [(gpu_drawn, first_ink), (other_gpu, other_ink)] {
        assert!(
            (g6 * 0.5..=g6 * 2.0).contains(&ink),
            "{} thumbnail edge ink {ink:.1} per px, G6 paints {g6:.1}",
            path(gpu)
        );
    }
    let (lo, hi) = (first_ink.0.min(other_ink.0), first_ink.0.max(other_ink.0));
    assert!(
        hi <= lo * 1.35 + 2.0,
        "{} and {} thumbnail edges differ: {:.1} vs {:.1} ink per px",
        path(gpu_drawn),
        path(other_gpu),
        first_ink.0,
        other_ink.0
    );
}
