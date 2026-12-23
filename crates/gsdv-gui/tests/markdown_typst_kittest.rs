//! GUI E2E: ```` ```typst ```` blocks in the Markdown preview are compiled by the `gsdv-typst`
//! sidecar process (built from this tree, started on demand, embedded fonts only) and drawn from
//! its typst-render pixels on a white paper card; a runaway block is stopped by killing the sidecar,
//! which restarts for the next block. Rendered through wgpu, with eframe's system font fallback
//! installed as in the real window.

// Unix-only: the `common` sandbox puts `/bin/sh` stub agents on a `:`-joined PATH
// and talks to the app's Unix hook socket.
#![cfg(unix)]

mod common;

use common::*;
use egui::{Event, Key, Modifiers, OutputCommand, Pos2, Rect, Shape, TextureId};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use std::path::Path;
use typst_protocol::{Outcome, Page};

/// Window x band of the center view.
const CENTER: std::ops::Range<f32> = 340.0..1560.0;

/// Body text size of the preview; blocks scale by `size / 10` per Typst pt.
const BODY_SIZE: f32 = 15.0;

/// AccessKit label of a compiled block's area.
const FIGURE: &str = "Typst figure";

/// Points of paper around the area (`figure_block::PAPER_PAD`).
const PAPER_PAD: f32 = 8.0;

/// The first block: a display equation.
const GOOD: &str = "$ sum_(k=1)^n k = (n(n+1))/2 $\n";

/// The second block: an unknown function on its second line.
const BROKEN: &str = "#let n = 3\n#foo(n)\n";

/// The third block: a package import, which gsdv's blocks refuse (offline, no downloads).
const IMPORT: &str = "#import \"@preview/cetz:0.3.0\": canvas\n#canvas({})\n";

/// The fourth block (timeout phase): runs for about a minute in Typst, past the 5 s limit.
const RUNAWAY: &str = "#for i in range(100000000) {}\n";

/// The fifth block (timeout phase): compiles right after the runaway one was stopped.
const AFTER: &str = "$ a^2 + b^2 = c^2 $\n";

/// The sidecar's only page of `source` at the preview's scale and `ppp` (0 = sizes only), asked
/// straight over the protocol: typst-render's premultiplied RGBA, what the app's texture must be.
///
/// Example: `reference(&bin, GOOD, 2.0)` -> a page about 74 x 26 pt with its 3 px-per-pt pixels.
fn reference(sidecar: &Path, source: &str, ppp: f32) -> Page {
    let response = typst_answer(sidecar, source, BODY_SIZE / 10.0, ppp);
    let Outcome::Pages { mut pages, .. } = response.outcome else {
        panic!("reference compiles: {:?}", response.outcome);
    };
    assert_eq!(pages.len(), 1, "one page");
    pages.remove(0)
}

/// Rect of the first visible painted text containing `needle` in the center view.
///
/// Example: `center_text(&h, "Typst 7777")` -> the preview heading's rect.
fn center_text(harness: &Harness<'static, Gui>, needle: &str) -> Option<Rect> {
    texts(harness)
        .into_iter()
        .find(|(text, rect)| text.contains(needle) && CENTER.contains(&rect.center().x))
        .map(|(_, rect)| rect)
}

/// Rects of every compiled block's area, by AccessKit label.
///
/// Example: one compiled block -> `[rect]`.
fn figures(harness: &Harness<'static, Gui>) -> Vec<Rect> {
    harness
        .query_all_by_label(FIGURE)
        .map(|node| node.rect())
        .collect()
}

/// Textured quads (other than the font atlas) whose rect lies inside `area` widened by the paper.
///
/// Example: the block's area -> `[its texture's rect]` once rasterized.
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
/// Example: `column(&h, "between the blocks")` -> `(352.0, 1180.0)`.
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

