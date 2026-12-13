//! The interpreter of the instruction model: the graphics state stack
//! (`q`/`Q`, PDF 32000-1 §8.4.2), the current path and its painting
//! (§8.5.3), clipping (§8.5.4: the clip takes effect after the painting
//! operator), colors and the dvips color stack, TeX material, and the
//! containers.
//!
//! Spaces: the device is pixels, y down, origin at the box's reference
//! point (absolute; the canvas is a rectangle of it). The top level's
//! user space is bp, y up, origin at the reference point. A container
//! op at TeX position `(x, y)` (sp, y down, relative to its parent's
//! origin) has its origin at user point `(x, -y) / SP_PER_BP` of the
//! parent's current space; TeX material inside it is placed the same
//! way. A text box maps its contents by its matrix around that origin
//! (dvipdfmx's `pdf:btrans` about the current point).
//!
//! The renderer runs twice: a measuring pass (no `Raster`) collects the
//! device bounds of everything painted, within clips; the raster pass
//! paints into a canvas of that size (`paint.rs`).

use std::rc::Rc;

use texmath::Font;
use texmath::pgf::{Color, ColorSpace, FillRule as PgfRule, Matrix, Op, SP_PER_BP};

use crate::coverage::{FillRule, Rasterizer};
use crate::formula::GlyphSource;

use super::blend::BlendMode;
use super::canvas::Layer;
use super::color::{self, BLACK};
use super::geometry::{PathBuilder, rect_path};
use super::mask::IRect;
use super::matrix::{self, compose, translate};
use super::state::{DBox, GState, Paint};

/// The raster pass's canvas and scratch buffers.
pub struct Raster {
    /// The canvas: absolute device pixels `[x0, y0, x1, y1]`.
    pub canvas: IRect,
    /// Layers being painted; the last is the target, the first the page.
    pub layers: Vec<Layer>,
    /// Coverage accumulation, reused for every shape.
    pub rasterizer: Rasterizer,
    /// Coverage of the last rasterized shape.
    pub cov: Vec<f32>,
}

/// Interprets instructions, measuring (no `raster`) or painting.
pub struct Renderer<'a, G: GlyphSource + ?Sized> {
    /// The box's fonts, indexed by `Op::Glyph::font`.
    pub fonts: &'a [Font],
    /// Glyph outlines.
    pub glyphs: &'a G,
    /// The top level's user space (bp, y up) to device pixels.
    pub base: Matrix,
    /// The canvas when painting; `None` in the measuring pass.
    pub raster: Option<Raster>,
    /// Measuring pass: device bounds of everything painted so far.
    pub bounds: Option<DBox>,
    /// The dvips color stack (`color push`/`color pop`).
    pub color_stack: Vec<Color>,
    /// What the renderer could not do (unknown blend modes, calculator
    /// code that does not compile, pattern tiles over the limit).
    pub problems: Vec<String>,
    /// Glyphs without outline.
    pub missing_glyphs: usize,
}

/// A TeX position (sp, y down) as a user-space translation (bp, y up).
/// Example: `(65781, 0)` -> `translate(1.0, 0.0)` (65781 sp ≈ 1 bp).
pub fn tex_offset(x: i32, y: i32) -> Matrix {
    translate(x as f64 / SP_PER_BP, -(y as f64) / SP_PER_BP)
}

/// The coverage rule of a model fill rule.
/// Example: `EvenOdd` -> `FillRule::EvenOdd`.
pub fn rule(r: PgfRule) -> FillRule {
    match r {
        PgfRule::NonZero => FillRule::NonZero,
        PgfRule::EvenOdd => FillRule::EvenOdd,
    }
}

/// The device color space of a color operand.
/// Example: `Cmyk(..)` -> `ColorSpace::Cmyk`.
fn space_of(c: &Color) -> ColorSpace {
    match c {
        Color::Gray(_) => ColorSpace::Gray,
        Color::Rgb(..) => ColorSpace::Rgb,
        Color::Cmyk(..) => ColorSpace::Cmyk,
    }
}

/// The initial color of a color space (§8.6.8): black, or nothing for
/// a pattern space. Example: `Rgb` -> `Paint::Color(BLACK)`.
fn initial_paint(cs: &ColorSpace) -> Paint {
    match cs {
        ColorSpace::Pattern(_) => Paint::None,
        _ => Paint::Color(BLACK),
    }
}

