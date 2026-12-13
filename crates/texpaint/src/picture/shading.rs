//! Shadings (PDF 32000-1 §8.7.4.5): the color at a point of the
//! shading's target space for function-based (type 1), axial (type 2)
//! and radial (type 3) shadings. A point the shading does not cover
//! (outside the domain, beyond an unextended end) has no color.

use texmath::pgf::{ColorSpace, Matrix, Shading};

use super::calculator::CalcError;
use super::color::{self, Rgb};
use super::function::Compiled;
use super::matrix;

/// The geometry of a shading.
#[derive(Clone, Debug)]
enum Kind {
    /// Type 1: `f(x, y)` over a rectangle of its own space.
    Function {
        /// `[x0 x1 y0 y1]` in the function's space.
        domain: [f64; 4],
        /// Target space to the function's space (inverse of `/Matrix`).
        inverse: Matrix,
    },
    /// Type 2: `t` by projection on the axis.
    Axial {
        /// Start point.
        p0: (f64, f64),
        /// Axis vector, end minus start.
        d: (f64, f64),
        /// `|d|²` (0: nothing is painted).
        len2: f64,
        /// `[t0 t1]`.
        t: [f64; 2],
        /// Extend before the start, after the end.
        extend: [bool; 2],
    },
    /// Type 3: `t` by the largest circle through the point.
    Radial {
        /// Start circle `(x, y, r)`.
        c0: (f64, f64, f64),
        /// End circle minus start circle.
        d: (f64, f64, f64),
        /// `[t0 t1]`.
        t: [f64; 2],
        /// Extend inside the start circle, outside the end circle.
        extend: [bool; 2],
    },
}

/// A shading ready to sample.
#[derive(Clone, Debug)]
pub struct Sampler {
    /// Geometry.
    kind: Kind,
    /// The function's output space.
    space: ColorSpace,
    /// The color function.
    function: Compiled,
}

impl Sampler {
    /// Compiles a shading; fails when its calculator code does not.
    /// Example: an axial red-to-blue shading -> a sampler.
    pub fn new(s: &Shading) -> Result<Sampler, CalcError> {
        Ok(match s {
            Shading::Function {
                color_space,
                domain,
                matrix: m,
                function,
            } => Sampler {
                kind: Kind::Function {
                    domain: *domain,
                    inverse: matrix::invert(m).unwrap_or([0.0; 6]),
                },
                space: color_space.clone(),
                function: Compiled::new(function)?,
            },
            Shading::Axial {
                color_space,
                domain,
                coords: [x0, y0, x1, y1],
                function,
                extend,
            } => {
                let d = (x1 - x0, y1 - y0);
                Sampler {
                    kind: Kind::Axial {
                        p0: (*x0, *y0),
                        d,
                        len2: d.0 * d.0 + d.1 * d.1,
                        t: *domain,
                        extend: *extend,
                    },
                    space: color_space.clone(),
                    function: Compiled::new(function)?,
                }
            }
            Shading::Radial {
                color_space,
                domain,
                coords: [x0, y0, r0, x1, y1, r1],
                function,
                extend,
            } => Sampler {
                kind: Kind::Radial {
                    c0: (*x0, *y0, *r0),
                    d: (x1 - x0, y1 - y0, r1 - r0),
                    t: *domain,
                    extend: *extend,
                },
                space: color_space.clone(),
                function: Compiled::new(function)?,
            },
        })
    }

    /// The color at `(x, y)` of the target space, `None` where the
    /// shading paints nothing.
    /// Example: axial `(0,0)-(10,0)` black to white at `(5, 3)` -> mid gray.
    pub fn color_at(&self, x: f64, y: f64) -> Option<Rgb> {
        let mut out = [0.0f64; 4];
        let n = color::count(&self.space).max(1);
        let ok = match self.kind {
            Kind::Function { domain, inverse } => {
                let (u, v) = matrix::apply(&inverse, x, y);
                let inside = |v: f64, a: f64, b: f64| v >= a.min(b) && v <= a.max(b);
                if !inside(u, domain[0], domain[1]) || !inside(v, domain[2], domain[3]) {
                    return None;
                }
                self.function.eval(&[u, v], &mut out[..n])
            }
            Kind::Axial {
                p0,
                d,
                len2,
                t,
                extend,
            } => {
                if len2 == 0.0 {
                    return None;
                }
                // §8.7.4.5.3: x' = ((x1−x0)(x−x0) + (y1−y0)(y−y0)) / |d|².
                let s = (d.0 * (x - p0.0) + d.1 * (y - p0.1)) / len2;
                let s = extended(s, extend)?;
                self.function
                    .eval(&[t[0] + s * (t[1] - t[0])], &mut out[..n])
            }
            Kind::Radial { c0, d, t, extend } => {
                let s = radial_s(c0, d, extend, x, y)?;
                self.function
                    .eval(&[t[0] + s * (t[1] - t[0])], &mut out[..n])
            }
        };
        if !ok {
            return None;
        }
        color::components(&self.space, &out[..n])
    }
}

/// The parameter clamped to `[0, 1]` where an extension allows it, `None`
/// where the shading stops. Example: `-0.2`, `[true, false]` -> `Some(0)`.
fn extended(s: f64, extend: [bool; 2]) -> Option<f64> {
    if s < 0.0 {
        extend[0].then_some(0.0)
    } else if s > 1.0 {
        extend[1].then_some(1.0)
    } else {
        Some(s)
    }
}

/// The largest `s` whose circle `c(s) = c0 + s·d` passes through
/// `(x, y)` with radius `r(s) >= 0`, `s` limited to `[0, 1]` unless
/// extended (§8.7.4.5.4), then clamped to `[0, 1]`.
/// Example: circles `(0,0,0)` to `(0,0,10)`, point `(5, 0)` -> `0.5`.
fn radial_s(
    c0: (f64, f64, f64),
    d: (f64, f64, f64),
    extend: [bool; 2],
    x: f64,
    y: f64,
) -> Option<f64> {
    let (px, py) = (x - c0.0, y - c0.1);
    // |p − s·dc|² = (r0 + s·dr)²  <=>  a s² − 2 b s + c = 0.
    let a = d.0 * d.0 + d.1 * d.1 - d.2 * d.2;
    let b = px * d.0 + py * d.1 + c0.2 * d.2;
    let c = px * px + py * py - c0.2 * c0.2;
    let ok = |s: f64| c0.2 + s * d.2 >= 0.0 && (s >= 0.0 || extend[0]) && (s <= 1.0 || extend[1]);
    let mut roots = [f64::NAN; 2];
    if a.abs() < 1e-12 * (d.0.abs() + d.1.abs() + d.2.abs()).max(1e-300).powi(2) {
        if b != 0.0 {
            roots[0] = c / (2.0 * b);
        }
    } else {
        let disc = b * b - a * c;
        if disc < 0.0 {
            return None;
        }
        let q = disc.sqrt();
        let (s1, s2) = ((b + q) / a, (b - q) / a);
        roots = [s1.max(s2), s1.min(s2)];
    }
    roots
        .into_iter()
        .find(|s| s.is_finite() && ok(*s))
        .map(|s| s.clamp(0.0, 1.0))
}
