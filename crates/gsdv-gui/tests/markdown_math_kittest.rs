//! GUI E2E: formulas in the Markdown preview are typeset by TeX (texmath), rasterized from the
//! Computer Modern Type 1 outlines (texpaint) into textures and drawn in place. Rendered through
//! wgpu, with eframe's system font fallback installed as in the real window.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{
    Color32, Event, Key, Modifiers, OutputCommand, Pos2, Rect, Shape, TextureId, Vec2,
    epaint::text::Galley,
};
use egui_kittest::Harness;
use serde_json::json;
use std::borrow::Cow;
use std::sync::Arc;

/// Window x band of the center view.
const CENTER: std::ops::Range<f32> = 340.0..1560.0;

/// The strut character the preview puts in the text for a typeset inline formula.
const STRUT: char = gsdv_gui::math_strut::STRUT_CHAR;

/// Body text size of the preview; formulas scale by `size / 10` per TeX pt.
const BODY_SIZE: f64 = 15.0;

/// A document with an inline formula, a display formula, an unfinished and a wrong formula, text
/// after them, a `\colorbox` block, and a long CJK paragraph with an inline fraction:
/// - `a $x^2$ b`: the formula texture lies inside the strut the text leaves for it, its reference
///   point sits on the text's baseline (±1 px), and its pixels equal texpaint's coverage of the
///   same box at the same pixels-per-point, tinted with the text color (±1 per channel);
/// - hovering `x^2` shows its source, clicking it copies `$x^2$`;
/// - `$$\int_0^1 f$$`: its own block, centered in the preview (±2 px);
/// - `$\frac{a}{$` is no formula and stays text; `$\left( x$` (unfinished) shows its source muted
///   with `…`; `$x \undefinedcs y$` shows its source in the danger color with TeX's message on
///   hover; the paragraph after them is still there;
/// - `\colorbox{yellow}{$a$}`: a yellow rectangle with a dark `a` (explicit colors as painted);
/// - the CJK paragraph wraps over several rows and its fraction is drawn inside its strut;
/// - at pixels-per-point 2 (Retina) and 1.5 `x^2` is re-rastered and pixel-exact again;
/// - switching to the dark theme never paints a frame without `x^2` (the old texture stays until
///   the new one lands) and ends with the formula in the dark text color.
///
/// Example: `a $x^2$ b` -> `a`, the `x²` texture, `b` on one baseline.
#[test]
fn preview_typesets_inline_and_display_formulas_in_place() {
    let sandbox = Sandbox::new("math");
    let ws = sandbox.dir("math-ws");
    let cjk = "这是一段用来测试折行的中文段落，".repeat(6);
    std::fs::write(
        ws.join("README.md"),
        format!(
            "# Formulas 7777\n\na $x^2$ b\n\n$$\\int_0^1 f$$\n\n$\\frac{{a}}{{$\n\nopen $\\left( x$ end\n\n\
             wrong $x \\undefinedcs y$ here\n\ntail after errors 8888\n\n\
             ```math\n\\colorbox{{yellow}}{{$a$}}\n```\n\nafter the box 9999\n\n\
             {cjk}其中比值 $\\frac{{a}}{{b}}$ 出现在中间，{cjk}\n"
        ),
    )
    .unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": ws, "agent_kind": "codex", "agent_id": "math",
                        "selected_file": "README.md"}]
    }));

    let mut gui = sandbox.launch_wgpu_system_fonts();
    let md = wait_for(&mut gui, "Md button", 30, |h| find_exact(h, "Md", CENTER));
    click(&mut gui, md.center());
    wait_for(&mut gui, "README in the center", 30, |h| {
        find(h, "Formulas 7777")
    });
    if find_exact(&gui, "# Formulas 7777", CENTER).is_some() {
        chord(&mut gui, Modifiers::ALT, Key::E);
    }
    // The first formula needs the LaTeX format built in memory from the embedded sources; its
    // texture follows a few frames later.
    let inline = wait_for(&mut gui, "x^2 drawn", 240, |h| {
        let strut = struts(h).into_iter().find(|s| s.text.starts_with("a "))?;
        (images_in(h, strut.rect).len() == 1).then_some(strut)
    });
    // 1–2. Inline: one texture inside the strut, its reference point on the baseline of `a`, its
    // pixels texpaint's coverage tinted with the text color.
    let x2_box = reference_box("x^2");
    let x2 = check_x2_pixels(&mut gui, &x2_box);
    let ppp = gui.ctx.pixels_per_point();

    // 3. Hover shows the source; a click copies it with its delimiters.
    gui.event(Event::PointerMoved(x2.rect.center()));
    wait_for(&mut gui, "formula tooltip", 10, |h| {
        find(h, "click to copy")
    });
    assert!(
        find_exact(&gui, "x^2", 0.0..1560.0).is_some(),
        "tooltip shows the source"
    );
    click(&mut gui, x2.rect.center());
    let copied: Vec<&String> = gui
        .output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            OutputCommand::CopyText(text) => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(copied, [&"$x^2$".to_string()], "click copies the formula");
    gui.event(Event::PointerMoved(Pos2::new(5.0, 900.0)));
    settle(&mut gui, 3);

    // 4. Display: its own block between `a x^2 b` and the next paragraph, centered.
    let below = find(&gui, "$\\frac{a}{$").expect("unbalanced `$` text after the display");
    let display: Vec<Rect> = formula_images(&gui)
        .into_iter()
        .map(|i| i.rect)
        .filter(|r| r.top() > inline.rect.bottom() && r.bottom() < below.top())
        .collect();
    assert_eq!(display.len(), 1, "display formula drawn: {display:?}");
    let column_center = inline.origin.x + inline.wrap_width / 2.0;
    assert!(
        (display[0].center().x - column_center).abs() <= 2.0,
        "display ink center {} vs column center {column_center}: column from {} wide {}",
        display[0].center().x,
        inline.origin.x,
        inline.wrap_width
    );

    // 5. Unfinished: muted source with `…`; wrong: danger-colored source with TeX's message on
    // hover; the text after them is not lost.
    let sections = colored_sections(&gui);
    let color_of = |needle: &str| {
        sections
            .iter()
            .find(|(text, _)| text == needle)
            .map(|(_, color)| *color)
    };
    let body = color_of("a ").expect("body text color");
    let unfinished = color_of("\\left( x…").expect("unfinished source with an ellipsis");
    let wrong = color_of("x \\undefinedcs y").expect("wrong formula source");
    assert_ne!(unfinished, body, "unfinished source is muted");
    assert!(
        wrong.r() > wrong.g() + 60 && wrong.r() > wrong.b() + 60,
        "wrong source in the danger color: {wrong:?}"
    );
    assert!(find(&gui, "tail after errors 8888").is_some());
    let wrong_rect = find(&gui, "x \\undefinedcs y").expect("wrong source painted");
    gui.event(Event::PointerMoved(wrong_rect.center()));
    wait_for(&mut gui, "error tooltip", 10, |h| {
        find(h, "Undefined control sequence")
    });
    gui.event(Event::PointerMoved(Pos2::new(5.0, 900.0)));

    // 6. `\colorbox{yellow}{$a$}`: two explicit-color layers (yellow box, black `a`), untinted.
    let (tail, after_box) = (
        find(&gui, "tail after errors 8888").unwrap(),
        find(&gui, "after the box 9999").expect("text after the colorbox"),
    );
    let boxed: Vec<FormulaImage> = wait_for(&mut gui, "colorbox drawn", 20, |h| {
        let boxed: Vec<FormulaImage> = formula_images(h)
            .into_iter()
            .filter(|i| i.rect.top() > tail.bottom() && i.rect.bottom() < after_box.top())
            .collect();
        (boxed.len() == 2).then_some(boxed)
    });
    assert!(
        boxed.iter().all(|i| i.tint == Color32::WHITE),
        "explicit colors are not tinted"
    );
    let image = gui.render().expect("wgpu frame");
    // Opt-in screenshot of the whole preview for reviews: `GSDV_MATH_SHOT=/tmp/math.png`.
    if let Some(path) = std::env::var_os("GSDV_MATH_SHOT") {
        image.save(path).expect("screenshot saved");
    }
    let area = boxed[0].rect.union(boxed[1].rect);
    let (mut yellow, mut dark) = (0, 0);
    for y in (area.top() * ppp) as u32..(area.bottom() * ppp) as u32 {
        for x in (area.left() * ppp) as u32..(area.right() * ppp) as u32 {
            let [r, g, b, _] = image.get_pixel(x, y).0;
            if r > 230 && g > 230 && b < 40 {
                yellow += 1;
            }
            if u32::from(r) + u32::from(g) + u32::from(b) < 300 {
                dark += 1;
            }
        }
    }
    assert!(yellow > 100, "yellow box: {yellow} px");
    assert!(dark > 8, "dark glyph on it: {dark} px");

    // 7. The CJK paragraph wraps; its fraction sits in its strut.
    let cjk_strut = wait_for(&mut gui, "CJK fraction drawn", 20, |h| {
        let strut = struts(h)
            .into_iter()
            .find(|s| s.text.contains("其中比值"))?;
        (!images_in(h, strut.rect).is_empty()).then_some(strut)
    });
    assert!(
        cjk_strut.rows >= 2,
        "CJK paragraph wraps: {} rows",
        cjk_strut.rows
    );

    // 8. Retina and fractional scales: re-rastered at the new pixels-per-point (the old texture
    // stays on screen meanwhile), pixel-exact against texpaint again.
    gui.event(Event::PointerMoved(Pos2::new(5.0, 900.0)));
    for scale in [2.0, 1.5] {
        gui.set_pixels_per_point(scale);
        step_keeping_ink(&mut gui, &format!("ppp {scale}"));
        check_x2_pixels(&mut gui, &x2_box);
    }
    gui.set_pixels_per_point(1.0);
    step_keeping_ink(&mut gui, "ppp 1");

    // 9. Theme switch: every frame keeps ink for the rendered formula (the light texture until the
    // dark one lands), and the formula ends tinted with the dark theme's text color.
    let light_tint = images_in(&gui, x2_strut(&gui).rect).remove(0).tint;
    click(&mut gui, Pos2::new(22.0, 16.0));
    // With the agent running, the app asks first ("Switch theme?").
    let confirm = wait_for(&mut gui, "theme switch or its confirmation", 10, |h| {
        if h.ctx.global_style().visuals.dark_mode {
            return Some(None);
        }
        find_exact(h, "Switch", 0.0..1560.0).map(Some)
    });
    if let Some(switch) = confirm {
        click(&mut gui, switch.center());
    }
    assert!(
        !images_in(&gui, x2_strut(&gui).rect).is_empty(),
        "the frame that switched the theme has no ink for x^2"
    );
    step_keeping_ink(&mut gui, "theme switch");
    let dark_tint = images_in(&gui, x2_strut(&gui).rect).remove(0).tint;
    assert_ne!(dark_tint, light_tint, "formula follows the dark text color");
    assert!(
        gui.ctx.global_style().visuals.dark_mode,
        "the theme switched to dark"
    );
    close(gui);
}

