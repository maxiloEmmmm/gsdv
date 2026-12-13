//! Path segments in f64 for stroking and dashing: straight lines and
//! cubics with their points, tangents, sub-pieces and arc length.
//!
//! Stroking works in f64 although paths are f32: end refinement compares
//! chords a tolerance long with tangents, and dashing inverts arc length;
//! both lose their accuracy in f32 at a few hundred user units.

use crate::flatten::cubic_segments;
use crate::path::Point;
use std::ops::{Add, Mul, Neg, Sub};

/// A 2-D vector or point in f64.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) struct V2 {
    /// Horizontal component.
    pub x: f64,
    /// Vertical component.
    pub y: f64,
}

impl V2 {
    /// A vector from its components. Example: `V2::new(1.0, 2.0)` -> `(1, 2)`.
    pub const fn new(x: f64, y: f64) -> V2 {
        V2 { x, y }
    }

    /// A path point in f64. Example: `Point(1, 2)` -> `(1, 2)`.
    pub fn of(p: Point) -> V2 {
        V2::new(p.x as f64, p.y as f64)
    }

    /// Back to a path point. Example: `(1, 2)` -> `Point(1, 2)`.
    pub fn point(self) -> Point {
        Point::new(self.x as f32, self.y as f32)
    }

    /// Dot product. Example: `(1,0)·(0,1)` -> `0`.
    pub fn dot(self, o: V2) -> f64 {
        self.x * o.x + self.y * o.y
    }

    /// z of the cross product: positive when `o` turns left (y up).
    /// Example: `(1,0)×(0,1)` -> `1`.
    pub fn cross(self, o: V2) -> f64 {
        self.x * o.y - self.y * o.x
    }

    /// Euclidean length. Example: `(3,4)` -> `5`.
    pub fn len(self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    /// The unit vector, `None` for the zero vector (or a non-finite one).
    /// Example: `(3,4)` -> `Some((0.6, 0.8))`; `(0,0)` -> `None`.
    pub fn unit(self) -> Option<V2> {
        let l = self.len();
        (l > 0.0 && l.is_finite()).then(|| V2::new(self.x / l, self.y / l))
    }

    /// The vector turned a quarter left (y up). Example: `(1,0)` -> `(0,1)`.
    pub fn perp(self) -> V2 {
        V2::new(-self.y, self.x)
    }

    /// The vector turned by the angle whose cosine and sine are given.
    /// Example: `(1,0)` turned by `(0, 1)` (90°) -> `(0,1)`.
    pub fn rotate(self, cos: f64, sin: f64) -> V2 {
        V2::new(self.x * cos - self.y * sin, self.x * sin + self.y * cos)
    }
}

impl Add for V2 {
    type Output = V2;
    /// Componentwise sum. Example: `(1,2)+(3,4)` -> `(4,6)`.
    fn add(self, o: V2) -> V2 {
        V2::new(self.x + o.x, self.y + o.y)
    }
}

impl Sub for V2 {
    type Output = V2;
    /// Componentwise difference. Example: `(3,4)-(1,2)` -> `(2,2)`.
    fn sub(self, o: V2) -> V2 {
        V2::new(self.x - o.x, self.y - o.y)
    }
}

impl Mul<f64> for V2 {
    type Output = V2;
    /// Scaling. Example: `(1,2)*2` -> `(2,4)`.
    fn mul(self, k: f64) -> V2 {
        V2::new(self.x * k, self.y * k)
    }
}

impl Neg for V2 {
    type Output = V2;
    /// The opposite vector. Example: `-(1,2)` -> `(-1,-2)`.
    fn neg(self) -> V2 {
        V2::new(-self.x, -self.y)
    }
}

/// One segment of a subpath.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Seg {
    /// A straight segment from the first point to the second.
    Line(V2, V2),
    /// A cubic Bézier: start, two control points, end.
    Cubic(V2, V2, V2, V2),
}

/// Gauss–Legendre nodes on `[0, 1]` (5 points, exact for degree 9).
const GL_X: [f64; 5] = [
    0.046_910_077_030_668_0,
    0.230_765_344_947_158_5,
    0.5,
    0.769_234_655_052_841_5,
    0.953_089_922_969_332,
];

/// Gauss–Legendre weights matching [`GL_X`] (sum 1).
const GL_W: [f64; 5] = [
    0.118_463_442_528_094_5,
    0.239_314_335_249_683_2,
    0.284_444_444_444_444_4,
    0.239_314_335_249_683_2,
    0.118_463_442_528_094_5,
];

impl Seg {
    /// The start point. Example: `Line((0,0),(1,0))` -> `(0,0)`.
    pub fn start(&self) -> V2 {
        match *self {
            Seg::Line(a, _) | Seg::Cubic(a, _, _, _) => a,
        }
    }

