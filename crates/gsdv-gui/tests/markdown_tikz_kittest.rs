//! GUI E2E: ```` ```tikz ```` blocks in the Markdown preview are typeset by TeX (texmath with the
//! embedded TikZ snapshot, `texmath-tikz` thread). A typeset picture takes exactly its box's size
//! (TeX pt × body size / 10); a broken one shows the error box with TeX's
//! message and its line in the block, above its source.

mod common;

use common::*;
use egui::{Key, Modifiers, Rect};
use egui_kittest::kittest::Queryable;
use serde_json::json;
use std::sync::Arc;

/// Window x band of the center view.
const CENTER: std::ops::Range<f32> = 340.0..1560.0;

/// Body text size of the preview; pictures scale by `size / 10` per TeX pt.
const BODY_SIZE: f32 = 15.0;

/// AccessKit label of a typeset picture's area.
const PICTURE: &str = "TikZ picture";

/// The first block: body only (the canonical rule wraps it in a `tikzpicture`).
const GOOD: &str = "\\draw (0,0) rectangle (2,1);\n\\node at (1,0.5) {$x^2$};\n";

/// The second block: a full environment with an undefined control sequence on its third line.
const BROKEN: &str =
    "\\begin{tikzpicture}\n\\draw (0,0) -- (1,0);\n\\undefinedtikzcs\n\\end{tikzpicture}\n";

/// The reference size of `GOOD` in window points: its box typeset with the bundle's TikZ snapshot
/// in a new document, width × (height + depth), scaled as the preview scales it.
///
/// Example: `reference_size()` -> about `(86.0, 43.3)`.
fn reference_size() -> (f32, f32) {
    let snapshot = Arc::new(texbundle::tikz_snapshot().expect("embedded TikZ"));
    let tex = markdoc::tikz::tikz_source(GOOD).tex;
    let mbox = texmath::Engine::new(snapshot)
        .typeset(&tex, texmath::Mode::Text)
        .expect("typeset");
    let pt = |sp: i32| sp as f32 / 65536.0 * BODY_SIZE / 10.0;
    (pt(mbox.width()), pt(mbox.height() + mbox.depth()))
}

/// Rect of the first visible painted text containing `needle` in the center view (not the
/// outline's copy of a heading).
///
/// Example: `center_text(&h, "Pictures 7777")` -> the preview heading's rect.
fn center_text(harness: &egui_kittest::Harness<'static, Gui>, needle: &str) -> Option<Rect> {
    texts(harness)
        .into_iter()
        .find(|(text, rect)| text.contains(needle) && CENTER.contains(&rect.center().x))
        .map(|(_, rect)| rect)
}

/// Rects of every typeset picture's area, by AccessKit label.
///
/// Example: one typeset block -> `[rect]`.
fn pictures(harness: &egui_kittest::Harness<'static, Gui>) -> Vec<Rect> {
    harness
        .query_all_by_label(PICTURE)
        .map(|node| node.rect())
        .collect()
}

/// A document with a good and a broken ```` ```tikz ```` block between text:
/// - the good one (body only) gets one area of exactly its typeset size (±0.05 pt), between the
///   heading and the text after it;
/// - the broken one gets no area but the error box (`tikz error`, `! Undefined control sequence`,
///   `line 3, col …` of the block) and its source below; the text after it is still there.
///
/// Example: `\draw (0,0) rectangle (2,1);` -> an area of about 86 × 43 points.
#[test]
fn preview_typesets_tikz_blocks_to_their_size_and_shows_errors() {
    let sandbox = Sandbox::new("tikz");
    let ws = sandbox.dir("tikz-ws");
    std::fs::write(
        ws.join("README.md"),
        format!(
            "# Pictures 7777\n\n```tikz\n{GOOD}```\n\nbetween the pictures 8888\n\n\
             ```tikz\n{BROKEN}```\n\ntail after the pictures 9999\n"
        ),
    )
    .unwrap();
    sandbox.stub("codex", "#!/bin/sh\nexec cat >/dev/null\n");
    sandbox.write_store(&json!({
        "active": 0, "rail_collapsed": false, "theme_mode": "light", "language": "english",
        "runtime_settings": {"remote_server_enabled": false, "pomodoro_enabled": false},
        "workspaces": [{"path": ws, "agent_kind": "codex", "agent_id": "tikz",
                        "selected_file": "README.md"}]
    }));

    let mut gui = sandbox.launch();
    let md = wait_for(&mut gui, "Md button", 30, |h| find_exact(h, "Md", CENTER));
    click(&mut gui, md.center());
    wait_for(&mut gui, "README in the center", 30, |h| {
        find(h, "Pictures 7777")
    });
    if find_exact(&gui, "# Pictures 7777", CENTER).is_some() {
        chord(&mut gui, Modifiers::ALT, Key::E);
    }
    // The TikZ snapshot is built on first use (INITEX in memory + PGF), then both pictures are
    // typeset in one document.
    let area = wait_for(&mut gui, "the typeset picture's area", 240, |h| {
        let found = pictures(h);
        (found.len() == 1).then(|| found[0])
    });

    // 1. Exactly the typeset size.
    let (width, height) = reference_size();
    assert!(
        (area.width() - width).abs() <= 0.05 && (area.height() - height).abs() <= 0.05,
        "picture area {:?} vs typeset size {width} x {height}",
        area.size()
    );

    // 2. In place: between the heading and the text after the block.
    let heading = center_text(&gui, "Pictures 7777").expect("heading");
    let between = center_text(&gui, "between the pictures 8888").expect("text after the picture");
    assert!(
        heading.bottom() <= area.top() && area.bottom() <= between.top(),
        "picture {area:?} between heading {heading:?} and text {between:?}"
    );

    // 3. The broken block: error box with TeX's message and the block's line, then its source.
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
    assert_eq!(
        pictures(&gui).len(),
        1,
        "the broken block has no picture area"
    );
    close(gui);
}