/// The box texmath gives `source` typeset alone, inline (the first formula of the test
/// document, so the app's box is the same).
///
/// Example: `reference_box("x^2")` -> the box of `x²`.
fn reference_box(source: &str) -> texmath::MathBox {
    let snapshot = Arc::new(texbundle::snapshot().expect("embedded LaTeX"));
    texmath::Engine::new(snapshot)
        .typeset(source, texmath::Mode::Inline)
        .expect("typeset")
}

/// texpaint's coverage of `mbox` at the preview's body scale and `ppp`: what the app's texture is
/// made from.
///
/// Example: `reference_coverage(&x2, 2.0)` -> one ~28×27 px image.
fn reference_coverage(mbox: &texmath::MathBox, ppp: f32) -> texpaint::Coverage {
    let fonts = texpaint::FontStore::new(|tfm| texbundle::pfb(tfm).map(Cow::Borrowed));
    let mut painting = texpaint::render(
        &mbox.draw_list(),
        mbox,
        &fonts,
        BODY_SIZE / 10.0 * f64::from(ppp) / 65536.0,
        1 << 24,
    )
    .expect("small formula");
    assert_eq!(painting.layers.len(), 1, "one text-colored layer");
    painting.layers.remove(0).coverage
}

/// The strut of the `a $x^2$ b` paragraph. Example: -> its `StrutAt`.
fn x2_strut(h: &Harness<'static, Gui>) -> StrutAt {
    struts(h)
        .into_iter()
        .find(|s| s.text.starts_with("a "))
        .expect("x^2 strut")
}