/// The paint of `sc`/`scn` operands in color space `cs`.
/// Example: `[/Pattern /DeviceRGB]`, `[1 0 0]` + pattern -> red uncolored pattern.
fn paint_of(
    cs: &ColorSpace,
    components: &[f64],
    pattern: Option<&Rc<texmath::pgf::Pattern>>,
) -> Paint {
    match (cs, pattern) {
        (ColorSpace::Pattern(base), Some(p)) => {
            let c = base
                .as_deref()
                .and_then(|b| color::components(b, components))
                .unwrap_or(BLACK);
            Paint::Pattern(p.clone(), c)
        }
        (ColorSpace::Pattern(_), None) => Paint::None,
        (_, _) => color::components(cs, components).map_or(Paint::Color(BLACK), Paint::Color),
    }
}

impl<'a, G: GlyphSource + ?Sized> Renderer<'a, G> {
    /// Runs a container's instructions starting from `gs` (the
    /// container is a graphics-state scope: nothing leaks out).
    /// Example: `[MoveTo, LineTo, Stroke]` -> the line painted.
    pub fn run(&mut self, ops: &[Op], gs: GState) {
        let mut gs = gs;
        let mut saved: Vec<GState> = Vec::new();
        let mut path = PathBuilder::default();
        let mut pending_clip: Option<FillRule> = None;
        for op in ops {
            match op {
                Op::MoveTo { x, y } => path.move_to(*x, *y),
                Op::LineTo { x, y } => path.line_to(*x, *y),
                Op::CurveTo {
                    x1,
                    y1,
                    x2,
                    y2,
                    x3,
                    y3,
                } => path.curve_to(*x1, *y1, *x2, *y2, *x3, *y3),
                Op::CurveToV { x2, y2, x3, y3 } => path.curve_v(*x2, *y2, *x3, *y3),
                Op::CurveToY { x1, y1, x3, y3 } => path.curve_y(*x1, *y1, *x3, *y3),
                Op::Rect {
                    x,
                    y,
                    width,
                    height,
                } => path.rect(*x, *y, *width, *height),
                Op::ClosePath => path.close(),
                Op::Stroke | Op::CloseStroke => {
                    if matches!(op, Op::CloseStroke) {
                        path.close();
                    }
                    self.stroke_path(&gs, &path.path);
                    self.end_path(&mut gs, &mut path, &mut pending_clip);
                }
                Op::Fill(r) => {
                    self.fill_path(&gs, &path.path, rule(*r));
                    self.end_path(&mut gs, &mut path, &mut pending_clip);
                }
                Op::FillStroke(r) | Op::CloseFillStroke(r) => {
                    if matches!(op, Op::CloseFillStroke(_)) {
                        path.close();
                    }
                    self.fill_path(&gs, &path.path, rule(*r));
                    self.stroke_path(&gs, &path.path);
                    self.end_path(&mut gs, &mut path, &mut pending_clip);
                }
                Op::EndPath => self.end_path(&mut gs, &mut path, &mut pending_clip),
                Op::Clip(r) => pending_clip = Some(rule(*r)),
                Op::Save => saved.push(gs.clone()),
                Op::Restore => {
                    // A Q without its q in this container changes nothing.
                    if let Some(g) = saved.pop() {
                        gs = g;
                    }
                }
                Op::Transform(m) => gs.ctm = compose(&gs.ctm, m),
                Op::LineWidth(w) => gs.line_width = *w,
                Op::LineCap(c) => gs.line_cap = *c,
                Op::LineJoin(j) => gs.line_join = *j,
                Op::MiterLimit(m) => gs.miter_limit = *m,
                Op::Dash { array, phase } => {
                    gs.dash = (!array.is_empty()).then(|| (array.clone(), *phase));
                }
                Op::ExtGState(e) => {
                    if let Some(a) = e.stroke_alpha {
                        gs.stroke_alpha = a.clamp(0.0, 1.0) as f32;
                    }
                    if let Some(a) = e.fill_alpha {
                        gs.fill_alpha = a.clamp(0.0, 1.0) as f32;
                    }
                    if let Some(name) = &e.blend_mode {
                        gs.blend = BlendMode::from_name(name).unwrap_or_else(|| {
                            self.problems.push(format!("blend mode {name}"));
                            BlendMode::Normal
                        });
                    }
                }
                Op::FillColor(c) => {
                    gs.fill_space = space_of(c);
                    gs.fill = Paint::Color(color::rgb(c));
                }
                Op::StrokeColor(c) => {
                    gs.stroke_space = space_of(c);
                    gs.stroke = Paint::Color(color::rgb(c));
                }
                Op::FillColorSpace(cs) => {
                    gs.fill = initial_paint(cs);
                    gs.fill_space = cs.clone();
                }
                Op::StrokeColorSpace(cs) => {
                    gs.stroke = initial_paint(cs);
                    gs.stroke_space = cs.clone();
                }
                Op::FillColorN {
                    components,
                    pattern,
                } => {
                    let p = pattern.as_ref().map(|p| Rc::new((**p).clone()));
                    gs.fill = paint_of(&gs.fill_space, components, p.as_ref());
                }
                Op::StrokeColorN {
                    components,
                    pattern,
                } => {
                    let p = pattern.as_ref().map(|p| Rc::new((**p).clone()));
                    gs.stroke = paint_of(&gs.stroke_space, components, p.as_ref());
                }
                Op::ColorPush(Some(c)) => {
                    self.color_stack.push(*c);
                    set_text_color(&mut gs, c);
                }
                // A color not understood: the current one again, so the
                // matching pop leaves the outer color on top.
                Op::ColorPush(None) => {
                    let c = self.color_stack.last().copied().unwrap_or(Color::Gray(0.0));
                    self.color_stack.push(c);
                }
                Op::ColorSet(c) => {
                    match self.color_stack.last_mut() {
                        Some(top) => *top = *c,
                        None => self.color_stack.push(*c),
                    }
                    set_text_color(&mut gs, c);
                }
                Op::ColorPop => {
                    self.color_stack.pop();
                    let c = self.color_stack.last().copied().unwrap_or(Color::Gray(0.0));
                    set_text_color(&mut gs, &c);
                }
                Op::Glyph { x, y, font, code } => self.glyph(&gs, *x, *y, *font, *code),
                Op::Rule {
                    x,
                    y,
                    width,
                    height,
                } => {
                    // Top-left corner (x, y), extending right and down.
                    let (x0, y1) = (*x as f64 / SP_PER_BP, -(*y as f64) / SP_PER_BP);
                    let (x1, y0) = (
                        (*x as f64 + *width as f64) / SP_PER_BP,
                        -(*y as f64 + *height as f64) / SP_PER_BP,
                    );
                    self.fill_path(&gs, &rect_path(x0, y0, x1, y1), FillRule::NonZero);
                }
                Op::Picture { x, y, ops } => {
                    let mut g = gs.clone();
                    g.ctm = compose(&gs.ctm, &tex_offset(*x, *y));
                    self.run(ops, g);
                }
                Op::TextBox {
                    x,
                    y,
                    matrix: m,
                    ops,
                } => {
                    let mut g = gs.clone();
                    g.ctm = compose(&compose(&gs.ctm, &tex_offset(*x, *y)), m);
                    self.run(ops, g);
                }
                Op::SoftMask {
                    x,
                    y,
                    width,
                    height,
                    depth,
                    ops,
                } => self.soft_mask(&mut gs, *x, *y, [*width, *height, *depth], ops),
                Op::Group {
                    x,
                    y,
                    bbox,
                    isolated,
                    knockout,
                    ops,
                } => self.group(&gs, *x, *y, *bbox, *isolated, *knockout, ops),
                Op::Shading {
                    x,
                    y,
                    width,
                    height,
                    shading,
                } => self.shading(&gs, *x, *y, *width, *height, shading),
                Op::Mark { .. } => {}
                // Listed by `texmath::pgf::unsupported`; nothing to draw.
                Op::Unsupported(_) => {}
            }
        }
    }

