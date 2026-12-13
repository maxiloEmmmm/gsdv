//! Coverage images of a typeset formula: texmath's draw list (glyphs,
//! rules and specials in sp, y down) filled at exact fractional
//! positions, one image per colour run.
//!
//! Glyph outlines come in font units with y up and `FontMatrix` 0.001
//! (1000 units = the font's size), so a glyph of a font used at
//! `size` sp is scaled by `size · px_per_sp / 1000` pixels per unit and
//! flipped.
//!
//! Colour: the dvips colour specials (`color push …`, `color pop`, see
//! `texmath::color_special`) drive a stack whose bottom is "the text colour" (`None`, the
//! host's choice). Consecutive glyphs and rules of one colour form a
//! [`Layer`]; layers are in paint order, so `\fcolorbox{red}{white}{$x$}`
//! gives the red frame, the white background, then `x` on top, each in
//! the order TeX ships them. Without colour specials there is one layer.
//! Explicit colours stay as LaTeX means them: `\colorbox`'s content is
//! set in `\normalcolor` (`color push gray 0`), so it is black, not the
//! host's text colour; only ink outside every colour push is `None`.
//!
//! Each layer's image covers its ink: the union of its placed outline
//! bounding boxes and rules, widened to whole pixels. Because every image
//! starts at a whole pixel, the formula's reference point (left end of
//! its baseline) sits on a pixel corner of each, `origin`; a host that
//! puts `origin` on a physical pixel gets the glyphs at the same
//! fractional positions as here, and the layers aligned with each other.

use texmath::{ColorSpecial, DrawItem, Font, MathBox, color_special};

use crate::color::Rgb;
use crate::coverage::Rasterizer;
use crate::flatten::DEFAULT_TOLERANCE;
use crate::path::{Path, Rect, Transform};

/// Where glyph outlines come from (Type 1 fonts, boxes in tests).
pub trait GlyphSource {
    /// The outline of character `code` of `font` in font units (y up,
    /// 1000 units per em), `None` if the font or the glyph is missing.
    /// Example: `cmr10`, `b'x'` -> the outline of `x`.
    fn outline(&self, font: &Font, code: u8) -> Option<Path>;
}

/// One coverage image.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Coverage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel corner of the TeX reference point (left end of the
    /// baseline) in image coordinates; may lie outside the image.
    pub origin: (i32, i32),
    /// Coverage `0..=255` per pixel, row-major, `width · height` bytes.
    pub alpha: Vec<u8>,
}

/// The ink of one colour run.
#[derive(Clone, PartialEq, Debug)]
pub struct Layer {
    /// Its colour; `None` is the current text colour (the host tints it).
    pub color: Option<Rgb>,
    /// Its coverage.
    pub coverage: Coverage,
}

/// A rendered formula.
#[derive(Clone, PartialEq, Debug)]
pub struct Painting {
    /// Layers in paint order (later ones over earlier ones); empty when
    /// the formula has no ink.
    pub layers: Vec<Layer>,
    /// Glyphs left out: font index out of range or no outline.
    pub missing_glyphs: usize,
}

/// The ink would need more pixels than the caller allows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TooLarge {
    /// Pixels the layers would have together.
    pub pixels: u64,
}

