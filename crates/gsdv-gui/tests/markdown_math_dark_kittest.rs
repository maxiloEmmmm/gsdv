//! GUI E2E: in dark mode, text-colored formula layers follow the (light) text color, so formula
//! ink is brighter than the dark background. Rendered through wgpu with the system font fallback.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Key, Modifiers, Rect, Shape, TextureId};
use egui_kittest::Harness;
use serde_json::json;

/// Window x band of the center view.
const CENTER: std::ops::Range<f32> = 340.0..1560.0;

/// The strut character the preview puts in the text for a typeset inline formula.
const STRUT: char = gsdv_gui::math_strut::STRUT_CHAR;

/// `a $x^2$ b` in the dark theme: the formula texture is tinted with the text color of `a`, and
/// its brightest rendered pixel is clearly lighter than the background beside it.
///
/// Example: dark background ~(30,30,30), `x²` ink ~(220,220,220).
#[test]
fn dark_mode_formula_ink_follows_the_text_color() {
    let sandbox = Sandbox::new("mathdark");
    let ws = sandbox.dir("mathdark-ws");
    std::fs::write(ws.join("README.md"), "# Dark 7777\n\na $x^2$ b\n").unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "dark", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": ws, "agent_kind": "codex", "agent_id": "mathdark",
                        "selected_file": "README.md"}]
    }));

    let mut gui = sandbox.launch_wgpu_system_fonts();
    let md = wait_for(&mut gui, "Md button", 30, |h| find_exact(h, "Md", CENTER));
    click(&mut gui, md.center());
    wait_for(&mut gui, "README in the center", 30, |h| {
        find(h, "Dark 7777")
    });
    if find_exact(&gui, "# Dark 7777", CENTER).is_some() {
        chord(&mut gui, Modifiers::ALT, Key::E);
    }
    let (strut, text_color, image, tint) = wait_for(&mut gui, "x^2 drawn", 240, |h| {
        let (strut, color) = strut(h)?;
        let (image, tint) = image_in(h, strut)?;
        Some((strut, color, image, tint))
    });
    assert_eq!(tint, text_color, "formula tinted with the text color");

    let frame = gui.render().expect("wgpu frame");
    let ppp = gui.ctx.pixels_per_point();
    let luminance = |x: f32, y: f32| {
        let [r, g, b, _] = frame.get_pixel((x * ppp) as u32, (y * ppp) as u32).0;
        0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)
    };
    let background = luminance(strut.left() - 3.0, strut.top() + 1.0);
    let mut brightest: f32 = 0.0;
    let mut y = image.top();
    while y < image.bottom() {
        let mut x = image.left();
        while x < image.right() {
            brightest = brightest.max(luminance(x, y));
            x += 1.0 / ppp;
        }
        y += 1.0 / ppp;
    }
    assert!(
        brightest > background + 80.0,
        "formula ink {brightest} vs background {background}"
    );
    close(gui);
}

/// The strut of the `a … b` paragraph and the color of its `a `.
///
/// Example: `a $x^2$ b` -> the strut rect and the dark theme's text color.
fn strut(h: &Harness<'static, Gui>) -> Option<(Rect, egui::Color32)> {
    let mut out = None;
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut |shape| {
            let Shape::Text(text) = shape else {
                return;
            };
            let galley = &text.galley;
            if out.is_some() || !galley.job.text.starts_with("a ") {
                return;
            }
            let color = galley.job.sections.first().map(|s| s.format.color);
            out = galley.rows.iter().find_map(|row| {
                let glyph = row.glyphs.iter().find(|glyph| glyph.chr == STRUT)?;
                let min = text.pos + row.pos.to_vec2() + egui::vec2(glyph.pos.x, 0.0);
                let rect = Rect::from_min_size(min, egui::vec2(glyph.advance_width, row.size.y));
                Some((rect, color?))
            });
        });
    }
    out
}

/// The formula texture inside `strut` and its tint. Example: the strut of `x^2` -> one quad.
fn image_in(h: &Harness<'static, Gui>, strut: Rect) -> Option<(Rect, egui::Color32)> {
    let mut out = None;
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut |shape| {
            let Shape::Mesh(mesh) = shape else {
                return;
            };
            if mesh.texture_id == TextureId::default() || mesh.vertices.len() != 4 {
                return;
            }
            let rect = mesh.vertices.iter().fold(Rect::NOTHING, |r, v| {
                r.union(Rect::from_min_max(v.pos, v.pos))
            });
            if strut.expand(2.0).contains_rect(rect) {
                out = Some((rect, mesh.vertices[0].color));
            }
        });
    }
    out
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
