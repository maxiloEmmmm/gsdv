//! Exact-area coverage rasterizer by signed-area accumulation (the
//! scheme of font-rs, stb_truetype v2 and ab_glyph_rasterizer).
//!
//! Every edge adds, in each pixel row it crosses, the signed area that
//! lies to the right of it inside that row, as differences between
//! neighbouring pixels: a pixel's coverage is the running sum of its row
//! up to it. A straight edge's contribution is a trapezoid, computed
//! exactly, so the coverage of a polygon is its exact area per pixel.
//!
//! Winding: an edge going down adds `+dy`, going up `-dy`; a pixel's
//! value is the (area-weighted) winding number `w`. The non-zero rule
//! (PDF 32000-1 §8.5.3.3.2) outputs `min(|w|, 1)`: pixels split between
//! several overlapping shapes get the sum of their areas (clamped), as
//! in the rasterizers above. The even-odd rule (§8.5.3.3.3) outputs the
//! distance of `|w|` to the nearest even number, `1 - |(|w| mod 2) - 1|`:
//! exact where a pixel is inside or outside every edge, the triangle
//! wave of the area elsewhere (FreeType's smooth rasterizer does the
//! same).
//!
//! Each row keeps two slack cells past the image (`stride = width + 2`):
//! an edge at `x = width` writes there and nothing leaks into the next
//! row, so every row's sum starts at zero.

use crate::flatten::{Polygon, flatten};
use crate::path::{Path, Point, Transform};

/// Which points of a shape are inside (PDF 32000-1 §8.5.3.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FillRule {
    /// Non-zero winding number.
    NonZero,
    /// Odd winding number.
    EvenOdd,
}

/// Accumulation buffer for one image; fill shapes, then read coverage.
#[derive(Clone, Debug)]
pub struct Rasterizer {
    /// Image width in pixels.
    width: usize,
    /// Image height in pixels.
    height: usize,
    /// Cells per row: `width + 2` (see module docs).
    stride: usize,
    /// Signed area differences, `stride * height` cells.
    acc: Vec<f32>,
    /// Scratch for flattening one path, kept between calls.
    poly: Polygon,
}

impl Rasterizer {
    /// An empty `width × height` image.
    /// Example: `Rasterizer::new(3, 2).coverage()` -> six zeros.
    pub fn new(width: usize, height: usize) -> Rasterizer {
        let stride = width + 2;
        Rasterizer {
            width,
            height,
            stride,
            acc: vec![0.0; stride * height],
            poly: Polygon::new(),
        }
    }

    /// Clears the image and resizes it, keeping the buffers' memory.
    /// Example: `reset(30, 30)` -> an empty 30×30 image.
    pub fn reset(&mut self, width: usize, height: usize) {
        self.width = width;
        self.height = height;
        self.stride = width + 2;
        self.acc.clear();
        self.acc.resize(self.stride * height, 0.0);
    }

    /// Image width in pixels. Example: `new(3, 2).width()` -> `3`.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Image height in pixels. Example: `new(3, 2).height()` -> `2`.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Fills `path` mapped by `t` (font units to pixels), flattened to
    /// `tolerance` pixels, as one shape: its contours are oriented so that
    /// its net area is positive (outer contours fill, counter-wound
    /// contours cut holes), whatever direction the font draws them in, so
    /// that overlapping shapes add up instead of cancelling.
    /// Example: a 10×10 square at `(0.5, 0.5)` -> total coverage 100.
    pub fn fill_path(&mut self, path: &Path, t: &Transform, tolerance: f32) {
        let mut poly = std::mem::take(&mut self.poly);
        poly.clear();
        flatten(path, t, tolerance, &mut poly);
        self.fill_polygon(&poly);
        self.poly = poly;
    }

    /// Fills closed polygons (pixel coordinates) as one shape, oriented
    /// like [`Rasterizer::fill_path`].
    /// Example: triangle `(0,0) (4,0) (0,4)` -> total coverage 8.
    pub fn fill_polygon(&mut self, poly: &Polygon) {
        // Net coverage the edges would add: -Σ mid_x·dy (a rectangle
        // whose left edge goes down adds +area).
        let mut net = 0.0f64;
        for c in poly.contours() {
            for (i, &p) in c.iter().enumerate() {
                let q = c[(i + 1) % c.len()];
                net -= 0.5 * (p.x + q.x) as f64 * (q.y - p.y) as f64;
            }
        }
        let sign = if net < 0.0 { -1.0 } else { 1.0 };
        for c in poly.contours() {
            for (i, &p) in c.iter().enumerate() {
                self.edge(p, c[(i + 1) % c.len()], sign);
            }
        }
    }

