use super::*;
use crate::box_glyphs::BoxGlyphs;
use texmath::{Node, NodeKind};

const PT: i32 = 65536;

/// `cmmi10` at 10pt.
fn font() -> Font {
    Font {
        name: "cmmi10".into(),
        design_size: 10 * PT,
        size: 10 * PT,
    }
}

/// A box carrying `fonts` and `specials` (the draw list is given apart).
fn mbox(fonts: Vec<Font>, specials: &[&str]) -> MathBox {
    MathBox {
        root: Node {
            kind: NodeKind::HBox,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            depth: 0,
            children: Vec::new(),
        },
        fonts,
        specials: specials.iter().map(|s| s.to_string()).collect(),
    }
}

/// A source with one glyph: code 1 is a 5pt × (4.3pt + 1pt depth) box.
fn source() -> BoxGlyphs {
    let mut g = BoxGlyphs::new();
    g.insert(&font(), 1, 5 * PT, 43 * PT / 10, PT);
    g
}

/// Sum of the alpha values as coverage.
fn ink(c: &Coverage) -> f64 {
    c.alpha.iter().map(|&a| a as f64 / 255.0).sum()
}

/// The only layer of a painting without colour specials.
fn single(p: Painting) -> Coverage {
    assert_eq!(p.layers.len(), 1);
    assert_eq!(p.layers[0].color, None);
    p.layers.into_iter().next().unwrap().coverage
}

#[test]
fn glyph_is_placed_at_its_fractional_position_with_y_flipped() {
    let px_per_sp = 2.0 / PT as f64; // 2 px per pt
    let draw = [DrawItem::Glyph {
        x: 5 * PT / 4, // 2.5 px
        y: 0,
        font: 0,
        code: 1,
    }];
    let b = mbox(vec![font()], &[]);
    let p = render(&draw, &b, &source(), px_per_sp, 1 << 20).unwrap();
    assert_eq!(p.missing_glyphs, 0);
    let c = single(p);
    // Ink x 2.5..12.5 -> pixels 2..13; y -8.6..2 -> -9..2.
    assert_eq!((c.width, c.height), (11, 11));
    assert_eq!(c.origin, (-2, 9));
    let w = c.width as usize;
    // Left column half covered, baseline row (y in [0,1) below origin) full.
    assert_eq!(c.alpha[5 * w], 128);
    assert_eq!(c.alpha[9 * w + 5], 255);
    // Top row: 0.6 of a pixel (ink starts at -8.6).
    assert_eq!(c.alpha[5], 153);
    assert!((ink(&c) - 10.0 * 10.6).abs() < 0.2, "{}", ink(&c));
}

#[test]
fn rules_and_glyphs_share_one_image() {
    let px_per_sp = 1.0 / PT as f64;
    let draw = [
        DrawItem::Rule {
            x: 0,
            y: -3 * PT,
            width: 20 * PT,
            height: PT / 2,
        },
        DrawItem::Glyph {
            x: 8 * PT,
            y: 5 * PT,
            font: 0,
            code: 1,
        },
    ];
    let b = mbox(vec![font()], &[]);
    let c = single(render(&draw, &b, &source(), px_per_sp, 1 << 20).unwrap());
    // Rule -3..-2.5, glyph 0.7..6 -> y -3..6; x 0..20.
    assert_eq!((c.width, c.height), (20, 9));
    assert_eq!(c.origin, (0, 3));
    let rule_row = &c.alpha[..20];
    assert!(rule_row.iter().all(|&a| a == 128), "{rule_row:?}");
    assert!((ink(&c) - (10.0 + 5.0 * 5.3)).abs() < 0.1, "{}", ink(&c));
}

#[test]
fn color_specials_split_layers_in_paint_order() {
    let px_per_sp = 1.0 / PT as f64;
    let rule = |x: i32| DrawItem::Rule {
        x: x * PT,
        y: -PT,
        width: 2 * PT,
        height: PT,
    };
    let special = |i: usize| DrawItem::Special {
        x: 0,
        y: 0,
        special: i,
    };
    // \fcolorbox-like: red frame, white background, black text, then the
    // text colour again after the pops; a second red run is its own layer.
    let b = mbox(
        vec![font()],
        &[
            "color push rgb 1 0 0",
            "color push gray 1",
            "color push gray 0",
            "color pop",
            "ps: something",
        ],
    );
    let draw = [
        rule(0),
        special(0),
        rule(2),
        special(1),
        rule(4),
        special(2),
        rule(6),
        rule(8),
        special(3),
        special(4),
        special(3),
        rule(10),
        special(3),
        special(3), // A stray pop leaves the text colour.
        rule(12),
    ];
    let p = render(&draw, &b, &source(), px_per_sp, 1 << 20).unwrap();
    let red = Some(Rgb {
        r: 1.0,
        g: 0.0,
        b: 0.0,
    });
    let gray = |v| Some(Rgb { r: v, g: v, b: v });
    let colors: Vec<Option<Rgb>> = p.layers.iter().map(|l| l.color).collect();
    assert_eq!(colors, [None, red, gray(1.0), gray(0.0), red, None]);
    // Each layer covers only its own ink, on the common pixel grid.
    let black = &p.layers[3].coverage;
    assert_eq!((black.width, black.height, black.origin), (4, 1, (-6, 1)));
    assert_eq!(p.layers[5].coverage.origin, (-12, 1));
}

#[test]
fn missing_glyphs_are_counted_and_empty_formula_has_no_layers() {
    let draw = [
        DrawItem::Glyph {
            x: 0,
            y: 0,
            font: 0,
            code: 2,
        },
        DrawItem::Glyph {
            x: 0,
            y: 0,
            font: 7,
            code: 1,
        },
    ];
    let b = mbox(vec![font()], &[]);
    let p = render(&draw, &b, &source(), 1.0 / PT as f64, 1 << 20).unwrap();
    assert_eq!(p.missing_glyphs, 2);
    assert!(p.layers.is_empty());
}

#[test]
fn oversized_image_is_refused() {
    let draw = [DrawItem::Rule {
        x: 0,
        y: 0,
        width: 4000 * PT,
        height: 4000 * PT,
    }];
    let b = mbox(Vec::new(), &[]);
    let e = render(&draw, &b, &source(), 1.0 / PT as f64, 1 << 20).unwrap_err();
    assert_eq!(e.pixels, 16_000_000);
}
