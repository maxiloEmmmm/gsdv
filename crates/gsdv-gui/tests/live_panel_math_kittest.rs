//! GUI E2E: formulas in Live Panel md blocks are typeset by TeX as one document per panel (blocks
//! in panel order), so a `\newcommand` in one block holds in a later block; a ```` ```tikz ````
//! block is typeset too (the panel's TikZ document), and a ```` ```typst ```` block is compiled by
//! the `gsdv-typst` sidecar. Rendered through wgpu, with eframe's system font fallback installed as
//! in the real window.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Color32, Rect, Shape, TextureId};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

/// The strut character the preview puts in the text for a typeset inline formula.
const STRUT: char = gsdv_gui::math_strut::STRUT_CHAR;

/// Source of the formula in block 3 that needs block 1's `\R`.
const USES: &str = "f:\\R\\to\\R";

/// Open a panel of three md blocks (block 1 defines `\R`, block 2 has its own formula, block 3
/// uses `\R`) plus a streamed block, then edit, remove and stream over the panel protocol:
/// - block 3 typesets: its paragraph holds a strut and its source is not painted in the danger
///   color; the strut holds the formula texture, whose rendered pixels carry dark glyph ink;
/// - `set` on block 1 (`\R` becomes `\mathbb{R}^2`) re-typesets block 3: its strut gets wider;
/// - `remove` of block 1 makes block 3 an error: its source in the danger color, no strut;
/// - a formula streamed by `set` shows its unfinished source muted with `…`, then the formula;
/// - a ```` ```tikz ```` md block gets its typeset picture area (TikZ thread, panel target), drawn
///   with dark ink.
/// - a ```` ```typst ```` md block gets its compiled area (gsdv-typst sidecar, panel target) on a paper card,
///   drawn with dark ink.
///
/// Example: `$f:\R\to\R$` after `$\newcommand{\R}{\mathbb{R}}$` -> a strut in `Uses 3333 …`.
#[test]
fn live_panel_typesets_formulas_as_one_document_per_panel() {
    let built = typst_sidecar();
    let sandbox = Sandbox::new("panelmath");
    sandbox.install_typst(&built);
    let workspace = sandbox.dir("panelmath-ws");
    let stub = "#!/bin/sh\nprintf 'MATH AGENT READY\\r\\n'\nexec cat >/dev/null\n";
    sandbox.stub("codex", stub);
    sandbox.stub("claude", stub);
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": workspace, "agent_kind": "codex", "agent_id": "panel-math"}]
    }));

    let mut gui = sandbox.launch_wgpu_system_fonts();
    wait_for(&mut gui, "stub agent ready", 30, |h| {
        find(h, "MATH AGENT READY")
    });
    let endpoint = sandbox.hook_endpoint();
    wait_for(&mut gui, "hook socket", 20, |_| {
        endpoint.exists().then_some(())
    });

    let layout = json!({"op": "layout", "title": "Formulas", "layout": "right", "blocks": [
        {"id": "defs", "type": "md", "text": "Definitions 1111 $\\newcommand{\\R}{\\mathbb{R}}$ done"},
        {"id": "middle", "type": "md", "text": "Middle 2222 $a+b$ here"},
        {"id": "uses", "type": "md", "text": format!("Uses 3333 ${USES}$ here")},
        {"id": "stream", "type": "md", "text": "Streamed 4444 $\\left( x$ tail"},
        {"id": "pic", "type": "md",
         "text": "Picture 5555\n\n```tikz\n\\fill (0,0) rectangle (1,1);\n```\n"},
        {"id": "typ", "type": "md",
         "text": "Typst 6666\n\n```typst\n#rect(width: 1cm, height: 1cm, fill: black)\n```\n"}]});
    send(&mut gui, &sandbox, layout);

    // 1. Block 3 typesets with block 1's definition (the first formula builds the LaTeX format).
    let before = wait_for(&mut gui, "block 3 typeset", 240, |h| {
        strut_in(h, "Uses 3333")
    });
    assert!(
        source_color(&gui, USES).is_none(),
        "block 3 source still painted"
    );
    assert!(
        strut_in(&gui, "Middle 2222").is_some(),
        "block 2 typesets too"
    );
    let texture = wait_for(&mut gui, "block 3 formula texture", 30, |h| {
        let strut = strut_in(h, "Uses 3333")?;
        image_in(h, strut)
    });
    let image = gui.render().expect("wgpu frame");
    let ppp = gui.ctx.pixels_per_point();
    let mut ink = 0;
    for y in (texture.top() * ppp) as u32..(texture.bottom() * ppp) as u32 {
        for x in (texture.left() * ppp) as u32..(texture.right() * ppp) as u32 {
            let [r, g, b, _] = image.get_pixel(x, y).0;
            if u32::from(r) + u32::from(g) + u32::from(b) < 3 * 100 {
                ink += 1;
            }
        }
    }
    assert!(
        ink > 20,
        "block 3 formula has glyph ink: {ink} dark px in {texture:?}"
    );

    // 2. A streamed formula: unfinished -> muted source with `…`; finished -> the formula.
    let unfinished = wait_for(&mut gui, "unfinished streamed formula", 30, |h| {
        source_color(h, "\\left( x…")
    });
    let body = source_color(&gui, "Streamed 4444 ").expect("body text of the streamed block");
    assert_ne!(unfinished, body, "unfinished source is muted");
    send(
        &mut gui,
        &sandbox,
        json!({"op": "set", "id": "stream", "text": "Streamed 4444 $\\left( x \\right)$ tail"}),
    );
    wait_for(&mut gui, "streamed formula typeset", 30, |h| {
        strut_in(h, "Streamed 4444")
    });

    // The TikZ block: one picture area of 1 cm (a filled square), at body scale (1.5).
    let picture = wait_for(&mut gui, "panel TikZ picture", 240, |h| {
        h.query_by_label("TikZ picture").map(|node| node.rect())
    });
    assert!(
        (picture.width() - 42.7).abs() < 1.0 && (picture.height() - 42.7).abs() < 1.0,
        "panel picture area {picture:?}"
    );
    assert!(
        find(&gui, "\\fill").is_none(),
        "the typeset TikZ block shows no source"
    );
    let drawn = wait_for(&mut gui, "panel TikZ texture", 30, |h| image_in(h, picture));
    let image = gui.render().expect("wgpu frame");
    let ppp = gui.ctx.pixels_per_point();
    let mut ink = 0;
    for y in (drawn.top() * ppp) as u32..(drawn.bottom() * ppp) as u32 {
        for x in (drawn.left() * ppp) as u32..(drawn.right() * ppp) as u32 {
            let [r, g, b, _] = image.get_pixel(x, y).0;
            if u32::from(r) + u32::from(g) + u32::from(b) < 3 * 100 {
                ink += 1;
            }
        }
    }
    assert!(
        ink > 1000,
        "panel picture has ink: {ink} dark px in {drawn:?}"
    );

    // The Typst block: one area of 1 cm (a black square), at body scale (1.5), with its ink.
    let figure = wait_for(&mut gui, "panel Typst figure", 240, |h| {
        h.query_by_label("Typst figure").map(|node| node.rect())
    });
    assert!(
        (figure.width() - 42.5).abs() < 1.0 && (figure.height() - 42.5).abs() < 1.0,
        "panel Typst area {figure:?}"
    );
    assert!(
        find(&gui, "#rect").is_none(),
        "the compiled Typst block shows no source"
    );
    let drawn = wait_for(&mut gui, "panel Typst texture", 30, |h| image_in(h, figure));
    let image = gui.render().expect("wgpu frame");
    let mut ink = 0;
    for y in (drawn.top() * ppp) as u32..(drawn.bottom() * ppp) as u32 {
        for x in (drawn.left() * ppp) as u32..(drawn.right() * ppp) as u32 {
            let [r, g, b, _] = image.get_pixel(x, y).0;
            if u32::from(r) + u32::from(g) + u32::from(b) < 3 * 100 {
                ink += 1;
            }
        }
    }
    assert!(
        ink > 1000,
        "panel Typst block has ink: {ink} dark px in {drawn:?}"
    );

    // 3. `set` on block 1: `\R` now has a superscript, block 3 is typeset again and wider.
    send(
        &mut gui,
        &sandbox,
        json!({"op": "set", "id": "defs",
               "text": "Definitions 1111 $\\newcommand{\\R}{\\mathbb{R}^2}$ done"}),
    );
    let after = wait_for(&mut gui, "block 3 re-typeset", 30, |h| {
        strut_in(h, "Uses 3333").filter(|strut| strut.width() > before.width() + 1.0)
    });
    assert!(after.width() > before.width());

    // 4. `remove` of block 1: `\R` is undefined in block 3.
    send(&mut gui, &sandbox, json!({"op": "remove", "id": "defs"}));
    let wrong = wait_for(&mut gui, "block 3 error", 30, |h| {
        source_color(h, USES).filter(|_| find(h, "Definitions 1111").is_none())
    });
    assert!(
        wrong.r() > wrong.g() + 60 && wrong.r() > wrong.b() + 60,
        "block 3 source in the danger color: {wrong:?}"
    );
    assert!(
        strut_in(&gui, "Uses 3333").is_none(),
        "block 3 still has a strut"
    );
    assert!(
        strut_in(&gui, "Middle 2222").is_some(),
        "block 2 keeps its formula"
    );
    close(gui);
}

