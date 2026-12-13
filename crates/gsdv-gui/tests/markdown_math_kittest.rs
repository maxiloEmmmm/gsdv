//! GUI E2E: formulas in the Markdown preview are typeset by TeX (texmath) and drawn in place.
//! Rendered through wgpu, with eframe's system font fallback installed as in the real window.

mod common;

use common::*;
use egui::{Color32, Event, Key, Modifiers, Pos2, Rect, Shape, epaint::text::Galley};
use egui_kittest::Harness;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

/// Window x band of the center view.
const CENTER: std::ops::Range<f32> = 340.0..1560.0;

/// The strut character the preview puts in the text for a typeset inline formula.
const STRUT: char = gsdv_gui::math_strut::STRUT_CHAR;

/// A document with an inline formula, a display formula, an unfinished and a wrong formula, text
/// after them, and a long CJK paragraph with an inline fraction:
/// - `a $x^2$ b`: the formula's glyph boxes lie inside the strut the text leaves for it, and the
///   box of `x` stands on the text's baseline (±1 px);
/// - `$$\int_0^1 f$$`: its own block, centered in the preview (±2 px);
/// - `$\frac{a}{$` shows its source muted with `…`; `$x \undefinedcs y$` shows its source in the
///   danger color with TeX's message on hover; the paragraph after them is still there;
/// - the CJK paragraph wraps over several rows and its fraction (boxes and the fraction rule) is
///   drawn inside its strut;
/// - pixels: the strut rect and the display block hold ink.
///
/// Example: `a $x^2$ b` -> `a`, two outlined glyph boxes, `b` on one baseline.
#[test]
fn preview_typesets_inline_and_display_formulas_in_place() {
    // The LaTeX sources the formula engine loads (until they are embedded), from the real HOME.
    let sources = std::env::var_os("GSDV_TEXMATH_SOURCES")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").expect("HOME"))
                .join(".cache/gsdv-work/tex-ref/latex")
        });
    assert!(
        sources.join("latex.ltx").is_file(),
        "LaTeX sources missing at {}",
        sources.display()
    );
    let sandbox = Sandbox::new("math");
    // SAFETY: still before the app or any helper thread exists (see `Sandbox::new`).
    unsafe { std::env::set_var("GSDV_TEXMATH_SOURCES", &sources) };
    let ws = sandbox.dir("math-ws");
    let cjk = "这是一段用来测试折行的中文段落，".repeat(6);
    std::fs::write(
        ws.join("README.md"),
        format!(
            "# Formulas 7777\n\na $x^2$ b\n\n$$\\int_0^1 f$$\n\n$\\frac{{a}}{{$\n\n\
             wrong $x \\undefinedcs y$ here\n\ntail after errors 8888\n\n\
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
    wait_for(&mut gui, "README in the center", 30, |h| find(h, "Formulas 7777"));
    if find_exact(&gui, "# Formulas 7777", CENTER).is_some() {
        chord(&mut gui, Modifiers::ALT, Key::E);
    }
    // The first formula needs the LaTeX format built in memory (seconds in a debug build).
    let inline = wait_for(&mut gui, "x^2 typeset", 240, |h| {
        let strut = struts(h).into_iter().find(|s| s.text.starts_with("a "))?;
        (boxes_in(h, strut.rect).len() >= 2).then_some(strut)
    });

    // 1. Inline: boxes inside the strut; `x` (the leftmost box) on the baseline of `a`.
    let boxes = boxes_in(&gui, inline.rect);
    let x_box = boxes
        .iter()
        .min_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap();
    let a_baseline = inline.baseline_of('a').expect("glyph a");
    assert!(
        (x_box.bottom() - a_baseline).abs() <= 1.0,
        "x box bottom {} vs text baseline {a_baseline}",
        x_box.bottom()
    );
    assert!(
        inline.baseline_of('b') == Some(a_baseline),
        "a and b share the row baseline"
    );

    // 2. Display: its own block between `a x^2 b` and the next paragraph, centered.
    let below = find(&gui, "\\frac{a}{").expect("unfinished formula source");
    let display: Vec<Rect> = formula_shapes(&gui)
        .into_iter()
        .filter(|r| r.top() > inline.rect.bottom() && r.bottom() < below.top())
        .collect();
    assert!(!display.is_empty(), "display formula drawn");
    let ink = display.iter().fold(Rect::NOTHING, |acc, r| acc.union(*r));
    let column_center = inline.origin.x + inline.wrap_width / 2.0;
    assert!(
        (ink.center().x - column_center).abs() <= 2.0,
        "display ink center {} vs column center {column_center}: {display:?}, column from {} wide {}",
        ink.center().x,
        inline.origin.x,
        inline.wrap_width
    );

    // 3. Unfinished: muted source with `…`; wrong: danger-colored source with TeX's message on
    // hover; the text after them is not lost.
    let sections = colored_sections(&gui);
    let color_of = |needle: &str| {
        sections
            .iter()
            .find(|(text, _)| text == needle)
            .map(|(_, color)| *color)
    };
    let body = color_of("a ").expect("body text color");
    let unfinished = color_of("\\frac{a}{…").expect("unfinished source with an ellipsis");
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

    // 4. The CJK paragraph wraps; its fraction (two glyph boxes and the rule) sits in its strut.
    let cjk_strut = wait_for(&mut gui, "CJK paragraph", 20, |h| {
        struts(h).into_iter().find(|s| s.text.contains("其中比值"))
    });
    assert!(cjk_strut.rows >= 2, "CJK paragraph wraps: {} rows", cjk_strut.rows);
    let fraction = boxes_in(&gui, cjk_strut.rect);
    assert!(fraction.len() >= 3, "a, b and the rule: {fraction:?}");

    // 5. Pixels: the strut and the display block hold ink.
    let image = gui.render().expect("wgpu frame");
    let scale = image.width() as f32 / WINDOW.x;
    let ink_pixels = |rect: Rect| {
        let mut dark = 0;
        for y in (rect.top() * scale) as u32..(rect.bottom() * scale).ceil() as u32 {
            for x in (rect.left() * scale) as u32..(rect.right() * scale).ceil() as u32 {
                let [r, g, b, _] = image.get_pixel(x, y).0;
                if u32::from(r) + u32::from(g) + u32::from(b) < 3 * 160 {
                    dark += 1;
                }
            }
        }
        dark
    };
    assert!(ink_pixels(inline.rect) > 0, "x^2 has ink");
    assert!(ink_pixels(ink.expand(1.0)) > 0, "display formula has ink");
    close(gui);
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
                        rect: Rect::from_min_size(
                            min,
                            egui::vec2(glyph.advance_width, row.size.y),
                        ),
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

/// The small rect shapes the formula painter draws (outlined glyph boxes and filled rules) in
/// the center view.
///
/// Example: `x^2` -> two outlined boxes.
fn formula_shapes(h: &Harness<'static, Gui>) -> Vec<Rect> {
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut |shape| {
            if let Shape::Rect(rect) = shape {
                let r = rect.rect;
                let small = r.width() < 80.0 && r.height() < 80.0;
                if small && CENTER.contains(&r.center().x) && r.top() > 40.0 {
                    out.push(r);
                }
            }
        });
    }
    out
}

/// Formula shapes inside `strut` (1 px tolerance). Example: the strut of `x^2` -> two boxes.
fn boxes_in(h: &Harness<'static, Gui>, strut: Rect) -> Vec<Rect> {
    formula_shapes(h)
        .into_iter()
        .filter(|r| strut.expand(1.0).contains_rect(*r))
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
