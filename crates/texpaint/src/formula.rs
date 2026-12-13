//! One coverage image per typeset formula: texmath's draw list (glyphs
//! and rules in sp, y down) filled at exact fractional positions.
//!
//! Glyph outlines come in font units with y up and `FontMatrix` 0.001
//! (1000 units = the font's size), so a glyph of a font used at
//! `size` sp is scaled by `size · px_per_sp / 1000` pixels per unit and
//! flipped. The image covers the ink: the union of the placed outline
//! bounding boxes and the rules, widened to whole pixels. Because the
//! image starts at a whole pixel, the formula's reference point (left
//! end of its baseline) sits on a pixel corner, `origin`; a host that
//! puts `origin` on a physical pixel gets the glyphs at the same
//! fractional positions as here.

use texmath::{DrawItem, Font};

use crate::coverage::Rasterizer;
use crate::flatten::DEFAULT_TOLERANCE;
use crate::path::{Path, Rect, Transform};

/// Where glyph outlines come from (Type 1 fonts later, boxes in tests).
pub trait GlyphSource {
    /// The outline of character `code` of `font` in font units (y up,
    /// 1000 units per em), `None` if the font or the glyph is missing.
    /// Example: `cmr10`, `b'x'` -> the outline of `x`.
    fn outline(&self, font: &Font, code: u8) -> Option<Path>;
}

/// A formula's coverage image.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Coverage {
    /// Width in pixels (0 when the formula has no ink).
    pub width: u32,
    /// Height in pixels (0 when the formula has no ink).
    pub height: u32,
    /// Pixel corner of the TeX reference point (left end of the
    /// baseline) in image coordinates; may lie outside the image.
    pub origin: (i32, i32),
    /// Coverage `0..=255` per pixel, row-major, `width · height` bytes.
    pub alpha: Vec<u8>,
    /// Glyphs left out: font index out of range or no outline.
    pub missing_glyphs: usize,
}

/// The ink would need more pixels than the caller allows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TooLarge {
    /// Width the image would have.
    pub width: u64,
    /// Height the image would have.
    pub height: u64,
}

impl std::fmt::Display for TooLarge {
    /// Example: `formula image 40000×300 px exceeds the limit`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "formula image {}×{} px exceeds the limit",
            self.width, self.height
        )
    }
}

impl std::error::Error for TooLarge {}

/// A glyph outline placed in absolute pixels (before the image offset).
struct Placed {
    /// The outline in font units.
    path: Path,
    /// Pixels per font unit.
    scale: f64,
    /// Glyph origin x in pixels.
    x: f64,
    /// Glyph origin (baseline) y in pixels, down.
    y: f64,
}

/// Rasterizes a formula: `draw` is `MathBox::draw_list()`, `fonts` the
/// box's `fonts`, `px_per_sp` the pixels per TeX scaled point (e.g.
/// `scale · pixels_per_point / 65536`). Fails without allocating the
/// image when it would have more than `max_pixels` pixels.
/// Example: `\hbox{$x$}` at 2 px/pt with box outlines -> an image as
/// large as the `x` box, `origin` on its baseline.
pub fn render<G: GlyphSource + ?Sized>(
    draw: &[DrawItem],
    fonts: &[Font],
    glyphs: &G,
    px_per_sp: f64,
    max_pixels: usize,
) -> Result<Coverage, TooLarge> {
    let mut placed: Vec<Placed> = Vec::new();
    let mut rules: Vec<[f64; 4]> = Vec::new();
    let mut ink: Option<[f64; 4]> = None;
    let mut missing_glyphs = 0;
    let grow = |ink: &mut Option<[f64; 4]>, r: [f64; 4]| {
        *ink = Some(match *ink {
            Some(a) => [
                a[0].min(r[0]),
                a[1].min(r[1]),
                a[2].max(r[2]),
                a[3].max(r[3]),
            ],
            None => r,
        });
    };
    for item in draw {
        match *item {
            DrawItem::Glyph { x, y, font, code } => {
                let Some(path) = fonts.get(font).and_then(|f| glyphs.outline(f, code)) else {
                    missing_glyphs += 1;
                    continue;
                };
                let Some(bb) = path.bbox() else {
                    continue; // An empty outline (a space) has no ink.
                };
                let scale = fonts[font].size as f64 * px_per_sp / 1000.0;
                let (gx, gy) = (x as f64 * px_per_sp, y as f64 * px_per_sp);
                grow(&mut ink, placed_box(bb, scale, gx, gy));
                placed.push(Placed {
                    path,
                    scale,
                    x: gx,
                    y: gy,
                });
            }
            DrawItem::Rule {
                x,
                y,
                width,
                height,
            } => {
                let r = [
                    x as f64 * px_per_sp,
                    y as f64 * px_per_sp,
                    (x as f64 + width as f64) * px_per_sp,
                    (y as f64 + height as f64) * px_per_sp,
                ];
                grow(&mut ink, r);
                rules.push(r);
            }
        }
    }
    let Some([x0, y0, x1, y1]) = ink else {
        return Ok(Coverage {
            width: 0,
            height: 0,
            origin: (0, 0),
            alpha: Vec::new(),
            missing_glyphs,
        });
    };
    let (ix0, iy0) = (x0.floor(), y0.floor());
    let (w, h) = ((x1.ceil() - ix0) as u64, (y1.ceil() - iy0) as u64);
    if w.saturating_mul(h) > max_pixels as u64 {
        return Err(TooLarge {
            width: w,
            height: h,
        });
    }
    let mut r = Rasterizer::new(w as usize, h as usize);
    for p in &placed {
        // Offsets in f64 first: absolute pixel positions can be large,
        // the f32 transform then only carries in-image coordinates.
        let t = Transform::glyph(p.scale as f32, (p.x - ix0) as f32, (p.y - iy0) as f32);
        r.fill_path(&p.path, &t, DEFAULT_TOLERANCE);
    }
    for q in &rules {
        r.fill_rect(
            (q[0] - ix0) as f32,
            (q[1] - iy0) as f32,
            (q[2] - ix0) as f32,
            (q[3] - iy0) as f32,
        );
    }
    Ok(Coverage {
        width: w as u32,
        height: h as u32,
        origin: (-ix0 as i32, -iy0 as i32),
        alpha: r.alpha(),
        missing_glyphs,
    })
}

/// The pixel rectangle `[x0, y0, x1, y1]` (y down) of an outline box in
/// font units placed at `(x, y)` with `scale` pixels per unit.
/// Example: box `(0,-10)-(500,700)`, scale 0.02, at `(3, 20)` -> `[3, 6, 13, 20.2]`.
fn placed_box(bb: Rect, scale: f64, x: f64, y: f64) -> [f64; 4] {
    [
        x + bb.min.x as f64 * scale,
        y - bb.max.y as f64 * scale,
        x + bb.max.x as f64 * scale,
        y - bb.min.y as f64 * scale,
    ]
}

#[cfg(test)]
#[path = "formula_test.rs"]
mod tests;