/// Send one panel event as `gsdv panel` does (the client blocks on acks, so it runs beside the
/// frames) and wait for its outcome.
///
/// Example: `send(&mut gui, &sandbox, json!({"op": "remove", "id": "defs"}))`.
fn send(gui: &mut Harness<'static, Gui>, sandbox: &Sandbox, event: Value) {
    let socket = sandbox.hook_endpoint().display().to_string();
    let sender = std::thread::spawn(move || {
        gsdv_core::panel::client::send_oneshot(&socket, "math", &[event])
            .map(|_| ())
            .map_err(|error| error.to_string())
    });
    wait_for(gui, "panel event acknowledged", 30, |_| {
        sender.is_finished().then_some(())
    });
    sender
        .join()
        .expect("panel client")
        .expect("panel event sent");
}

/// Screen rect of the first strut in the painted paragraph containing `needle`.
///
/// Example: `strut_in(&h, "Uses 3333")` -> the room left for `f:\R\to\R`.
fn strut_in(h: &Harness<'static, Gui>, needle: &str) -> Option<Rect> {
    let mut out = None;
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut |shape| {
            let Shape::Text(text) = shape else {
                return;
            };
            let galley = &text.galley;
            if out.is_some() || !galley.job.text.contains(needle) {
                return;
            }
            out = galley.rows.iter().find_map(|row| {
                let glyph = row.glyphs.iter().find(|glyph| glyph.chr == STRUT)?;
                let min = text.pos + row.pos.to_vec2() + egui::vec2(glyph.pos.x, 0.0);
                Some(Rect::from_min_size(
                    min,
                    egui::vec2(glyph.advance_width, row.size.y),
                ))
            });
        });
    }
    out
}

/// Screen rect of the formula texture (a textured quad other than the font atlas) inside
/// `strut` (2 px tolerance: ink widened to whole pixels around a snapped baseline).
///
/// Example: `image_in(&h, strut)` -> the rect of `f:\R\to\R`'s texture.
fn image_in(h: &Harness<'static, Gui>, strut: Rect) -> Option<Rect> {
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
                out = Some(rect);
            }
        });
    }
    out
}

/// Color of the painted text run that is exactly `needle`. Example: `"\\left( x…"` -> muted.
fn source_color(h: &Harness<'static, Gui>, needle: &str) -> Option<Color32> {
    let mut out = None;
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut |shape| {
            if let Shape::Text(text) = shape {
                let job = &text.galley.job;
                for section in &job.sections {
                    let range = section.byte_range.start.0..section.byte_range.end.0;
                    if out.is_none() && job.text[range] == *needle {
                        out = Some(section.format.color);
                    }
                }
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