/// Wait until the block's texture at the current pixels-per-point is drawn, then compare the
/// rendered frame with typst-render's pixels (from the sidecar, [`reference`]) composited over the
/// white paper: same size, its top left at the area's top left snapped to pixels, every channel
/// within 1. Returns the number of ink pixels (darker than mid grey).
///
/// Example: `check_pixels(&mut gui, &bin, area)` at ppp 2 -> the 2x texture, exact.
fn check_pixels(gui: &mut Harness<'static, Gui>, sidecar: &Path, area: Rect) -> usize {
    let ppp = gui.ctx.pixels_per_point();
    let page = reference(sidecar, GOOD, ppp);
    let (width, height, rgba) = (page.width_px, page.height_px, page.rgba);
    let texture = wait_for(gui, &format!("typst texture at ppp {ppp}"), 60, |h| {
        textures_in(h, area).into_iter().find(|rect| {
            (rect.width() * ppp).round() as u32 == width
                && (rect.height() * ppp).round() as u32 == height
        })
    });
    let (ox, oy) = (
        (area.left() * ppp).round() / ppp,
        (area.top() * ppp).round() / ppp,
    );
    assert!(
        (texture.left() - ox).abs() < 0.01 && (texture.top() - oy).abs() < 0.01,
        "ppp {ppp}: texture at {:?} vs area top left ({ox}, {oy})",
        texture.min
    );
    let image = gui.render().expect("wgpu frame");
    // Opt-in screenshots for reviews: `GSDV_TYPST_SHOT=/tmp/typst` -> `/tmp/typst-<ppp>-<theme>.png`.
    if let Some(prefix) = std::env::var_os("GSDV_TYPST_SHOT") {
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
    let (mut worst, mut ink) = (0u8, 0usize);
    for (i, src) in rgba.chunks_exact(4).enumerate() {
        let (x, y) = (i as u32 % width, i as u32 / width);
        let got = image.get_pixel(left + x, top + y).0;
        for c in 0..3 {
            // Premultiplied source over white paper.
            let want = i32::from(src[c]) + 255 - i32::from(src[3]);
            worst = worst.max((i32::from(got[c]) - want).unsigned_abs() as u8);
        }
        if got[..3].iter().map(|&c| u32::from(c)).sum::<u32>() < 3 * 128 {
            ink += 1;
        }
    }
    eprintln!(
        "typst-pixels: {width}x{height} px at ppp {ppp}, max channel diff {worst}, ink {ink}"
    );
    assert!(
        worst <= 1,
        "ppp {ppp}: block pixels differ from typst-render's by up to {worst}"
    );
    let paper = image
        .get_pixel(
            ((area.left() - PAPER_PAD / 2.0) * ppp) as u32,
            ((area.center().y) * ppp) as u32,
        )
        .0;
    assert!(
        paper[..3].iter().all(|&c| c >= 254),
        "ppp {ppp}: paper beside the block is white: {paper:?}"
    );
    ink
}

/// A document with a good, a broken and an importing ```` ```typst ```` block between text:
/// - the good one gets one area of exactly its page size × 1.5 (±0.05 pt), between the heading
///   and the text after it, centered in the text column (±1 pt);
/// - its pixels are typst-render's over white paper, exact (±1 per channel) at ppp 1 and 2, with
///   ink (the equation's glyphs);
/// - in the dark theme it stays on the white paper card, pixels unchanged (readable);
/// - hovering shows the block's source, a click copies the whole ```` ```typst ```` block;
/// - the broken one gets no area but the error box (`typst error`, `unknown variable: foo`,
///   `line 2, col 2`) and its source below; the import gets a clean error naming the package;
/// - one sidecar process serves all of it; a runaway block gets a timeout error after 5 s, its
///   sidecar is killed, and a fresh one compiles the next block.
///
/// Example: `$ sum_(k=1)^n k = (n(n+1))/2 $` -> a centered equation on a paper card.
#[test]
fn preview_draws_typst_blocks_and_shows_errors() {
    let built = typst_sidecar();
    let sandbox = Sandbox::new("typst");
    let sidecar = sandbox.install_typst(&built);
    let ws = sandbox.dir("typst-ws");
    std::fs::write(
        ws.join("README.md"),
        format!(
            "# Typst 7777\n\n```typst\n{GOOD}```\n\nbetween the blocks 8888\n\n\
             ```typst\n{BROKEN}```\n\ntail after the blocks 9999\n\n```typst\n{IMPORT}```\n\n\
             end of the document 6666\n"
        ),
    )
    .unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": ws, "agent_kind": "codex", "agent_id": "typst"}]
    }));

    let mut gui = sandbox.launch_wgpu_system_fonts();
    let md = wait_for(&mut gui, "Md button", 30, |h| find_exact(h, "Md", CENTER));
    click(&mut gui, md.center());
    wait_for(&mut gui, "README in the center", 30, |h| {
        find(h, "Typst 7777")
    });
    if find_exact(&gui, "# Typst 7777", CENTER).is_some() {
        chord(&mut gui, Modifiers::ALT, Key::E);
    }
    let started = std::time::Instant::now();
    let area = wait_for(&mut gui, "the compiled block's area", 240, |h| {
        let found = figures(h);
        (found.len() == 1).then(|| found[0])
    });
    eprintln!("typst-first-block: area after {:?}", started.elapsed());

    // 1. Exactly the page size at the body scale, in place, centered in the text column.
    let page = reference(&sidecar, GOOD, 0.0);
    let scale = BODY_SIZE / 10.0;
    let (width, height) = (page.width_pt as f32 * scale, page.height_pt as f32 * scale);
    assert!(
        (area.width() - width).abs() <= 0.05 && (area.height() - height).abs() <= 0.05,
        "block area {:?} vs page size {width} x {height}",
        area.size()
    );
    let heading = center_text(&gui, "Typst 7777").expect("heading");
    let between = center_text(&gui, "between the blocks 8888").expect("text after the block");
    assert!(
        heading.bottom() <= area.top() - PAPER_PAD && area.bottom() + PAPER_PAD <= between.top(),
        "block card {area:?} between heading {heading:?} and text {between:?}"
    );
    let (left, wrap) = column(&gui, "between the blocks 8888").expect("text column");
    assert!(
        (area.center().x - (left + wrap / 2.0)).abs() <= 1.0,
        "block center {} vs column center {} (column from {left} wide {wrap})",
        area.center().x,
        left + wrap / 2.0
    );

    // 2. Pixels: typst-render's over white paper, exact at ppp 1 and 2, with the equation's ink.
    let ink = check_pixels(&mut gui, &sidecar, area);
    assert!(ink > 100, "the equation has ink at ppp 1: {ink} px");
    gui.set_pixels_per_point(2.0);
    settle(&mut gui, 2);
    let area2 = figures(&gui)[0];
    check_pixels(&mut gui, &sidecar, area2);
    gui.set_pixels_per_point(1.0);
    settle(&mut gui, 2);

    // 3. The broken block: error box with Typst's message and the block's line and column, then
    // its source; the import: a clean error that names the package.
    let title = wait_for(&mut gui, "the error box", 60, |h| {
        center_text(h, "typst error")
    });
    let message = center_text(&gui, "error: unknown variable: foo").expect("Typst's message");
    let line = center_text(&gui, "line 2, col 2").expect("the error's line in the block");
    let source = center_text(&gui, "#foo(n)").expect("the broken block's source");
    let tail =
        center_text(&gui, "tail after the blocks 9999").expect("text after the broken block");
    assert!(
        between.bottom() <= title.top()
            && title.top() < message.top()
            && message.top() <= line.top()
            && line.bottom() <= source.top()
            && source.bottom() <= tail.top(),
        "error box then source: {title:?} {message:?} {line:?} {source:?} {tail:?}"
    );
    let import = wait_for(&mut gui, "the import error", 30, |h| {
        center_text(h, "failed to load package (@preview/cetz:0.3.0")
    });
    assert!(
        find(&gui, "packages are not available").is_some(),
        "the import error says why"
    );
    assert!(
        tail.bottom() <= import.top(),
        "import error after the tail: {import:?}"
    );
    assert_eq!(figures(&gui).len(), 1, "only the good block has an area");

    // 4. Hover shows the source; a click shows the picture over the whole screen,
    // enlarged, where a click copies the whole ```typst block; Esc leads back.
    let area = figures(&gui)[0];
    gui.event(Event::PointerMoved(area.center()));
    wait_for(&mut gui, "block tooltip", 10, |h| {
        find(h, "click for full screen")
    });
    assert!(
        find(&gui, "sum_(k=1)^n k").is_some(),
        "tooltip shows the block's source"
    );
    click(&mut gui, area.center());
    let full = wait_for(&mut gui, "the full-screen picture", 30, |h| {
        find(h, "Esc closes")?;
        let mut all = figures(h).into_iter();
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
    let block = format!("```typst\n{}\n```", GOOD.trim_end());
    assert_eq!(copied, [&block], "click copies the ```typst block");
    key(&mut gui, Key::Escape);
    wait_for(&mut gui, "the text again", 10, |h| {
        find(h, "Esc closes").is_none().then_some(())
    });
    gui.event(Event::PointerMoved(Pos2::new(5.0, 900.0)));
    settle(&mut gui, 3);

    // 5. Dark theme: the block stays on white paper, its pixels unchanged (black ink readable).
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
    let dark_area = figures(&gui)[0];
    let image = gui.render().expect("wgpu frame");
    let page_px = image
        .get_pixel(
            (dark_area.left() - PAPER_PAD - 20.0).max(0.0) as u32,
            dark_area.center().y as u32,
        )
        .0;
    assert!(
        u32::from(page_px[0]) + u32::from(page_px[1]) + u32::from(page_px[2]) < 3 * 80,
        "the dark page beside the card is dark: {page_px:?}"
    );
    let dark_ink = check_pixels(&mut gui, &sidecar, dark_area);
    assert_eq!(dark_ink, ink, "the same ink in the dark theme");
    assert_eq!(processes_of(&sidecar), 1, "one sidecar served every block");

    // 6. A runaway block: timeout error after 5 s, its sidecar killed, a new one compiles the next.
    std::fs::write(
        ws.join("README.md"),
        format!(
            "# Typst 7777\n\n```typst\n{RUNAWAY}```\n\nbetween the blocks 8888\n\n\
             ```typst\n{AFTER}```\n\nend of the document 6666\n"
        ),
    )
    .unwrap();
    refocus_window(&mut gui);
    let started = std::time::Instant::now();
    wait_for(&mut gui, "the timeout error", 60, |h| {
        center_text(h, "did not finish within 5 s")
    });
    let waited = started.elapsed();
    eprintln!("typst-timeout: error after {waited:?}");
    assert!(
        waited >= std::time::Duration::from_secs(4),
        "the runaway block ran into the limit: {waited:?}"
    );
    let after = wait_for(&mut gui, "the block after the runaway one", 30, |h| {
        let found = figures(h);
        (found.len() == 1).then(|| found[0])
    });
    let page = reference(&sidecar, AFTER, 0.0);
    assert!(
        (after.width() - page.width_pt as f32 * scale).abs() <= 0.05,
        "the block after the runaway one is drawn: {after:?}"
    );
    assert_eq!(
        processes_of(&sidecar),
        1,
        "the runaway sidecar was killed, one fresh sidecar runs"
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