    /// The end point. Example: `Line((0,0),(1,0))` -> `(1,0)`.
    pub fn end(&self) -> V2 {
        match *self {
            Seg::Line(_, b) | Seg::Cubic(_, _, _, b) => b,
        }
    }

    /// True when every defining point coincides: the segment draws
    /// nothing and has no direction (PDF's zero-length segment).
    /// Example: `Line((1,1),(1,1))` -> `true`; a loop cubic -> `false`.
    pub fn is_point(&self) -> bool {
        match *self {
            Seg::Line(a, b) => a == b,
            Seg::Cubic(a, b, c, d) => a == b && a == c && a == d,
        }
    }

    /// The unit tangent leaving the start: towards the first control
    /// point that differs from the start (the limit direction when the
    /// derivative vanishes there). `None` for a point.
    /// Example: `Cubic((0,0),(0,0),(1,1),(2,0))` -> `(0.707, 0.707)`.
    pub fn start_dir(&self) -> Option<V2> {
        match *self {
            Seg::Line(a, b) => (b - a).unit(),
            Seg::Cubic(a, b, c, d) => (b - a).unit().or((c - a).unit()).or((d - a).unit()),
        }
    }

    /// The unit tangent arriving at the end, as [`Seg::start_dir`] from
    /// the other side. Example: `Line((0,0),(2,0))` -> `(1,0)`.
    pub fn end_dir(&self) -> Option<V2> {
        match *self {
            Seg::Line(a, b) => (b - a).unit(),
            Seg::Cubic(a, b, c, d) => (d - c).unit().or((d - b).unit()).or((d - a).unit()),
        }
    }

    /// The point at parameter `t`. Example: line `(0,0)-(2,0)`, `t = 0.5` -> `(1,0)`.
    pub fn point(&self, t: f64) -> V2 {
        match *self {
            Seg::Line(a, b) => a + (b - a) * t,
            Seg::Cubic(p0, p1, p2, p3) => {
                let u = 1.0 - t;
                p0 * (u * u * u)
                    + p1 * (3.0 * u * u * t)
                    + p2 * (3.0 * u * t * t)
                    + p3 * (t * t * t)
            }
        }
    }

    /// The derivative at `t`. Example: line `(0,0)-(2,0)` -> `(2,0)` everywhere.
    pub fn deriv(&self, t: f64) -> V2 {
        match *self {
            Seg::Line(a, b) => b - a,
            Seg::Cubic(p0, p1, p2, p3) => {
                let u = 1.0 - t;
                (p1 - p0) * (3.0 * u * u) + (p2 - p1) * (6.0 * u * t) + (p3 - p2) * (3.0 * t * t)
            }
        }
    }

    /// The unit tangent at `t`: the derivative's direction, or the end
    /// directions where it vanishes (cusps). Example: line -> its direction.
    pub fn dir_at(&self, t: f64) -> Option<V2> {
        self.deriv(t).unit().or_else(|| {
            if t < 0.5 {
                self.start_dir()
            } else {
                self.end_dir()
            }
        })
    }