/// At the harness's current pixels-per-point: the `x^2` texture lies in its strut with its
/// reference point on the text baseline (±1 px), has texpaint's image size, and every pixel of
/// the rendered frame equals texpaint's coverage through egui's transfer function, tinted, over
/// the background (±1 per channel). Returns the texture.
///
/// Example: ppp 2 -> `math-pixels: x^2 28x27 px at ppp 2, max channel diff 0`.
fn check_x2_pixels(gui: &mut Harness<'static, Gui>, mbox: &texmath::MathBox) -> FormulaImage {
    let ppp = gui.ctx.pixels_per_point();
    let inline = x2_strut(gui);
    let mut images = images_in(gui, inline.rect);
    assert_eq!(images.len(), 1, "one x^2 texture at ppp {ppp}");
    let x2 = images.remove(0);
    let reference = reference_coverage(mbox, ppp);
    let a_baseline = inline.baseline_of('a').expect("glyph a");
    let painted_origin =
        x2.rect.min + Vec2::new(reference.origin.0 as f32, reference.origin.1 as f32) / ppp;
    assert!(
        (painted_origin.y - a_baseline).abs() <= 1.0,
        "ppp {ppp}: x^2 baseline {} vs text baseline {a_baseline}",
        painted_origin.y
    );
    assert!(
        (painted_origin.x - inline.rect.left()).abs() <= 1.0,
        "ppp {ppp}: x^2 starts at its strut: {} vs {}",
        painted_origin.x,
        inline.rect.left()
    );
    assert!(
        inline.baseline_of('b') == Some(a_baseline),
        "a and b share the row baseline"
    );
    assert_eq!(
        (
            (x2.rect.width() * ppp).round() as u32,
            (x2.rect.height() * ppp).round() as u32
        ),
        (reference.width, reference.height),
        "ppp {ppp}: texture is texpaint's image size"
    );
    let image = gui.render().expect("wgpu frame");
    let transfer = gui
        .ctx
        .global_style()
        .visuals
        .text_options
        .color_transfer_function;
    let left = (x2.rect.left() * ppp).round() as u32;
    let top = (x2.rect.top() * ppp).round() as u32;
    let blank = (0..reference.alpha.len())
        .find(|&i| reference.alpha[i] == 0)
        .expect("a blank pixel in the crop");
    let pixel = |i: usize| {
        image
            .get_pixel(
                left + (i as u32 % reference.width),
                top + (i as u32 / reference.width),
            )
            .0
    };
    let bg = pixel(blank);
    let mut worst = 0u8;
    for (i, &coverage) in reference.alpha.iter().enumerate() {
        let a = transfer
            .to_atlas_color(Color32::from_white_alpha(coverage))
            .a() as f32
            / 255.0;
        let got = pixel(i);
        for c in 0..3 {
            let tint = x2.tint.to_array()[c] as f32;
            let want = (tint * a + bg[c] as f32 * (1.0 - a)).round();
            worst = worst.max((got[c] as f32 - want).abs() as u8);
        }
    }
    eprintln!(
        "math-pixels: x^2 {}x{} px at ppp {ppp}, max channel diff {worst}",
        reference.width, reference.height
    );
    assert!(
        worst <= 1,
        "ppp {ppp}: x^2 pixels differ from texpaint's by up to {worst}"
    );
    x2
}

