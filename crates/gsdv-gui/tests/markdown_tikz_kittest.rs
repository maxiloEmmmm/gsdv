//! GUI E2E: ```` ```tikz ```` blocks in the Markdown preview are typeset by TeX (texmath with the
//! embedded TikZ snapshot, `texmath-tikz` thread) and drawn from texpaint's picture renderer on a
//! white paper card. Rendered through wgpu, with eframe's system font fallback installed as in the
//! real window.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Event, Key, Modifiers, OutputCommand, Pos2, Rect, Shape, TextureId};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use std::borrow::Cow;
use std::sync::Arc;

/// Window x band of the center view.
const CENTER: std::ops::Range<f32> = 340.0..1560.0;

/// Body text size of the preview; pictures scale by `size / 10` per TeX pt.
const BODY_SIZE: f32 = 15.0;

/// AccessKit label of a typeset picture's area (its TeX box).
const PICTURE: &str = "TikZ picture";

/// Points of paper around the box (`tikz_block::PAPER_PAD`).
const PAPER_PAD: f32 = 8.0;

/// The first block: body only (the canonical rule wraps it in a `tikzpicture`); black strokes, a
/// red fill and a formula node.
const GOOD: &str = "\\draw (0,0) rectangle (2,1);\n\\fill[red!60] (0.3,0.3) circle (0.15);\n\
                    \\node at (1,0.5) {$x^2$};\n";

/// The second block: a full environment with an undefined control sequence on its third line.
const BROKEN: &str =
    "\\begin{tikzpicture}\n\\draw (0,0) -- (1,0);\n\\undefinedtikzcs\n\\end{tikzpicture}\n";

/// The third block: a 1 m square, more pixels than a picture may take.
const HUGE: &str = "\\draw (0,0) rectangle (100cm,100cm);\n";

/// The fourth block: a 1 cm box (`use as bounding box`) whose ink is a 1 m square: the box fits,
/// the raster does not, so the block turns from a picture area into the error box after the raster.
const OVERFLOW: &str = "\\path[use as bounding box] (0,0) rectangle (1,1);\n\
                        \\fill[blue] (0,0) rectangle (100cm,100cm);\n";

/// Rects of the visible `picture too large` lines in the center view, top to bottom.
///
/// Example: two too large blocks -> two rects.
fn too_large_boxes(harness: &Harness<'static, Gui>) -> Vec<Rect> {
    let mut out: Vec<Rect> = texts(harness)
        .into_iter()
        .filter(|(text, rect)| {
            text.contains("picture too large") && CENTER.contains(&rect.center().x)
        })
        .map(|(_, rect)| rect)
        .collect();
    out.sort_by(|a, b| a.top().total_cmp(&b.top()));
    out
}

/// `GOOD`'s box typeset with the bundle's TikZ snapshot in a new document (the first picture of
/// the app's TikZ document, so the same box).
///
/// Example: `reference_box()` -> a box of about 57.3 × 28.9 pt.
fn reference_box() -> texmath::MathBox {
    let snapshot = Arc::new(texbundle::tikz_snapshot().expect("embedded TikZ"));
    let tex = markdoc::tikz::tikz_source(GOOD).tex;
    texmath::Engine::new(snapshot)
        .typeset(&tex, texmath::Mode::Text)
        .expect("typeset")
}

/// texpaint's own image of `mbox` at the preview's scale and `ppp`: what the app's texture is.
///
/// Example: `reference_image(&b, 2.0)` -> about 175 × 89 px.
fn reference_image(mbox: &texmath::MathBox, ppp: f32) -> texpaint::PictureImage {
    let fonts = texpaint::FontStore::new(|tfm| texbundle::pfb(tfm).map(Cow::Borrowed));
    let ops = texmath::pgf::parse(&mbox.draw_list(), &mbox.specials);
    texpaint::render_picture(
        &ops,
        &mbox.fonts,
        &fonts,
        f64::from(BODY_SIZE / 10.0 * ppp) / 65536.0,
        16 << 20,
    )
    .expect("small picture")
}

/// Rect of the first visible painted text containing `needle` in the center view (not the
/// outline's copy of a heading).
///
/// Example: `center_text(&h, "Pictures 7777")` -> the preview heading's rect.
fn center_text(harness: &Harness<'static, Gui>, needle: &str) -> Option<Rect> {
    texts(harness)
        .into_iter()
        .find(|(text, rect)| text.contains(needle) && CENTER.contains(&rect.center().x))
        .map(|(_, rect)| rect)
}

/// Rects of every typeset picture's area, by AccessKit label.
///
/// Example: one typeset block -> `[rect]`.
fn pictures(harness: &Harness<'static, Gui>) -> Vec<Rect> {
    harness
        .query_all_by_label(PICTURE)
        .map(|node| node.rect())
        .collect()
}