    /// Ends the current path after painting or `n`: a pending `W`/`W*`
    /// intersects the clip with it (§8.5.4), then the path is cleared.
    /// Example: `W n` on a rectangle -> later paint limited to it.
    fn end_path(
        &mut self,
        gs: &mut GState,
        path: &mut PathBuilder,
        pending: &mut Option<FillRule>,
    ) {
        if let Some(r) = pending.take() {
            let dev = super::geometry::map(&path.path, &gs.ctm);
            self.clip(gs, &dev, r);
        }
        path.clear();
    }

    /// Paints one glyph with the nonstroking paint: its outline (1000
    /// units per em, y up) scaled to the font's size at TeX position
    /// `(x, y)` of the current space.
    /// Example: `cmr10` `x` at `(0, 0)` -> the glyph on the baseline at the origin.
    fn glyph(&mut self, gs: &GState, x: i32, y: i32, font: usize, code: u8) {
        let Some(f) = self.fonts.get(font) else {
            self.missing_glyphs += 1;
            return;
        };
        let Some(outline) = self.glyphs.outline(f, code) else {
            self.missing_glyphs += 1;
            return;
        };
        let k = f.size as f64 / SP_PER_BP / 1000.0;
        let m = compose(
            &compose(&gs.ctm, &tex_offset(x, y)),
            &[k, 0.0, 0.0, k, 0.0, 0.0],
        );
        let dev = super::geometry::map(&outline, &m);
        let paint = gs.fill.clone();
        self.paint(gs, &dev, FillRule::NonZero, &paint, gs.fill_alpha);
    }

