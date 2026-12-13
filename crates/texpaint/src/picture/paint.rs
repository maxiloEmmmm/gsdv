//! Painting primitives of the renderer: a device-space shape filled
//! with a source (a color, a pattern's tiles, a shading) under the
//! graphics state's clip, alpha, soft mask and blend mode; clipping
//! paths; strokes; soft-mask and group rendering; pattern tiles.
//!
//! Per shape: its device bounding box within the clip and soft-mask
//! extents (measuring pass: added to the bounds), the pixel rectangle of
//! that box within the canvas and the target layer, the exact-area
//! coverage of the shape there (`Rasterizer`, non-zero or even-odd), and
//! per pixel: shape = coverage × clip, opacity = alpha × soft mask, the
//! source's color, composited into the target layer (`canvas.rs`).

use std::rc::Rc;

use texmath::pgf::{Matrix, Op, Pattern};

use crate::coverage::FillRule;
use crate::flatten::DEFAULT_TOLERANCE;
use crate::formula::GlyphSource;
use crate::path::{Path, Transform};
use crate::{Dash, LineCap, LineJoin, StrokeStyle, stroke};

use super::canvas::Layer;
use super::color::{self, Rgb};
use super::geometry::{map, rect_path, shift};
use super::interp::Renderer;
use super::mask::{self, IRect, Mask};
use super::matrix::{self, compose, translate};
use super::shading::Sampler;
use super::state::{DBox, GState, Paint, meet};

/// Most tiles one pattern fill may paint; beyond, the fill is skipped
/// and reported (a cell far smaller than a pixel).
const MAX_TILES: usize = 200_000;