    /// The parameter in `(0, 1)` where a cubic's derivative vanishes (a
    /// cusp; a planar cubic has at most one), within `1e-6` of the
    /// control polygon's length; `None` for lines and smooth cubics.
    /// Example: `(0,0) (4,2) (0,2) (4,0)` -> `Some(0.5)`.
    pub fn cusp(&self) -> Option<f64> {
        let Seg::Cubic(p0, p1, p2, p3) = *self else {
            return None;
        };
        let size = (p1 - p0).len() + (p2 - p1).len() + (p3 - p2).len();
        // B'(t)/3 = a t² + b t + c, per coordinate.
        let a = p3 - p0 + (p1 - p2) * 3.0;
        let b = (p0 - p1 * 2.0 + p2) * 2.0;
        let c = p1 - p0;
        quadratic_roots(a.x, b.x, c.x)
            .into_iter()
            .chain(quadratic_roots(a.y, b.y, c.y))
            .flatten()
            .filter(|&t| t > 0.0 && t < 1.0)
            .map(|t| (self.deriv(t).len(), t))
            .filter(|&(speed, _)| speed <= 3e-6 * size)
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(_, t)| t)
    }

    /// The piece between parameters `a <= b`, itself a segment of the
    /// same kind (cubic Hermite form: exact). Ends `0` and `1` are copied,
    /// not evaluated. Example: line `(0,0)-(4,0)`, `(0.25, 0.5)` -> `(1,0)-(2,0)`.
    pub fn sub(&self, a: f64, b: f64) -> Seg {
        let at = |t: f64| match t {
            0.0 => self.start(),
            1.0 => self.end(),
            _ => self.point(t),
        };
        let (pa, pb) = (at(a), at(b));
        match *self {
            Seg::Line(..) => Seg::Line(pa, pb),
            Seg::Cubic(..) => {
                let k = (b - a) / 3.0;
                Seg::Cubic(pa, pa + self.deriv(a) * k, pb - self.deriv(b) * k, pb)
            }
        }
    }

    /// Pieces of equal parameter length whose chords stay within `tol`
    /// of the curve (Wang's formula, [`cubic_segments`]); 1 for a line.
    /// Example: a straight cubic -> `1`.
    pub fn pieces(&self, tol: f64) -> u32 {
        match *self {
            Seg::Line(..) => 1,
            Seg::Cubic(p0, p1, p2, p3) => {
                cubic_segments(p0.point(), p1.point(), p2.point(), p3.point(), tol as f32)
            }
        }
    }

    /// Arc length over `[a, b]` by 5-point Gauss–Legendre on `|B'|`.
    /// Example: line `(0,0)-(4,0)` over `(0, 0.5)` -> `2`.
    pub fn length_between(&self, a: f64, b: f64) -> f64 {
        let h = b - a;
        if let Seg::Line(p, q) = self {
            return (*q - *p).len() * h;
        }
        GL_X.iter()
            .zip(GL_W)
            .map(|(&x, w)| w * self.deriv(a + h * x).len())
            .sum::<f64>()
            * h
    }

    /// Cumulative arc lengths at `t = i/n`, `i = 0..=n`, appended to `out`
    /// (first value 0); `n` from [`Seg::pieces`] at `16·tol` (pieces four
    /// times as long as chords flat to `tol`), so every piece turns little
    /// and its quadrature (exact to degree 9) errs far below `tol`
    /// (quarter circle at `tol = 1e-3`: 3e-12).
    /// Example: line `(0,0)-(4,0)` -> `[0, 4]`.
    pub fn length_table(&self, tol: f64, out: &mut Vec<f64>) {
        let n = self.pieces(16.0 * tol).max(1);
        let mut acc = 0.0;
        out.push(0.0);
        for i in 0..n {
            let (a, b) = (i as f64 / n as f64, (i + 1) as f64 / n as f64);
            acc += self.length_between(a, b);
            out.push(acc);
        }
    }

    /// The parameter where the arc length from the start reaches `s`,
    /// given the segment's [`Seg::length_table`]: the table brackets it,
    /// Newton's method (safeguarded by bisection) solves inside the piece.
    /// Example: line `(0,0)-(4,0)`, table `[0, 4]`, `s = 1` -> `0.25`.
    pub fn param_at(&self, table: &[f64], s: f64) -> f64 {
        let n = table.len() - 1;
        let total = table[n];
        if s <= 0.0 {
            return 0.0;
        }
        if s >= total {
            return 1.0;
        }
        if let Seg::Line(..) = self {
            return s / total;
        }
        // The piece holding `s`: table[k] <= s < table[k + 1].
        let k = table
            .partition_point(|&v| v <= s)
            .saturating_sub(1)
            .min(n - 1);
        let (mut lo, mut hi) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
        let base = (lo, table[k]);
        let span = table[k + 1] - table[k];
        let mut t = if span > 0.0 {
            lo + (hi - lo) * (s - table[k]) / span
        } else {
            lo
        };
        for _ in 0..16 {
            let f = base.1 + self.length_between(base.0, t) - s;
            if f.abs() <= 1e-12 * total.max(1.0) {
                break;
            }
            if f > 0.0 {
                hi = t;
            } else {
                lo = t;
            }
            let speed = self.deriv(t).len();
            let next = t - f / speed;
            // Newton when it stays in the bracket, bisection otherwise.
            t = if speed > 0.0 && next > lo && next < hi {
                next
            } else {
                0.5 * (lo + hi)
            };
        }
        t
    }
}

/// Real roots of `a t² + b t + c` (the citardauq form for the smaller
/// one, against cancellation); none for an identically zero polynomial.
/// Example: `(1, -3, 2)` -> `[Some(2), Some(1)]`; `(0, 2, -1)` -> `[Some(0.5), None]`.
fn quadratic_roots(a: f64, b: f64, c: f64) -> [Option<f64>; 2] {
    let scale = a.abs().max(b.abs()).max(c.abs());
    if scale == 0.0 {
        return [None, None];
    }
    if a.abs() <= 1e-12 * scale {
        return [(b != 0.0).then(|| -c / b), None];
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return [None, None];
    }
    let q = -0.5 * (b + b.signum() * disc.sqrt());
    let r1 = q / a;
    [Some(r1), Some(if q != 0.0 { c / q } else { r1 })]
}

#[cfg(test)]
#[path = "segment_test.rs"]
mod tests;