/// Textured quads (other than the font atlas) whose rect lies inside `area` widened by the paper.
///
/// Example: the picture's area -> `[its texture's rect]` once rasterized.
fn textures_in(harness: &Harness<'static, Gui>, area: Rect) -> Vec<Rect> {
    let mut out = Vec::new();
    for clipped in &harness.output().shapes {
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
            if area.expand(PAPER_PAD).contains_rect(rect) {
                out.push(rect);
            }
        });
    }
    out
}

/// Left edge and wrap width of the paragraph containing `needle`: the preview's text column.
///
/// Example: `column(&h, "between the pictures")` -> `(352.0, 1180.0)`.
fn column(harness: &Harness<'static, Gui>, needle: &str) -> Option<(f32, f32)> {
    let mut out = None;
    for clipped in &harness.output().shapes {
        visit(&clipped.shape, &mut |shape| {
            if let Shape::Text(text) = shape
                && out.is_none()
                && text.galley.job.text.contains(needle)
            {
                out = Some((text.pos.x, text.galley.job.wrap.max_width));
            }
        });
    }
    out
}

/// Wait until the picture's texture at the current pixels-per-point is drawn, then compare the
/// rendered frame with texpaint's image composited over the white paper: same size, its reference
/// point at the box's left baseline, every channel within 1. Returns the texture rect.
///
/// Example: `check_pixels(&mut gui, &mbox, area)` at ppp 2 -> the 2x texture, exact.
fn check_pixels(gui: &mut Harness<'static, Gui>, mbox: &texmath::MathBox, area: Rect) -> Rect {
    let ppp = gui.ctx.pixels_per_point();
    let reference = reference_image(mbox, ppp);
    let texture = wait_for(gui, &format!("picture texture at ppp {ppp}"), 60, |h| {
        textures_in(h, area).into_iter().find(|rect| {
            (rect.width() * ppp).round() as u32 == reference.width
                && (rect.height() * ppp).round() as u32 == reference.height
        })
    });
    // Reference point: the box's left edge on its baseline (depth 0), snapped to pixels.
    let baseline = area.top() + mbox.height() as f32 / 65536.0 * BODY_SIZE / 10.0;
    let (ox, oy) = (
        (area.left() * ppp).round() / ppp,
        (baseline * ppp).round() / ppp,
    );
    let painted = Pos2::new(
        texture.left() + reference.origin.0 as f32 / ppp,
        texture.top() + reference.origin.1 as f32 / ppp,
    );
    assert!(
        (painted.x - ox).abs() < 0.01 && (painted.y - oy).abs() < 0.01,
        "ppp {ppp}: reference point {painted:?} vs box baseline ({ox}, {oy})"
    );
    let image = gui.render().expect("wgpu frame");
    // Opt-in screenshots for reviews: `GSDV_TIKZ_SHOT=/tmp/tikz` -> `/tmp/tikz-<ppp>-<theme>.png`.
    if let Some(prefix) = std::env::var_os("GSDV_TIKZ_SHOT") {
        let theme = if gui.ctx.global_style().visuals.dark_mode {
            "dark"
        } else {
            "light"
        };
        let path = format!("{}-{ppp}-{theme}.png", prefix.to_string_lossy());
        image.save(path).expect("screenshot saved");
    }
    let left = (texture.left() * ppp).round() as u32;
    let top = (texture.top() * ppp).round() as u32;
    let mut worst = 0u8;
    for (i, src) in reference.rgba.chunks_exact(4).enumerate() {
        let (x, y) = (i as u32 % reference.width, i as u32 / reference.width);
        let got = image.get_pixel(left + x, top + y).0;
        for c in 0..3 {
            // Premultiplied source over white paper.
            let want = i32::from(src[c]) + 255 - i32::from(src[3]);
            worst = worst.max((i32::from(got[c]) - want).unsigned_abs() as u8);
        }
    }
    eprintln!(
        "tikz-pixels: {}x{} px at ppp {ppp}, max channel diff {worst}",
        reference.width, reference.height
    );
    assert!(
        worst <= 1,
        "ppp {ppp}: picture pixels differ from texpaint's by up to {worst}"
    );
    // The paper: white beside the ink, inside the card.
    let paper = image
        .get_pixel(
            ((area.left() - PAPER_PAD / 2.0) * ppp) as u32,
            ((area.center().y) * ppp) as u32,
        )
        .0;
    assert!(
        paper[..3].iter().all(|&c| c >= 254),
        "ppp {ppp}: paper beside the picture is white: {paper:?}"
    );
    texture
}