    /// Fills the rectangle `[x0, x1] × [y0, y1]` (pixels, y down) with
    /// exact fractional coverage at its edges; positive winding, so it
    /// joins glyphs it overlaps. Parts outside the image are dropped.
    /// Example: `(0.25, 1, 2.25, 1.3)` -> pixel (0,1) gets 0.225, (1,1) 0.3.
    pub fn fill_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        self.edge(Point::new(x0, y0), Point::new(x0, y1), 1.0);
        self.edge(Point::new(x1, y1), Point::new(x1, y0), 1.0);
    }

    /// Adds one straight edge `p0 -> p1` times `sign` (±1). Rows outside
    /// the image are clipped; x is clamped to `[0, width]` per row (shapes
    /// are meant to lie inside, the clamp absorbs rounding; a sloped edge
    /// crossing the side of the image is approximate in that row).
    /// Example: `(1,0) -> (1,2)`, sign 1 -> rows 0 and 1 covered from x=1 on.
    fn edge(&mut self, p0: Point, p1: Point, sign: f32) {
        let w = self.width as f32;
        if p0.y == p1.y || p0.y.is_nan() || p1.y.is_nan() {
            return; // Horizontal edges carry no winding.
        }
        let (dir, xa, ya, xb, yb) = if p0.y < p1.y {
            (sign, p0.x, p0.y, p1.x, p1.y)
        } else {
            (-sign, p1.x, p1.y, p0.x, p0.y)
        };
        let top = ya.max(0.0);
        let bottom = yb.min(self.height as f32);
        if top >= bottom {
            return;
        }
        let dxdy = (xb - xa) / (yb - ya);
        let x_at = |y: f32| (xa + (y - ya) * dxdy).clamp(0.0, w);
        let mut x = x_at(top);
        let first = top as usize;
        let last = (bottom.ceil() as usize).min(self.height);
        for row in first..last {
            let y_top = (row as f32).max(top);
            let y_bottom = ((row + 1) as f32).min(bottom);
            // The edge's own end where it ends in this row, not re-derived.
            let xnext = if y_bottom >= yb {
                xb.clamp(0.0, w)
            } else {
                x_at(y_bottom)
            };
            let line = &mut self.acc[row * self.stride..(row + 1) * self.stride];
            span(line, x, xnext, (y_bottom - y_top) * dir);
            x = xnext;
        }
    }

    /// Per-pixel coverage in `[0, 1]`, row-major.
    /// Example: after `fill_rect(0,0,1,1)` on 2×1 -> `[1.0, 0.0]`.
    pub fn coverage(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.width * self.height);
        self.each_row(|v| out.push(v));
        out
    }

    /// Per-pixel coverage as 8-bit alpha (`round(255·coverage)`), row-major.
    /// Example: half-covered pixel -> `128`.
    pub fn alpha(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.width * self.height);
        self.each_row(|v| out.push((v * 255.0 + 0.5) as u8));
        out
    }

    /// Per-pixel coverage in `[0, 1]` under `rule`, row-major, into
    /// `out` (cleared first, its memory kept).
    /// Example: two overlapping squares, `EvenOdd` -> 0 where they overlap.
    pub fn coverage_into(&self, rule: FillRule, out: &mut Vec<f32>) {
        out.clear();
        out.reserve(self.width * self.height);
        match rule {
            FillRule::NonZero => self.each_row(|v| out.push(v)),
            FillRule::EvenOdd => self.each_winding(|w| {
                let m = w.abs() % 2.0;
                out.push(if m > 1.0 { 2.0 - m } else { m });
            }),
        }
    }

    /// Calls `f` with every pixel's coverage in row-major order: the
    /// running sum of its row, `min(|sum|, 1)`.
    /// Example: row cells `[0.5, 0.5, -1]` -> `0.5, 1.0`.
    fn each_row(&self, mut f: impl FnMut(f32)) {
        self.each_winding(|w| f(w.abs().min(1.0)));
    }

    /// Calls `f` with every pixel's area-weighted winding number in
    /// row-major order (the running sum of its row).
    /// Example: row cells `[0.5, 1.5, -2]` -> `0.5, 2.0`.
    fn each_winding(&self, mut f: impl FnMut(f32)) {
        for row in self.acc.chunks_exact(self.stride.max(1)).take(self.height) {
            let mut sum = 0.0f32;
            for &d in &row[..self.width] {
                sum += d;
                f(sum);
            }
        }
    }
}

/// Adds the area differences of one edge piece inside one row: it runs
/// from `x` to `xnext` (both in `[0, width]`) while covering `d` of the
/// row's height (signed by direction). Cell `i` gets the change, from
/// pixel `i - 1` to pixel `i`, of the area right of the edge.
/// Example: vertical piece at `x = 1.5`, `d = 1` -> cells 1, 2 get `0.5`, `0.5`.
fn span(line: &mut [f32], x: f32, xnext: f32, d: f32) {
    let (x0, x1) = if x < xnext { (x, xnext) } else { (xnext, x) };
    let x0floor = x0.floor();
    let x0i = x0floor as usize;
    let x1ceil = x1.ceil();
    let x1i = x1ceil as usize;
    if x1i <= x0i + 1 {
        // Within one pixel column: the trapezoid's area right of the
        // edge in that column is d·(1 - mid), with mid its mean x offset.
        let xmf = 0.5 * (x + xnext) - x0floor;
        line[x0i] += d - d * xmf;
        line[x0i + 1] += d * xmf;
    } else {
        // Across columns: the area left of the edge grows quadratically
        // in the first and last column and linearly in between.
        let s = 1.0 / (x1 - x0);
        let x0f = x0 - x0floor;
        let a0 = 0.5 * s * (1.0 - x0f) * (1.0 - x0f);
        let x1f = x1 - x1ceil + 1.0;
        let am = 0.5 * s * x1f * x1f;
        line[x0i] += d * a0;
        if x1i == x0i + 2 {
            line[x0i + 1] += d * (1.0 - a0 - am);
        } else {
            let a1 = s * (1.5 - x0f);
            line[x0i + 1] += d * (a1 - a0);
            for cell in &mut line[x0i + 2..x1i - 1] {
                *cell += d * s;
            }
            let a2 = a1 + (x1i - x0i - 3) as f32 * s;
            line[x1i - 1] += d * (1.0 - a2 - am);
        }
        line[x1i] += d * am;
    }
}

#[cfg(test)]
#[path = "coverage_test.rs"]
mod tests;
