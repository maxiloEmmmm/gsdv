//! GUI perf gate: a preview with 20 visible ```` ```tikz ```` pictures. Once every picture is
//! typeset and drawn, frames are steady: no texture is created or freed per frame (no re-raster),
//! and the frame time (app `step` + wgpu `render`) is printed as `tikz-perf: …` and kept under a
//! loose ceiling.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Key, Modifiers, Rect, Shape, TextureId};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use std::time::{Duration, Instant};

/// Window x band of the center view.
const CENTER: std::ops::Range<f32> = 340.0..1560.0;

/// Pictures in the document.
const PICTURES: usize = 20;

/// Frames measured once steady.
const FRAMES: usize = 60;

/// 20 different short pictures (a slanted line each), all on one screen; after typesetting and
/// rasterizing, 60 frames are stepped and rendered.
///
/// Example: steady frames -> `tikz-perf: 20 pictures, … textures; step p50 …ms …`.
#[test]
fn preview_with_20_pictures_keeps_steady_frames() {
    let sandbox = Sandbox::new("tikzperf");
    let ws = sandbox.dir("tikzperf-ws");
    let mut doc = String::from("# Perf 7777\n\n");
    for k in 1..=PICTURES {
        doc.push_str(&format!(
            "```tikz\n\\draw[blue] (0,0) -- ({:.1},0.1);\n```\n\n",
            0.5 + 0.1 * k as f32
        ));
    }
    std::fs::write(ws.join("README.md"), doc).unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": ws, "agent_kind": "codex", "agent_id": "tikzperf",
                        "selected_file": "README.md"}]
    }));

    let mut gui = sandbox.launch_wgpu_system_fonts();
    let md = wait_for(&mut gui, "Md button", 30, |h| find_exact(h, "Md", CENTER));
    click(&mut gui, md.center());
    wait_for(&mut gui, "README in the center", 30, |h| {
        find(h, "Perf 7777")
    });
    if find_exact(&gui, "# Perf 7777", CENTER).is_some() {
        chord(&mut gui, Modifiers::ALT, Key::E);
    }
    wait_for(&mut gui, "20 pictures drawn", 240, |h| {
        (drawn(h) == PICTURES).then_some(())
    });
    // Rasters land over a few frames; steady = no texture change for 20 frames in a row.
    let mut quiet = 0;
    let deadline = Instant::now() + Duration::from_secs(60);
    while quiet < 20 {
        assert!(Instant::now() < deadline, "textures never settled");
        gui.step();
        let delta = &gui.output().textures_delta;
        if delta.set.is_empty() && delta.free.is_empty() {
            quiet += 1;
        } else {
            quiet = 0;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(drawn(&gui), PICTURES, "all pictures visible and drawn");

    let textures = gui.ctx.tex_manager().read().num_allocated();
    let mut step_ms = Vec::with_capacity(FRAMES);
    let mut render_ms = Vec::with_capacity(FRAMES);
    for _ in 0..FRAMES {
        // Past the frame gate, so `step` measures work, not waiting.
        std::thread::sleep(Duration::from_millis(40));
        let started = Instant::now();
        gui.step();
        step_ms.push(started.elapsed().as_secs_f64() * 1e3);
        let delta = &gui.output().textures_delta;
        assert!(
            delta.set.is_empty() && delta.free.is_empty(),
            "steady frame changed textures (re-raster)"
        );
        let started = Instant::now();
        gui.render().expect("wgpu frame");
        render_ms.push(started.elapsed().as_secs_f64() * 1e3);
    }
    assert_eq!(
        gui.ctx.tex_manager().read().num_allocated(),
        textures,
        "texture count stable"
    );
    let (step50, step90) = percentiles(&mut step_ms);
    let (render50, render90) = percentiles(&mut render_ms);
    eprintln!(
        "tikz-perf: {PICTURES} pictures, {textures} textures; step p50 {step50:.2}ms p90 \
         {step90:.2}ms, render p50 {render50:.2}ms p90 {render90:.2}ms"
    );
    assert!(step50 < 50.0, "steady step p50 {step50:.2} ms");
    close(gui);
}

/// Pictures whose area is on screen and holds a texture. Example: all 20 drawn -> 20.
fn drawn(h: &Harness<'static, Gui>) -> usize {
    let mut textures = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut |shape| {
            if let Shape::Mesh(mesh) = shape
                && mesh.texture_id != TextureId::default()
                && mesh.vertices.len() == 4
            {
                textures.push(mesh.vertices.iter().fold(Rect::NOTHING, |r, v| {
                    r.union(Rect::from_min_max(v.pos, v.pos))
                }));
            }
        });
    }
    h.query_all_by_label("TikZ picture")
        .map(|node| node.rect())
        .filter(|area| area.bottom() < 980.0)
        .filter(|area| textures.iter().any(|t| area.expand(2.0).contains_rect(*t)))
        .count()
}

/// p50 and p90 of `values` (sorted in place). Example: `[1..=10]` -> `(6, 10)`.
fn percentiles(values: &mut [f64]) -> (f64, f64) {
    values.sort_by(f64::total_cmp);
    let at = |q: f64| values[((values.len() - 1) as f64 * q).round() as usize];
    (at(0.5), at(0.9))
}

/// Visit every shape, nested ones included. Example: `Shape::Vec([a, b])` -> `a`, `b`.
fn visit(shape: &Shape, f: &mut impl FnMut(&Shape)) {
    match shape {
        Shape::Vec(shapes) => {
            for shape in shapes {
                visit(shape, f);
            }
        }
        shape => f(shape),
    }
}