/// A document with a good, a broken and a too large ```` ```tikz ```` block between text:
/// - the good one (body only) gets one area of exactly its typeset size (±0.05 pt), between the
///   heading and the text after it, centered in the text column (±1 pt);
/// - its pixels are texpaint's image over white paper, exact (±1 per channel) at ppp 1 and 2, with
///   the reference point on the box's baseline; colors as authored (black, red);
/// - in the dark theme it stays on the white paper card, pixels unchanged (readable);
/// - hovering shows the block's source, a click copies the whole ```` ```tikz ```` block;
/// - the broken one gets no area but the error box (`tikz error`, `! Undefined control sequence`,
///   `line 3, col …`) and its source below; the 1 m one gets `picture too large`;
/// - one below the first screen whose ink lies far outside its 1 cm box turns into
///   `picture too large` once scrolled into view and rasterized; the preview is measured again, so
///   scrolling to the end shows the text after it in full, right below its source (stale layout
///   metrics would keep the old, shorter content height and cut it off).
///
/// Example: `\draw (0,0) rectangle (2,1);` -> an 86 × 43 point picture on a 102 × 59 card.
#[test]
fn preview_draws_tikz_pictures_and_shows_errors() {
    let sandbox = Sandbox::new("tikz");
    // Paragraphs that push the overflowing block below the first screen.
    let filler: String = (0..40)
        .map(|n| format!("filler paragraph {n}\n\n"))
        .collect();
    let ws = sandbox.dir("tikz-ws");
    std::fs::write(
        ws.join("README.md"),
        format!(
            "# Pictures 7777\n\n```tikz\n{GOOD}```\n\nbetween the pictures 8888\n\n\
             ```tikz\n{BROKEN}```\n\ntail after the pictures 9999\n\n```tikz\n{HUGE}```\n\n\
             end of the document 6666\n\n{filler}```tikz\n{OVERFLOW}```\n\nafter the overflow 5555\n"
        ),
    )
    .unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": ws, "agent_kind": "codex", "agent_id": "tikz"}]
    }));

    let mut gui = sandbox.launch_wgpu_system_fonts();
    let md = wait_for(&mut gui, "Md button", 30, |h| find_exact(h, "Md", CENTER));
    click(&mut gui, md.center());
    wait_for(&mut gui, "README in the center", 30, |h| {
        find(h, "Pictures 7777")
    });
    if find_exact(&gui, "# Pictures 7777", CENTER).is_some() {
        chord(&mut gui, Modifiers::ALT, Key::E);
    }
    // The TikZ snapshot is built on first use (INITEX in memory + PGF), then the pictures are
    // typeset in one document; the overflowing one shows its area until its raster says too large.
    let area = wait_for(&mut gui, "the typeset picture's area", 240, |h| {
        let found = pictures(h);
        (found.len() == 1).then(|| found[0])
    });

    // 1. Exactly the typeset size, in place, centered in the text column.
    let mbox = reference_box();
    let pt = |sp: i32| sp as f32 / 65536.0 * BODY_SIZE / 10.0;
    let (width, height) = (pt(mbox.width()), pt(mbox.height() + mbox.depth()));
    assert!(
        (area.width() - width).abs() <= 0.05 && (area.height() - height).abs() <= 0.05,
        "picture area {:?} vs typeset size {width} x {height}",
        area.size()
    );
    let heading = center_text(&gui, "Pictures 7777").expect("heading");
    let between = center_text(&gui, "between the pictures 8888").expect("text after the picture");
    assert!(
        heading.bottom() <= area.top() - PAPER_PAD && area.bottom() + PAPER_PAD <= between.top(),
        "picture card {area:?} between heading {heading:?} and text {between:?}"
    );
    let (left, wrap) = column(&gui, "between the pictures 8888").expect("text column");
    assert!(
        (area.center().x - (left + wrap / 2.0)).abs() <= 1.0,
        "picture center {} vs column center {} (column from {left} wide {wrap})",
        area.center().x,
        left + wrap / 2.0
    );

    // 2. Pixels: texpaint's image over white paper, exact at ppp 1 and 2.
    check_pixels(&mut gui, &mbox, area);
    gui.set_pixels_per_point(2.0);
    settle(&mut gui, 2);
    let area2 = pictures(&gui)[0];
    check_pixels(&mut gui, &mbox, area2);
    gui.set_pixels_per_point(1.0);
    settle(&mut gui, 2);

    // 3. The broken block: error box with TeX's message and the block's line, then its source;
    // the huge one: `picture too large`.
    let title = wait_for(&mut gui, "the error box", 60, |h| {
        center_text(h, "tikz error")
    });
    let message = center_text(&gui, "Undefined control sequence").expect("TeX's message");
    let line = center_text(&gui, "line 3, col").expect("the error's line in the block");
    let source = center_text(&gui, "\\undefinedtikzcs").expect("the broken block's source");
    let tail =
        center_text(&gui, "tail after the pictures 9999").expect("text after the broken block");
    assert!(
        between.bottom() <= title.top()
            && title.top() < message.top()
            && message.top() <= line.top()
            && line.bottom() <= source.top()
            && source.bottom() <= tail.top(),
        "error box then source: {title:?} {message:?} {line:?} {source:?} {tail:?}"
    );
    let huge = wait_for(&mut gui, "picture too large", 30, |h| {
        center_text(h, "picture too large")
    });
    assert!(
        tail.bottom() <= huge.top(),
        "too large box after the tail: {huge:?}"
    );
    assert_eq!(pictures(&gui).len(), 1, "only the good block has a picture");

    // 4. Hover shows the source; a click shows the picture over the whole screen,
    // enlarged, where a click copies the whole ```tikz block; Esc leads back.
    let area = pictures(&gui)[0];
    gui.event(Event::PointerMoved(area.center()));
    wait_for(&mut gui, "picture tooltip", 10, |h| {
        find(h, "click for full screen")
    });
    assert!(
        find(&gui, "\\fill[red!60] (0.3,0.3) circle (0.15);").is_some(),
        "tooltip shows the block's source"
    );
    click(&mut gui, area.center());
    let full = wait_for(&mut gui, "the full-screen picture", 30, |h| {
        find(h, "Esc closes")?;
        let mut all = pictures(h).into_iter();
        all.find(|full| full.width() > 2.0 * area.width())
    });
    settle(&mut gui, 5);
    click(&mut gui, full.center());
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
    let block = format!("```tikz\n{}\n```", GOOD.trim_end());
    assert_eq!(copied, [&block], "click copies the ```tikz block");
    key(&mut gui, Key::Escape);
    wait_for(&mut gui, "the text again", 10, |h| {
        find(h, "Esc closes").is_none().then_some(())
    });
    gui.event(Event::PointerMoved(Pos2::new(5.0, 900.0)));
    settle(&mut gui, 3);

    // 5. Dark theme: the picture stays on white paper, its pixels unchanged (black ink readable).
    click(&mut gui, Pos2::new(22.0, 16.0));
    let confirm = wait_for(&mut gui, "theme switch or its confirmation", 10, |h| {
        if h.ctx.global_style().visuals.dark_mode {
            return Some(None);
        }
        find_exact(h, "Switch", 0.0..1560.0).map(Some)
    });
    if let Some(switch) = confirm {
        click(&mut gui, switch.center());
    }
    wait_for(&mut gui, "dark theme", 10, |h| {
        h.ctx.global_style().visuals.dark_mode.then_some(())
    });
    settle(&mut gui, 3);
    let dark_area = pictures(&gui)[0];
    let image = gui.render().expect("wgpu frame");
    let page = image
        .get_pixel(
            (dark_area.left() - PAPER_PAD - 20.0).max(0.0) as u32,
            dark_area.center().y as u32,
        )
        .0;
    assert!(
        u32::from(page[0]) + u32::from(page[1]) + u32::from(page[2]) < 3 * 80,
        "the dark page beside the card is dark: {page:?}"
    );
    check_pixels(&mut gui, &mbox, dark_area);

    // 6. Scroll to the end: the overflowing block is rasterized once visible and becomes the error
    // box (taller than its picture area); the preview is measured again, so the end of the
    // document is reachable and lies right below the block's source.
    let seen = wait_for(&mut gui, "the end after the overflow", 60, |h| {
        wheel(h, Pos2::new(900.0, 600.0), 0.0, -800.0);
        let overflow = too_large_boxes(h)
            .into_iter()
            .find(|rect| rect.top() > 100.0)?;
        let source = center_text(h, "\\fill[blue]")?;
        let after = center_text(h, "after the overflow 5555")?;
        (overflow.bottom() <= source.top() && after.bottom() < 960.0).then_some((source, after))
    });
    settle(&mut gui, 5);
    for _ in 0..5 {
        wheel(&mut gui, Pos2::new(900.0, 600.0), 0.0, -800.0);
        settle(&mut gui, 2);
    }
    let (source, after) = (
        center_text(&gui, "\\fill[blue]").expect("the overflow's last source line at the end"),
        center_text(&gui, "after the overflow 5555").expect("the last text at the end"),
    );
    assert!(
        source.bottom() <= after.top() && after.top() - source.bottom() < 40.0,
        "the text after the overflow follows its source: {source:?} then {after:?} (first seen {seen:?})"
    );
    assert!(
        after.bottom() < 960.0,
        "the end of the document is reachable: {after:?}"
    );
    close(gui);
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
