//! A stand-in glyph source that draws every character as its TFM box
//! (`[0, width] × [-depth, height]`), so the formula pipeline runs end to
//! end before real outlines (Type 1 fonts) are wired in.

use std::collections::HashMap;

use texmath::{Font, MathBox, Node, NodeKind};

use crate::formula::GlyphSource;
use crate::path::Path;

/// Per font name, per character code: `[width, height, depth]` in font
/// units (1000 per em).
type FontBoxes = Box<[Option<[f32; 3]>; 256]>;

/// Character boxes by font name and code.
#[derive(Clone, Default, Debug)]
pub struct BoxGlyphs {
    /// Boxes of the characters seen, keyed by TFM name.
    fonts: HashMap<String, FontBoxes>,
}

impl BoxGlyphs {
    /// No boxes yet. Example: `BoxGlyphs::new().outline(f, 0)` -> `None`.
    pub fn new() -> BoxGlyphs {
        BoxGlyphs::default()
    }

    /// Every glyph box of a typeset formula (its nodes' sizes).
    /// Example: `$x$` -> the box of `x` in `cmmi10`.
    pub fn from_math_box(b: &MathBox) -> BoxGlyphs {
        let mut g = BoxGlyphs::new();
        g.add_math_box(b);
        g
    }

    /// Adds the glyph boxes of `b`; boxes already known stay.
    /// Example: two formulas -> the characters of both.
    pub fn add_math_box(&mut self, b: &MathBox) {
        self.add_node(&b.root, &b.fonts);
    }

    /// Records character `code` of `font` with its TeX sizes in sp
    /// (converted to font units of the font's size).
    /// Example: `cmr10` at 10pt, `w = 5pt` -> width 500.
    pub fn insert(&mut self, font: &Font, code: u8, width: i32, height: i32, depth: i32) {
        let unit = 1000.0 / font.size.max(1) as f32;
        let boxes = self
            .fonts
            .entry(font.name.clone())
            .or_insert_with(|| Box::new([None; 256]));
        boxes[code as usize].get_or_insert([
            width as f32 * unit,
            height as f32 * unit,
            depth as f32 * unit,
        ]);
    }

    /// Records the glyphs in `n` and its children.
    /// Example: an hbox holding `x` -> `x` recorded.
    fn add_node(&mut self, n: &Node, fonts: &[Font]) {
        if let NodeKind::Glyph { font, code } = n.kind
            && let Some(f) = fonts.get(font)
        {
            self.insert(f, code, n.width, n.height, n.depth);
        }
        for c in &n.children {
            self.add_node(c, fonts);
        }
    }
}

impl GlyphSource for BoxGlyphs {
    /// The character's box as one contour (no contour for an empty box);
    /// `None` when the character is unknown.
    /// Example: `[500, 430, 0]` -> rectangle `(0,0)-(500,430)`.
    fn outline(&self, font: &Font, code: u8) -> Option<Path> {
        let [w, h, d] = self.fonts.get(&font.name)?[code as usize]?;
        let mut p = Path::new();
        if w > 0.0 && h + d > 0.0 {
            p.rect(0.0, -d, w, h);
        }
        Some(p)
    }
}
