//! Path construction (PDF 32000-1 §8.5.2, table 59) into a user-space
//! [`Path`], and paths mapped by affine matrices.

use texmath::pgf::Matrix;

use crate::path::{Path, PathOp, Point};

use super::matrix;

/// The current path being built.
#[derive(Clone, Debug, Default)]
pub struct PathBuilder {
    /// The path so far, user space.
    pub path: Path,
    /// Start of the current subpath.
    start: (f64, f64),
    /// The current point.
    cur: (f64, f64),
}

impl PathBuilder {
    /// Forgets the path (after painting or `n`).
    /// Example: after `clear()`, `path.ops` is empty.
    pub fn clear(&mut self) {
        self.path.ops.clear();
    }

    /// `m`: begins a subpath. Example: `move_to(1, 2)` -> `MoveTo(1,2)`.
    pub fn move_to(&mut self, x: f64, y: f64) {
        self.path.move_to(x as f32, y as f32);
        self.start = (x, y);
        self.cur = (x, y);
    }

    /// `l`. Example: `line_to(3, 4)` -> `LineTo(3,4)`.
    pub fn line_to(&mut self, x: f64, y: f64) {
        self.path.line_to(x as f32, y as f32);
        self.cur = (x, y);
    }

    /// `c`. Example: `curve_to(0,1, 1,1, 1,0)` -> `CubicTo(..)`.
    pub fn curve_to(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, x3: f64, y3: f64) {
        self.path.cubic_to(
            x1 as f32, y1 as f32, x2 as f32, y2 as f32, x3 as f32, y3 as f32,
        );
        self.cur = (x3, y3);
    }

    /// `v`: the first control point is the current point.
    /// Example: at `(0,0)`, `curve_v(1,1, 2,0)` -> `CubicTo((0,0),(1,1),(2,0))`.
    pub fn curve_v(&mut self, x2: f64, y2: f64, x3: f64, y3: f64) {
        let (x1, y1) = self.cur;
        self.curve_to(x1, y1, x2, y2, x3, y3);
    }

    /// `y`: the second control point is the end point.
    /// Example: `curve_y(1,1, 2,0)` -> `CubicTo((1,1),(2,0),(2,0))`.
    pub fn curve_y(&mut self, x1: f64, y1: f64, x3: f64, y3: f64) {
        self.curve_to(x1, y1, x3, y3, x3, y3);
    }

    /// `re`: `m`, three `l`, `h` (§8.5.2.1, table 59).
    /// Example: `rect(0, 0, 2, 1)` -> a closed rectangle subpath.
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.move_to(x, y);
        self.line_to(x + w, y);
        self.line_to(x + w, y + h);
        self.line_to(x, y + h);
        self.close();
    }

    /// `h`: closes the current subpath with a straight segment to its
    /// start; the current point becomes the start. Until `PathOp::Close`
    /// lands (TikZ T2a) the segment is an explicit `LineTo`, which the
    /// temporary stroker reads as a closed contour.
    /// Example: after `m 0 0, l 1 0`, `close()` -> `LineTo(0,0)`.
    pub fn close(&mut self) {
        if self.path.ops.is_empty() {
            return;
        }
        let (x, y) = self.start;
        self.path.line_to(x as f32, y as f32);
        self.cur = self.start;
    }
}

/// `path` with every point mapped by `m` (Bézier curves map to Bézier
/// curves under affine maps).
/// Example: `translate(1, 0)` on `LineTo(1, 1)` -> `LineTo(2, 1)`.
pub fn map(path: &Path, m: &Matrix) -> Path {
    let f = |p: Point| {
        let (x, y) = matrix::apply(m, p.x as f64, p.y as f64);
        Point::new(x as f32, y as f32)
    };
    Path {
        ops: path
            .ops
            .iter()
            .map(|op| match *op {
                PathOp::MoveTo(p) => PathOp::MoveTo(f(p)),
                PathOp::LineTo(p) => PathOp::LineTo(f(p)),
                PathOp::CubicTo(a, b, c) => PathOp::CubicTo(f(a), f(b), f(c)),
            })
            .collect(),
    }
}

/// `path` moved by `(dx, dy)` in place.
/// Example: `(1, 2)` on `MoveTo(0, 0)` -> `MoveTo(1, 2)`.
pub fn shift(path: &mut Path, dx: f32, dy: f32) {
    let f = |p: &mut Point| {
        p.x += dx;
        p.y += dy;
    };
    for op in &mut path.ops {
        match op {
            PathOp::MoveTo(p) | PathOp::LineTo(p) => f(p),
            PathOp::CubicTo(a, b, c) => {
                f(a);
                f(b);
                f(c);
            }
        }
    }
}

/// The closed rectangle `[x0, x1] × [y0, y1]` as a path.
/// Example: `rect_path(0, 0, 1, 1)` -> a unit square contour.
pub fn rect_path(x0: f64, y0: f64, x1: f64, y1: f64) -> Path {
    let mut p = Path::new();
    p.rect(x0 as f32, y0 as f32, x1 as f32, y1 as f32);
    p
}
