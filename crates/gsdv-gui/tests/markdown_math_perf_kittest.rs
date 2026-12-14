//! GUI perf gate: a preview with 200 visible inline formulas. Once every formula is typeset and
//! drawn, frames are steady: no texture is created or freed per frame (no re-raster), and the
//! frame time (app `step` + wgpu `render`) is printed as `math-perf: …` for before/after
//! comparison and kept under a loose ceiling.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Key, Modifiers, Shape};
use egui_kittest::Harness;
use serde_json::json;
use std::time::{Duration, Instant};

/// Window x band of the center view.
const CENTER: std::ops::Range<f32> = 340.0..1560.0;

/// The strut character the preview puts in the text for a typeset inline formula.
const STRUT: char = gsdv_gui::math_strut::STRUT_CHAR;

/// Formulas in the document.
const FORMULAS: usize = 200;

/// Frames measured once steady.
const FRAMES: usize = 60;

/// 20 paragraphs of 10 different small formulas each, all on one screen; after typesetting and
/// rasterizing, 60 frames are stepped and rendered.
///
/// Example: steady frames -> `math-perf: step p50 …ms p90 …ms, render p50 …ms p90 …ms`.
#[test]
fn preview_with_200_inline_formulas_keeps_steady_frames() {
    let sandbox = Sandbox::new("mathperf");
    let ws = sandbox.dir("mathperf-ws");
    let mut doc = String::from("# Perf 7777\n\n");
    for p in 0..FORMULAS / 10 {
        doc.push_str(&format!("P{p}:"));
        for f in 0..10 {
            doc.push_str(&format!(" $x_{{{p}}}^{{{f}}}+y$"));
        }
        doc.push_str("\n\n");
    }
    std::fs::write(ws.join("README.md"), doc).unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": ws, "agent_kind": "codex", "agent_id": "mathperf",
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
    wait_for(&mut gui, "200 struts", 240, |h| {
        (strut_count(h) == FORMULAS).then_some(())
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
    assert_eq!(strut_count(&gui), FORMULAS, "all formulas visible");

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
        "math-perf: {FORMULAS} formulas, {textures} textures; step p50 {step50:.2}ms p90 \
         {step90:.2}ms, render p50 {render50:.2}ms p90 {render90:.2}ms"
    );
    assert!(step50 < 50.0, "steady step p50 {step50:.2} ms");
    close(gui);
}

/// Strut glyphs painted in the center view. Example: 20 visible paragraphs of 10 -> 200.
fn strut_count(h: &Harness<'static, Gui>) -> usize {
    let mut count = 0;
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut |shape| {
            if let Shape::Text(text) = shape {
                for row in &text.galley.rows {
                    count += row
                        .glyphs
                        .iter()
                        .filter(|g| g.chr == STRUT && CENTER.contains(&(text.pos.x + g.pos.x)))
                        .count();
                }
            }
        });
    }
    count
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
