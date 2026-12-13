//! Flattening outlines into polygons in pixel space.
//!
//! A cubic is cut into `n` pieces of equal parameter length `h = 1/n`
//! and every piece is replaced by its chord. Wang's formula picks `n`:
//! for any curve `B` and the chord `L` over `[t_i, t_i + h]`,
//! `B(t) - L(t) = -(t - t_i)(t_i + h - t)/2 · B''(ξ)` (a mean of `B''`
//! with a non-negative kernel), so `|B(t) - L(t)| <= h²/8 · max|B''|`.
//! For a cubic, `B''(t) = 6((1-t)·D0 + t·D1)` with
//! `D0 = P0 - 2P1 + P2`, `D1 = P1 - 2P2 + P3`, hence
//! `max|B''| <= 6·max(|D0|, |D1|) = 6M` and
//!
//! ```text
//! distance(curve, polyline) <= 3M / (4n²) <= tolerance
//!     when n = ceil(sqrt(3M / (4·tolerance)))
//! ```
//!
//! The bound holds for every point of the curve (it lies within
//! `tolerance` of its chord); the vertices lie on the curve. It is
//! applied after the transform, so the tolerance is in pixels.

use crate::path::{Path, PathOp, Point, Transform, cubic_point};

/// Default flattening tolerance in pixels: the largest distance between
/// a cubic and its polyline. Chords cut inside convex arcs, so the
/// polygon loses area; measured on a four-cubic circle (raster area vs
/// πr²):
///
/// | radius | 0.2 px | 0.05 px | 0.005 px |
/// |---|---|---|---|
/// | 5 px  | -4.49% | -1.11% | -0.09% |
/// | 15 px | -1.11% | -0.31% | -0.01% |
/// | 40 px | -0.48% | -0.11% | +0.01% |
///
/// 0.05 px keeps glyph-sized curves within about 1% of their area at
/// about the cost of 0.2 px (twice the segments, but edges are a small
/// part of the work: corpus p50 113 µs vs 106 µs at 2.8 px/pt).
pub const DEFAULT_TOLERANCE: f32 = 0.05;

/// Upper limit of pieces per cubic, against absurd coordinates; past it
/// the tolerance no longer holds.
pub const MAX_SEGMENTS: u32 = 1024;

/// Flattened contours: all points in one buffer, each contour a range.
/// Contours are closed implicitly (last point back to the first).
#[derive(Clone, Default, Debug)]
pub struct Polygon {
    /// Every contour's points, one after the other.
    pub points: Vec<Point>,
    /// Index in `points` where each contour starts.
    pub starts: Vec<usize>,
}

impl Polygon {
    /// An empty polygon. Example: `Polygon::new().contours().count()` -> `0`.
    pub fn new() -> Polygon {
        Polygon::default()
    }

    /// Removes every contour, keeping the buffers' memory.
    /// Example: after `clear()`, `points.len()` -> `0`.
    pub fn clear(&mut self) {
        self.points.clear();
        self.starts.clear();
    }

    /// The contours as point slices.
    /// Example: a flattened rectangle -> one slice of 4 points.
    pub fn contours(&self) -> impl Iterator<Item = &[Point]> {
        let ends = self
            .starts
            .iter()
            .skip(1)
            .copied()
            .chain([self.points.len()]);
        self.starts
            .iter()
            .zip(ends)
            .map(|(&s, e)| &self.points[s..e])
    }
}

/// Wang's formula: pieces a cubic needs so that the polyline stays within
/// `tolerance` of the curve (module docs), at least 1, at most
/// [`MAX_SEGMENTS`].
/// Example: a straight cubic -> `1`; `(0,0) (0,30) (30,30) (30,0)` at 0.2 -> `13`.
pub fn cubic_segments(p0: Point, p1: Point, p2: Point, p3: Point, tolerance: f32) -> u32 {
    let d0 = Point::new(p0.x - 2.0 * p1.x + p2.x, p0.y - 2.0 * p1.y + p2.y);
    let d1 = Point::new(p1.x - 2.0 * p2.x + p3.x, p1.y - 2.0 * p2.y + p3.y);
    let m = (d0.x * d0.x + d0.y * d0.y)
        .max(d1.x * d1.x + d1.y * d1.y)
        .sqrt();
    let n = (0.75 * m / tolerance.max(1e-6)).sqrt().ceil();
    if n.is_nan() {
        return 1;
    }
    (n as u32).clamp(1, MAX_SEGMENTS)
}

/// Appends `path`, mapped by `t`, to `out` as polygons whose distance to
/// the curves is at most `tolerance` pixels. Every `MoveTo` starts a
/// contour; an operation before the first `MoveTo` starts one at the
/// image of `(0, 0)`; after a `Close` the next segment starts a contour
/// at the closed one's start.
/// Example: `MoveTo(0,0) LineTo(1,0) LineTo(0,1)` -> one contour `[(0,0),(1,0),(0,1)]`.
pub fn flatten(path: &Path, t: &Transform, tolerance: f32, out: &mut Polygon) {
    let mut cur = t.apply(Point::default());
    let mut first = cur;
    let mut open = false;
    let start = |out: &mut Polygon, open: &mut bool, p: Point| {
        if !*open {
            out.starts.push(out.points.len());
            out.points.push(p);
            *open = true;
        }
    };
    for op in &path.ops {
        match *op {
            PathOp::MoveTo(p) => {
                cur = t.apply(p);
                first = cur;
                open = false;
            }
            PathOp::Close => {
                cur = first;
                open = false;
            }
            PathOp::LineTo(p) => {
                start(out, &mut open, cur);
                cur = t.apply(p);
                out.points.push(cur);
            }
            PathOp::CubicTo(c1, c2, p) => {
                start(out, &mut open, cur);
                let (p0, c1, c2, p3) = (cur, t.apply(c1), t.apply(c2), t.apply(p));
                let n = cubic_segments(p0, c1, c2, p3, tolerance);
                let step = 1.0 / n as f32;
                for i in 1..n {
                    out.points
                        .push(cubic_point(p0, c1, c2, p3, i as f32 * step));
                }
                // The end point exactly, not by evaluation.
                out.points.push(p3);
                cur = p3;
            }
        }
    }
}

#[cfg(test)]
#[path = "flatten_test.rs"]
mod tests;