impl std::fmt::Display for TooLarge {
    /// Example: `formula images of 40000000 px exceed the limit`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "formula images of {} px exceed the limit", self.pixels)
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

/// The items of one colour run, in absolute pixels.
struct Run {
    /// The run's colour (`None`: text colour).
    color: Option<Rgb>,
    /// Its glyphs.
    glyphs: Vec<Placed>,
    /// Its rules `[x0, y0, x1, y1]`.
    rules: Vec<[f64; 4]>,
    /// Union of its ink rectangles `[x0, y0, x1, y1]`.
    ink: Option<[f64; 4]>,
}

impl Run {
    /// Grows the ink rectangle. Example: `None` + `r` -> `Some(r)`.
    fn grow(&mut self, r: [f64; 4]) {
        self.ink = Some(match self.ink {
            Some(a) => [
                a[0].min(r[0]),
                a[1].min(r[1]),
                a[2].max(r[2]),
                a[3].max(r[3]),
            ],
            None => r,
        });
    }
}

/// Rasterizes a formula: `draw` is `MathBox::draw_list()`, `b` the box
/// (its `fonts` and `specials`), `px_per_sp` the pixels per TeX scaled
/// point (e.g. `scale · pixels_per_point / 65536`). Fails without
/// allocating images when the layers would have more than `max_pixels`
/// pixels together.
/// Example: `\hbox{$x$}` -> one layer, colour `None`, as large as `x`'s
/// ink; `\color{red}x` -> one layer, red.
pub fn render<G: GlyphSource + ?Sized>(
    draw: &[DrawItem],
    b: &MathBox,
    glyphs: &G,
    px_per_sp: f64,
    max_pixels: usize,
) -> Result<Painting, TooLarge> {
    let mut stack: Vec<Option<Rgb>> = vec![None];
    let mut runs: Vec<Run> = Vec::new();
    let mut missing_glyphs = 0;
    for item in draw {
        let color = *stack.last().unwrap_or(&None);
        // The run an ink item joins: the last one if it has this colour.
        let run = |runs: &mut Vec<Run>| -> usize {
            if runs.last().is_none_or(|r| r.color != color) {
                runs.push(Run {
                    color,
                    glyphs: Vec::new(),
                    rules: Vec::new(),
                    ink: None,
                });
            }
            runs.len() - 1
        };
        match *item {
            DrawItem::Glyph { x, y, font, code } => {
                let Some(path) = b.fonts.get(font).and_then(|f| glyphs.outline(f, code)) else {
                    missing_glyphs += 1;
                    continue;
                };
                let Some(bb) = path.bbox() else {
                    continue; // An empty outline (a space) has no ink.
                };
                let scale = b.fonts[font].size as f64 * px_per_sp / 1000.0;
                let (gx, gy) = (x as f64 * px_per_sp, y as f64 * px_per_sp);
                let i = run(&mut runs);
                runs[i].grow(placed_box(bb, scale, gx, gy));
                runs[i].glyphs.push(Placed {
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
                let i = run(&mut runs);
                runs[i].grow(r);
                runs[i].rules.push(r);
            }
            DrawItem::Special { special, .. } => {
                let text = b.specials.get(special).map_or("", String::as_str);
                match color_special(text) {
                    Some(ColorSpecial::Push(c)) => stack.push(c.as_ref().map(Rgb::of).or(color)),
                    // The bottom (text colour) stays: a stray pop is ignored.
                    Some(ColorSpecial::Pop) if stack.len() > 1 => {
                        stack.pop();
                    }
                    Some(ColorSpecial::Set(Some(c))) => {
                        if let Some(top) = stack.last_mut() {
                            *top = Some(Rgb::of(&c));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let pixels: u64 = runs
        .iter()
        .filter_map(|r| r.ink)
        .map(|[x0, y0, x1, y1]| {
            ((x1.ceil() - x0.floor()) as u64).saturating_mul((y1.ceil() - y0.floor()) as u64)
        })
        .fold(0u64, u64::saturating_add);
    if pixels > max_pixels as u64 {
        return Err(TooLarge { pixels });
    }
    let layers = runs
        .iter()
        .filter_map(|run| {
            Some(Layer {
                color: run.color,
                coverage: rasterize(run, run.ink?),
            })
        })
        .collect();
    Ok(Painting {
        layers,
        missing_glyphs,
    })
}

/// One run's coverage over its ink rectangle widened to whole pixels.
/// Example: a 10×8.6 px box at `(2.5, -8.6)` -> 11×9 px image, origin `(-2, 9)`.
fn rasterize(run: &Run, [x0, y0, x1, y1]: [f64; 4]) -> Coverage {
    let (ix0, iy0) = (x0.floor(), y0.floor());
    let (w, h) = ((x1.ceil() - ix0) as usize, (y1.ceil() - iy0) as usize);
    let mut r = Rasterizer::new(w, h);
    for p in &run.glyphs {
        // Offsets in f64 first: absolute pixel positions can be large,
        // the f32 transform then only carries in-image coordinates.
        let t = Transform::glyph(p.scale as f32, (p.x - ix0) as f32, (p.y - iy0) as f32);
        r.fill_path(&p.path, &t, DEFAULT_TOLERANCE);
    }
    for q in &run.rules {
        r.fill_rect(
            (q[0] - ix0) as f32,
            (q[1] - iy0) as f32,
            (q[2] - ix0) as f32,
            (q[3] - iy0) as f32,
        );
    }
    Coverage {
        width: w as u32,
        height: h as u32,
        origin: (-ix0 as i32, -iy0 as i32),
        alpha: r.alpha(),
    }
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
