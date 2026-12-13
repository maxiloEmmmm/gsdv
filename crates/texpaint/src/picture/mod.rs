//! TikZ/PGF pictures as RGBA images: texmath's PGF instruction model
//! (`texmath::pgf::parse`) rendered by the PDF imaging model (ISO
//! 32000-1): graphics state and CTM, path construction and painting
//! (non-zero and even-odd), clipping, strokes (`crate::stroke`, in user
//! space), device gray/RGB/CMYK colors and the dvips color stack,
//! constant alpha, the 16 blend modes, transparency groups (isolated,
//! knockout), luminosity soft masks (PGF's fadings), axial, radial and
//! function-based shadings (type 2/3/4 functions, a PostScript
//! calculator), tiling patterns (colored and uncolored), and TeX glyphs
//! (a [`GlyphSource`]) and rules in text boxes.
//!
//! Modules: `interp` (instructions, state, containers), `paint` (shapes
//! with sources, clips, groups, soft masks, tiles), `canvas` (layers and
//! compositing), `blend`, `mask`, `state`, `geometry` (paths), `matrix`,
//! `color`, `shading`, `function`, `calculator`.
//!
//! The image is premultiplied RGBA8 on transparent, cropped to the ink,
//! with the pixel corner of the TeX reference point (`origin`, as
//! [`crate::Coverage`]); composited over the host's background it shows
//! the picture as a PDF viewer shows it on white paper.

mod blend;
mod calculator;
mod canvas;
mod color;
mod function;
mod geometry;
mod interp;
mod mask;
mod matrix;
mod paint;
mod shading;
mod state;

use texmath::Font;
use texmath::pgf::{Op, SP_PER_BP, unsupported};

use crate::coverage::Rasterizer;
use crate::formula::{GlyphSource, TooLarge};

use canvas::Layer;
use interp::{Raster, Renderer};
use state::GState;

/// A rendered picture.
#[derive(Clone, PartialEq, Debug)]
pub struct PictureImage {
    /// Width in pixels (0 without ink).
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel corner of the TeX reference point in image coordinates;
    /// may lie outside the image.
    pub origin: (i32, i32),
    /// Premultiplied `R G B A` bytes, row-major, `4 · width · height`.
    pub rgba: Vec<u8>,
    /// What was not drawn: the model's unsupported instructions
    /// (`texmath::pgf::unsupported`) and what the renderer could not do
    /// (e.g. `PostScript function: unknown operator min`).
    pub unsupported: Vec<String>,
    /// Glyphs left out: font index out of range or no outline.
    pub missing_glyphs: usize,
}

impl PictureImage {
    /// The ink's pixel box `[x0, y0, x1, y1]` relative to the reference
    /// point's pixel corner (x1, y1 exclusive), `None` without ink.
    /// Example: a 10×4 image with origin `(2, 3)` -> `[-2, -3, 8, 1]`.
    pub fn ink_box(&self) -> Option<[i32; 4]> {
        (self.width > 0 && self.height > 0).then(|| {
            let (ox, oy) = self.origin;
            [-ox, -oy, self.width as i32 - ox, self.height as i32 - oy]
        })
    }
}

/// Renders a picture's instructions: `ops` from `texmath::pgf::parse`,
/// `fonts` the box's fonts (`MathBox::fonts`), `px_per_sp` pixels per
/// TeX scaled point (e.g. `4.0 / 65536.0` for 4 px/pt). Fails without
/// painting when the ink's box would have more than `max_pixels` pixels.
/// Example: `\tikz \fill[red] (0,0) rectangle (1,1);` at 4 px/pt -> a
/// red square of about 114×114 px, origin at its bottom-left corner.
pub fn render_picture<G: GlyphSource + ?Sized>(
    ops: &[Op],
    fonts: &[Font],
    glyphs: &G,
    px_per_sp: f64,
    max_pixels: usize,
) -> Result<PictureImage, TooLarge> {
    let s = px_per_sp * SP_PER_BP;
    let base = [s, 0.0, 0.0, -s, 0.0, 0.0];
    let renderer = |raster| Renderer {
        fonts,
        glyphs,
        base,
        raster,
        bounds: None,
        color_stack: Vec::new(),
        problems: Vec::new(),
        missing_glyphs: 0,
    };
    let mut model: Vec<String> = unsupported(ops).into_iter().map(str::to_string).collect();

    // Pass 1: the bounds of the ink.
    let mut measure = renderer(None);
    measure.run(ops, GState::new(base));
    let canvas = match measure.bounds {
        Some(b) => paint::pixel_rect(b),
        None => {
            model.extend(measure.problems);
            return Ok(PictureImage {
                width: 0,
                height: 0,
                origin: (0, 0),
                rgba: Vec::new(),
                unsupported: model,
                missing_glyphs: measure.missing_glyphs,
            });
        }
    };
    let pixels = (canvas[2] - canvas[0]) as u64 * (canvas[3] - canvas[1]) as u64;
    if pixels > max_pixels as u64 {
        return Err(TooLarge { pixels });
    }

    // Pass 2: paint.
    let mut r = renderer(Some(Raster {
        canvas,
        layers: vec![Layer::new(canvas)],
        rasterizer: Rasterizer::new(0, 0),
        cov: Vec::new(),
    }));
    r.run(ops, GState::new(base));
    let page = r
        .raster
        .take()
        .and_then(|mut x| x.layers.pop())
        .expect("the page layer");
    model.extend(r.problems);
    Ok(crop(&page, model, r.missing_glyphs))
}

/// The page layer as premultiplied RGBA8, cropped to the pixels with
/// alpha (an empty image when there are none).
/// Example: a layer with one opaque pixel -> a 1×1 image.
fn crop(page: &Layer, unsupported: Vec<String>, missing_glyphs: usize) -> PictureImage {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    // Alpha that rounds to at least 1 of 255.
    let inked = |p: &canvas::Px| p[3] >= 0.5 / 255.0;
    let [x0, y0, x1, _] = page.rect;
    let w = (x1 - x0).max(1) as usize;
    let mut ink: Option<[usize; 4]> = None;
    for (j, row) in page.px.chunks_exact(w).enumerate() {
        let Some(first) = row.iter().position(inked) else {
            continue;
        };
        let last = row.iter().rposition(inked).unwrap_or(first) + 1;
        ink = Some(match ink {
            Some(b) => [b[0].min(first), b[1], b[2].max(last), j + 1],
            None => [first, j, last, j + 1],
        });
    }
    let Some([ix0, iy0, ix1, iy1]) = ink else {
        return PictureImage {
            width: 0,
            height: 0,
            origin: (0, 0),
            rgba: Vec::new(),
            unsupported,
            missing_glyphs,
        };
    };
    let (iw, ih) = (ix1 - ix0, iy1 - iy0);
    let mut rgba = vec![0u8; iw * ih * 4];
    for (out, row) in rgba
        .chunks_exact_mut(iw * 4)
        .zip(page.px.chunks_exact(w).skip(iy0))
    {
        for (o, p) in out.chunks_exact_mut(4).zip(&row[ix0..ix1]) {
            if !inked(p) {
                continue; // Stays transparent (zeros).
            }
            let a = q(p[3]);
            // Premultiplied channels never exceed alpha.
            o.copy_from_slice(&[q(p[0]).min(a), q(p[1]).min(a), q(p[2]).min(a), a]);
        }
    }
    let (ix0, iy0) = (x0 + ix0 as i32, y0 + iy0 as i32);
    PictureImage {
        width: iw as u32,
        height: ih as u32,
        origin: (-ix0, -iy0),
        rgba,
        unsupported,
        missing_glyphs,
    }
}