    /// A soft mask (`gsdv1:smask`): the luminosity of `ops` rendered at
    /// `(x, y)` under the current transformation, composited over a
    /// black backdrop (§11.6.5.2, `/S /Luminosity`, `BC` black: 0
    /// outside the extent `[0, w] × [-d, h]`), becomes the state's soft
    /// mask. The contents are not painted.
    /// Example: a white disc as contents -> paint shows only inside it.
    fn soft_mask(&mut self, gs: &mut GState, x: i32, y: i32, [w, h, d]: [i32; 3], ops: &[Op]) {
        let mctm = compose(&gs.ctm, &tex_offset(x, y));
        let extent = rect_path(
            0.0,
            -(d as f64) / SP_PER_BP,
            w as f64 / SP_PER_BP,
            h as f64 / SP_PER_BP,
        );
        let dev = super::geometry::map(&extent, &mctm);
        let bb = dev.bbox().map(|b| {
            [
                b.min.x as f64,
                b.min.y as f64,
                b.max.x as f64,
                b.max.y as f64,
            ]
        });
        gs.mask_box = Some(bb.unwrap_or([0.0; 4]));
        if self.raster.is_some() {
            gs.soft_mask = Some(Rc::new(self.render_mask(mctm, &dev, ops)));
        }
    }

    /// A transparency group (`gsdv1:group`, §11.4, §11.6.6): `ops` with
    /// alpha 1, blend mode Normal and no soft mask, clipped to the
    /// bounding box, composed on their own (isolated or on a copy of the
    /// backdrop, knockout or not), then composited as one object with
    /// the current nonstroking alpha, soft mask and blend mode.
    /// Example: two overlapping 50% discs in a group with opacity 0.5 ->
    /// the overlap no darker than the rest.
    #[allow(clippy::too_many_arguments)]
    fn group(
        &mut self,
        gs: &GState,
        x: i32,
        y: i32,
        bbox: [f64; 4],
        isolated: bool,
        knockout: bool,
        ops: &[Op],
    ) {
        let gctm = compose(&gs.ctm, &tex_offset(x, y));
        let mut g = gs.clone();
        g.ctm = gctm;
        g.fill_alpha = 1.0;
        g.stroke_alpha = 1.0;
        g.blend = BlendMode::Normal;
        g.soft_mask = None;
        g.mask_box = None;
        let dev = super::geometry::map(&rect_path(bbox[0], bbox[1], bbox[2], bbox[3]), &gctm);
        self.clip(&mut g, &dev, FillRule::NonZero);
        if self.raster.is_none() {
            self.run(ops, g);
            return;
        }
        self.paint_group(gs, g, isolated, knockout, ops);
    }

    /// A shading (`gsdv1:shade`): painted over `[0, w] × [0, h]` (sp) of
    /// its space, whose origin is `(x, y)`, with the nonstroking alpha
    /// (`sh`, §8.7.4.2). Calculator code that does not compile paints
    /// nothing and is reported.
    /// Example: an axial shading 2cm wide -> a 2cm gradient rectangle.
    fn shading(&mut self, gs: &GState, x: i32, y: i32, w: i32, h: i32, s: &texmath::pgf::Shading) {
        let sctm = compose(&gs.ctm, &tex_offset(x, y));
        let rect = rect_path(0.0, 0.0, w as f64 / SP_PER_BP, h as f64 / SP_PER_BP);
        let dev = super::geometry::map(&rect, &sctm);
        if self.raster.is_none() {
            self.grow(gs, &dev);
            return;
        }
        let sampler = match super::shading::Sampler::new(s) {
            Ok(v) => v,
            Err(e) => {
                self.problems.push(e.to_string());
                return;
            }
        };
        let Some(inverse) = matrix::invert(&sctm) else {
            return;
        };
        self.paint_source(
            gs,
            &dev,
            FillRule::NonZero,
            &super::paint::Source::Shading(&sampler, inverse),
            gs.fill_alpha,
        );
    }
}

/// Sets the fill and stroke colors as a dvips color special does
/// (dvipdfmx's `pdf:bcolor`: both, in the special's color space).
/// Example: `color push rgb 1 0 0` -> red fill and stroke.
fn set_text_color(gs: &mut GState, c: &Color) {
    let rgb = color::rgb(c);
    gs.fill = Paint::Color(rgb);
    gs.stroke = Paint::Color(rgb);
    gs.fill_space = space_of(c);
    gs.stroke_space = space_of(c);
}