/// Where the color of a painted pixel comes from.
pub enum Source<'s> {
    /// A device color.
    Solid(Rgb),
    /// A colored pattern's tiles, painted into a layer over the shape's
    /// rectangle: their color and alpha.
    Tiles(&'s Layer),
    /// An uncolored pattern's tiles: their alpha, in the given color.
    Uncolored(&'s Layer, Rgb),
    /// A shading and the map from device pixels to its space.
    Shading(&'s Sampler, Matrix),
}

/// The device box of a path's ink, `None` without segments.
/// Example: a unit square at the origin -> `Some([0, 0, 1, 1])`.
pub fn dbox(p: &Path) -> Option<DBox> {
    p.bbox().map(|b| {
        [
            b.min.x as f64,
            b.min.y as f64,
            b.max.x as f64,
            b.max.y as f64,
        ]
    })
}

/// The pixels touched by a device box, rounded out (empty for an
/// inverted box). Example: `[0.5, 0.5, 2.1, 3]` -> `[0, 0, 3, 3]`.
pub fn pixel_rect(b: DBox) -> IRect {
    let c = |v: f64| v.clamp(-1e9, 1e9);
    [
        c(b[0]).floor() as i32,
        c(b[1]).floor() as i32,
        c(b[2]).ceil() as i32,
        c(b[3]).ceil() as i32,
    ]
}

/// The stroke style of the graphics state in user space (PDF `w`, `J`,
/// `j`, `M`, `d`); `w 0` stays 0, the hairline case of [`stroke`].
/// Example: `w 2`, `J 1` -> width 2, round caps.
fn stroke_style(gs: &GState) -> StrokeStyle {
    StrokeStyle {
        width: gs.line_width as f32,
        cap: LineCap::from_pdf(gs.line_cap),
        join: LineJoin::from_pdf(gs.line_join),
        miter_limit: gs.miter_limit as f32,
        dash: gs.dash.as_ref().map(|(a, p)| Dash {
            array: a.iter().map(|&v| v as f32).collect(),
            phase: *p as f32,
        }),
    }
}

impl<'a, G: GlyphSource + ?Sized> Renderer<'a, G> {
    /// Fills a user-space path with the nonstroking paint.
    /// Example: `0 0 10 10 re f` -> a 10 bp square.
    pub fn fill_path(&mut self, gs: &GState, user: &Path, rule: FillRule) {
        let dev = map(user, &gs.ctm);
        let paint = gs.fill.clone();
        self.paint(gs, &dev, rule, &paint, gs.fill_alpha);
    }

    /// Strokes a user-space path with the stroking paint: the outline is
    /// made in user space (line width and dashes in user units), then
    /// mapped by the CTM and filled non-zero. `w 0`, the thinnest line
    /// (§8.4.3.2), is stroked in device space instead (the hairline
    /// contract of [`stroke`]): width one pixel, caps and joins kept, dash
    /// lengths times the CTM's mean scale `√|det|`.
    /// Example: a line with `w 2` under a 2× scale -> 4 bp wide.
    pub fn stroke_path(&mut self, gs: &GState, user: &Path) {
        if matches!(gs.stroke, Paint::None) || user.ops.is_empty() {
            return;
        }
        let mut style = stroke_style(gs);
        let dev = if style.is_hairline() {
            let k = matrix::mean_scale(&gs.ctm) as f32;
            style.width = 1.0;
            if let Some(d) = &mut style.dash {
                d.array.iter_mut().for_each(|v| *v *= k);
                d.phase *= k;
            }
            stroke(&map(user, &gs.ctm), &style, DEFAULT_TOLERANCE)
        } else {
            let tol = DEFAULT_TOLERANCE as f64 / matrix::max_scale(&gs.ctm).max(1e-12);
            map(&stroke(user, &style, tol as f32), &gs.ctm)
        };
        let paint = gs.stroke.clone();
        self.paint(gs, &dev, FillRule::NonZero, &paint, gs.stroke_alpha);
    }

    /// Paints a device-space shape with a paint.
    /// Example: `Paint::Color(red)` -> the shape in red.
    pub fn paint(&mut self, gs: &GState, dev: &Path, rule: FillRule, paint: &Paint, alpha: f32) {
        match paint {
            Paint::None => {}
            Paint::Color(c) => self.paint_source(gs, dev, rule, &Source::Solid(*c), alpha),
            Paint::Pattern(p, c) => {
                if self.raster.is_none() {
                    self.grow(gs, dev);
                    return;
                }
                let Some(r) = self.region(gs, dev) else {
                    return;
                };
                let tiles = self.render_tiles(p, r);
                let src = if p.paint_type == 2 {
                    Source::Uncolored(&tiles, *c)
                } else {
                    Source::Tiles(&tiles)
                };
                self.paint_source(gs, dev, rule, &src, alpha);
            }
        }
    }

    /// Measuring pass: adds the shape's box within the clip and soft
    /// mask extents to the bounds.
    /// Example: a square inside a smaller clip -> the clip's box.
    pub fn grow(&mut self, gs: &GState, dev: &Path) {
        let Some(b) = meet(dbox(dev), gs.paint_box()).filter(|_| dbox(dev).is_some()) else {
            return;
        };
        if b[2] <= b[0] || b[3] <= b[1] {
            return;
        }
        self.bounds = Some(match self.bounds {
            Some(a) => [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ],
            None => b,
        });
    }

    /// Raster pass: the pixel rectangle a shape may paint, within clip,
    /// soft mask extent, canvas and target layer; `None` when empty.
    /// Example: a shape outside the canvas -> `None`.
    fn region(&self, gs: &GState, dev: &Path) -> Option<IRect> {
        let raster = self.raster.as_ref()?;
        let b = meet(Some(dbox(dev)?), gs.paint_box())?;
        let top = raster.layers.last()?;
        let r = mask::intersect(mask::intersect(pixel_rect(b), raster.canvas), top.rect);
        (!mask::is_empty(r)).then_some(r)
    }

    /// Rasterizes a device shape over pixel rectangle `r` into the
    /// raster's coverage buffer (row-major over `r`).
    /// Example: a shape covering `r` -> all ones.
    fn rasterize(&mut self, dev: &Path, r: IRect, rule: FillRule) {
        let Some(raster) = self.raster.as_mut() else {
            return;
        };
        let (w, h) = ((r[2] - r[0]) as usize, (r[3] - r[1]) as usize);
        let mut local = dev.clone();
        shift(&mut local, -r[0] as f32, -r[1] as f32);
        raster.rasterizer.reset(w, h);
        raster
            .rasterizer
            .fill_path(&local, &Transform::IDENTITY, DEFAULT_TOLERANCE);
        raster.rasterizer.coverage_into(rule, &mut raster.cov);
    }

    /// Paints a device shape with a source into the target layer (module
    /// docs); in the measuring pass, adds it to the bounds.
    /// Example: a solid red square at alpha 0.5 -> half-transparent red.
    pub fn paint_source(
        &mut self,
        gs: &GState,
        dev: &Path,
        rule: FillRule,
        src: &Source,
        alpha: f32,
    ) {
        if self.raster.is_none() {
            self.grow(gs, dev);
            return;
        }
        let Some(r) = self.region(gs, dev) else {
            return;
        };
        self.rasterize(dev, r, rule);
        let raster = self.raster.as_mut().expect("raster pass");
        let top = raster.layers.last_mut().expect("a target layer");
        let w = (r[2] - r[0]) as usize;
        for y in r[1]..r[3] {
            let row = (y - r[1]) as usize * w;
            for x in r[0]..r[2] {
                let mut shape = raster.cov[row + (x - r[0]) as usize];
                if shape <= 0.0 {
                    continue;
                }
                if let Some(c) = &gs.clip {
                    shape *= c.at(x, y);
                    if shape <= 0.0 {
                        continue;
                    }
                }
                let mut opacity = alpha;
                if let Some(m) = &gs.soft_mask {
                    opacity *= m.at(x, y);
                }
                let cs = match src {
                    Source::Solid(c) => *c,
                    Source::Tiles(l) | Source::Uncolored(l, _) => {
                        let Some(j) = l.index(x, y) else { continue };
                        let p = l.px[j];
                        if p[3] <= 0.0 {
                            continue;
                        }
                        opacity *= p[3];
                        match src {
                            Source::Uncolored(_, c) => *c,
                            _ => [p[0] / p[3], p[1] / p[3], p[2] / p[3]],
                        }
                    }
                    Source::Shading(s, inv) => {
                        let (u, v) = matrix::apply(inv, x as f64 + 0.5, y as f64 + 0.5);
                        match s.color_at(u, v) {
                            Some(c) => c,
                            None => continue,
                        }
                    }
                };
                let i = top.index(x, y).expect("region inside the layer");
                top.composite(i, cs, shape, opacity, gs.blend);
            }
        }
    }

    /// Intersects the clip with a device shape (§8.5.4): the clip box
    /// shrinks to the shape's box, and in the raster pass the clip mask
    /// becomes the shape's coverage times the old mask.
    /// Example: a disc after a square -> their intersection.
    pub fn clip(&mut self, gs: &mut GState, dev: &Path, rule: FillRule) {
        let b = meet(Some(dbox(dev).unwrap_or([0.0; 4])), gs.clip_box).expect("a box");
        gs.clip_box = Some(b);
        let Some(raster) = self.raster.as_ref() else {
            return;
        };
        let r = mask::intersect(pixel_rect(b), raster.canvas);
        if mask::is_empty(r) {
            gs.clip = Some(Rc::new(Mask::empty()));
            return;
        }
        self.rasterize(dev, r, rule);
        let raster = self.raster.as_ref().expect("raster pass");
        let mut data = raster.cov.clone();
        if let Some(old) = &gs.clip {
            let w = (r[2] - r[0]) as usize;
            for y in r[1]..r[3] {
                for x in r[0]..r[2] {
                    data[(y - r[1]) as usize * w + (x - r[0]) as usize] *= old.at(x, y);
                }
            }
        }
        gs.clip = Some(Rc::new(Mask { rect: r, data }));
    }

    /// Renders a soft mask's contents (mask space `mctm`, extent `dev`
    /// in device space) and returns their luminosity over black, limited
    /// to the extent.
    /// Example: contents filled white over the whole extent -> all ones.
    pub fn render_mask(&mut self, mctm: Matrix, dev: &Path, ops: &[Op]) -> Mask {
        let Some(raster) = self.raster.as_ref() else {
            return Mask::empty();
        };
        let Some(b) = dbox(dev) else {
            return Mask::empty();
        };
        let r = mask::intersect(pixel_rect(b), raster.canvas);
        if mask::is_empty(r) {
            return Mask::empty();
        }
        self.raster
            .as_mut()
            .expect("raster pass")
            .layers
            .push(Layer::new(r));
        let mut g = GState::new(mctm);
        g.clip_box = Some(b);
        self.run(ops, g);
        let layer = self
            .raster
            .as_mut()
            .expect("raster pass")
            .layers
            .pop()
            .expect("the mask layer");
        self.rasterize(dev, r, FillRule::NonZero);
        let cov = &self.raster.as_ref().expect("raster pass").cov;
        // Over an opaque black backdrop the premultiplied color is the
        // composite's color.
        let data = layer
            .px
            .iter()
            .zip(cov)
            .map(|(p, c)| color::luminosity([p[0], p[1], p[2]]).clamp(0.0, 1.0) * c)
            .collect();
        Mask { rect: r, data }
    }

    /// Raster pass of a transparency group: `ops` into a group layer
    /// (state `g`, already clipped to the group's box), then the result
    /// composited into the target with `gs`'s nonstroking alpha, soft
    /// mask and blend mode.
    /// Example: an isolated group of one opaque square at `ca 0.5` -> the
    /// square at half opacity.
    pub fn paint_group(
        &mut self,
        gs: &GState,
        g: GState,
        isolated: bool,
        knockout: bool,
        ops: &[Op],
    ) {
        let Some(raster) = self.raster.as_mut() else {
            return;
        };
        let Some(b) = meet(g.clip_box, gs.paint_box()) else {
            return;
        };
        let top = raster.layers.last().expect("a target layer");
        let r = mask::intersect(mask::intersect(pixel_rect(b), raster.canvas), top.rect);
        if mask::is_empty(r) {
            return;
        }
        let layer = Layer::group(r, isolated, knockout, top);
        raster.layers.push(layer);
        self.run(ops, g);
        let raster = self.raster.as_mut().expect("raster pass");
        let mut layer = raster.layers.pop().expect("the group layer");
        layer.finish_group();
        let top = raster.layers.last_mut().expect("a target layer");
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                let p = layer.px[layer.index(x, y).expect("inside")];
                if p[3] <= 0.0 {
                    continue;
                }
                let mut opacity = gs.fill_alpha;
                if let Some(m) = &gs.soft_mask {
                    opacity *= m.at(x, y);
                }
                let cs = [p[0] / p[3], p[1] / p[3], p[2] / p[3]];
                let i = top.index(x, y).expect("inside");
                top.composite(i, cs, p[3].min(1.0), opacity, gs.blend);
            }
        }
    }

    /// The tiles of a tiling pattern (§8.7.3.1) over pixel rectangle `r`
    /// in a layer of their own: the cell's operators run once per tile
    /// whose bounding box meets `r`, in pattern space (`/Matrix` to the
    /// top level's space) moved by `(i·XStep, j·YStep)`, clipped to the
    /// cell's `/BBox`.
    /// Example: a 4pt checker cell over 20pt -> 25 tiles.
    pub fn render_tiles(&mut self, p: &Pattern, r: IRect) -> Layer {
        let m = compose(&self.base, &p.matrix);
        let Some(inv) = matrix::invert(&m) else {
            return Layer::new(r);
        };
        // The rectangle in pattern space.
        let corners = [
            (r[0] as f64, r[1] as f64),
            (r[2] as f64, r[1] as f64),
            (r[0] as f64, r[3] as f64),
            (r[2] as f64, r[3] as f64),
        ]
        .map(|(x, y)| matrix::apply(&inv, x, y));
        let (u0, u1) = (
            corners.iter().map(|c| c.0).fold(f64::MAX, f64::min),
            corners.iter().map(|c| c.0).fold(f64::MIN, f64::max),
        );
        let (v0, v1) = (
            corners.iter().map(|c| c.1).fold(f64::MAX, f64::min),
            corners.iter().map(|c| c.1).fold(f64::MIN, f64::max),
        );
        let [bx0, by0, bx1, by1] = p.bbox;
        let (bx0, bx1) = (bx0.min(bx1), bx0.max(bx1));
        let (by0, by1) = (by0.min(by1), by0.max(by1));
        let (xs, ys) = (p.x_step.abs(), p.y_step.abs());
        if xs == 0.0 || ys == 0.0 {
            return Layer::new(r);
        }
        // Tiles i with [bx0, bx1] + i·xs meeting [u0, u1].
        let (i0, i1) = (((u0 - bx1) / xs).ceil(), ((u1 - bx0) / xs).floor());
        let (j0, j1) = (((v0 - by1) / ys).ceil(), ((v1 - by0) / ys).floor());
        let count = (i1 - i0 + 1.0).max(0.0) * (j1 - j0 + 1.0).max(0.0);
        if count > MAX_TILES as f64 {
            self.problems.push(format!(
                "pattern of {count} tiles over the limit {MAX_TILES}"
            ));
            return Layer::new(r);
        }
        let raster = self.raster.as_mut().expect("raster pass");
        raster.layers.push(Layer::new(r));
        let cell = rect_path(bx0, by0, bx1, by1);
        let region = [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64];
        let mut j = j0;
        while j <= j1 {
            let mut i = i0;
            while i <= i1 {
                let tm = compose(&m, &translate(i * xs, j * ys));
                let mut g = GState::new(tm);
                g.clip_box = Some(region);
                let dev = map(&cell, &tm);
                self.clip(&mut g, &dev, FillRule::NonZero);
                self.run(&p.ops, g);
                i += 1.0;
            }
            j += 1.0;
        }
        self.raster
            .as_mut()
            .expect("raster pass")
            .layers
            .pop()
            .expect("the tile layer")
    }
}