/// Step frames until no texture is created or freed for 20 frames in a row, asserting that every
/// frame paints a texture in the `x^2` strut (no blank frame while a re-raster is in flight).
///
/// Example: after a theme switch -> the light texture, then the dark one; never nothing.
fn step_keeping_ink(gui: &mut Harness<'static, Gui>, what: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let (mut quiet, mut frames) = (0, 0);
    while quiet < 20 {
        assert!(
            std::time::Instant::now() < deadline,
            "{what}: textures never settled"
        );
        gui.step();
        frames += 1;
        let strut = x2_strut(gui);
        assert!(
            !images_in(gui, strut.rect).is_empty(),
            "{what}: frame {frames} has no ink for x^2"
        );
        let delta = &gui.output().textures_delta;
        if delta.set.is_empty() && delta.free.is_empty() {
            quiet += 1;
        } else {
            quiet = 0;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

/// One painted strut glyph: where the text left room for a typeset inline formula.
struct StrutAt {
    /// The paragraph's text (strut characters included).
    text: String,
    /// Screen rect of the strut: glyph x and advance, the row's full height.
    rect: Rect,
    /// Where the galley is painted.
    origin: Pos2,
    /// The galley's wrap width (the preview column width).
    wrap_width: f32,
    /// Rows of the paragraph.
    rows: usize,
    /// The galley, to read baselines.
    galley: Arc<Galley>,
}

impl StrutAt {
    /// Screen baseline of the first glyph `chr`. Example: `baseline_of('a')` -> `Some(312.0)`.
    fn baseline_of(&self, chr: char) -> Option<f32> {
        self.galley.rows.iter().find_map(|row| {
            row.glyphs
                .iter()
                .find(|glyph| glyph.chr == chr)
                .map(|glyph| self.origin.y + row.pos.y + glyph.pos.y)
        })
    }
}

/// Every strut glyph painted in the center view, first per paragraph.
///
/// Example: `a $x^2$ b` -> one `StrutAt` with text `"a \u{91} b"`.
fn struts(h: &Harness<'static, Gui>) -> Vec<StrutAt> {
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut |shape| {
            let Shape::Text(text) = shape else {
                return;
            };
            let galley = &text.galley;
            for row in &galley.rows {
                if let Some(glyph) = row.glyphs.iter().find(|glyph| glyph.chr == STRUT) {
                    let min = text.pos + row.pos.to_vec2() + egui::vec2(glyph.pos.x, 0.0);
                    if !CENTER.contains(&min.x) {
                        return;
                    }
                    out.push(StrutAt {
                        text: galley.job.text.clone(),
                        rect: Rect::from_min_size(min, egui::vec2(glyph.advance_width, row.size.y)),
                        origin: text.pos,
                        wrap_width: galley.job.wrap.max_width,
                        rows: galley.rows.len(),
                        galley: galley.clone(),
                    });
                    return;
                }
            }
        });
    }
    out
}

/// A formula texture painted in the center view.
struct FormulaImage {
    /// Screen rect of the texture.
    rect: Rect,
    /// Vertex color: the text color for text-colored layers, white for explicit colors.
    tint: Color32,
}

/// The textured quads the formula painter draws (one per color layer) in the center view: meshes
/// with a texture other than the font atlas.
///
/// Example: `x^2` -> one image.
fn formula_images(h: &Harness<'static, Gui>) -> Vec<FormulaImage> {
    let mut out = Vec::new();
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
            if CENTER.contains(&rect.center().x) && rect.top() > 40.0 && rect.height() < 200.0 {
                out.push(FormulaImage {
                    rect,
                    tint: mesh.vertices[0].color,
                });
            }
        });
    }
    out
}

/// Formula images inside `strut`, with 2 px tolerance: a texture covers the ink widened to whole
/// pixels around a pixel-snapped baseline, so it may pass the box by up to 1.5 px.
/// Example: the strut of `x^2` -> one image.
fn images_in(h: &Harness<'static, Gui>, strut: Rect) -> Vec<FormulaImage> {
    formula_images(h)
        .into_iter()
        .filter(|i| strut.expand(2.0).contains_rect(i.rect))
        .collect()
}

/// Painted text runs with their colors. Example: `[("a ", Color32(..)), …]`.
fn colored_sections(h: &Harness<'static, Gui>) -> Vec<(String, Color32)> {
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut |shape| {
            if let Shape::Text(text) = shape {
                let job = &text.galley.job;
                for section in &job.sections {
                    let range = section.byte_range.start.0..section.byte_range.end.0;
                    out.push((job.text[range].to_string(), section.format.color));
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
