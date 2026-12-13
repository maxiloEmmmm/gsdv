//! TEMPORARY stroker (TikZ T2b): a stand-in with the fixed interface of
//! T2a's `stroke.rs`, so the picture renderer runs end to end before
//! T2a lands. Delete this file (and its `#[path]` line in `lib.rs`) when
//! merging master after T2a.
//!
//! Polyline offset: curves are flattened in user space, every segment
//! becomes a rectangle of the line width, every join a bevel triangle,
//! miter quadrilateral or round polygon, every cap a square extension or
//! round polygon; each piece is a contour of positive area, so the
//! union is their non-zero fill. Dashes cut the flattened polylines. A
//! contour counts as closed when its last point is its first (the
//! picture renderer closes `h` that way until `PathOp::Close` exists).

use crate::flatten::cubic_segments;
use crate::path::{Path, PathOp, Point, cubic_point};

/// Shape at the ends of open subpaths and dashes (PDF `J`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineCap {
    /// Squared off at the end point.
    Butt,
    /// A half disc around the end point.
    Round,
    /// Squared off half the width beyond the end point.
    Square,
}

/// Shape at the corners of a subpath (PDF `j`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineJoin {
    /// Outer edges extended to their intersection (within the limit).
    Miter,
    /// A disc around the corner.
    Round,
    /// The outer corners joined by a straight edge.
    Bevel,
}

/// A dash pattern (PDF `d`), in user space units.
#[derive(Clone, PartialEq, Debug)]
pub struct Dash {
    /// Alternating on and off lengths.
    pub array: Vec<f32>,
    /// Distance into the pattern at which a subpath starts.
    pub phase: f32,
}

/// How a path is stroked, in user space units.
#[derive(Clone, PartialEq, Debug)]
pub struct StrokeStyle {
    /// Line width.
    pub width: f32,
    /// End caps.
    pub cap: LineCap,
    /// Corner joins.
    pub join: LineJoin,
    /// Largest miter length over line width before a miter is beveled.
    pub miter_limit: f32,
    /// Dash pattern; `None` is solid.
    pub dash: Option<Dash>,
}

/// One flattened subpath piece to stroke.
struct Piece {
    /// Its points, consecutive duplicates removed.
    pts: Vec<Point>,
    /// Joined end to start instead of capped.
    closed: bool,
}

/// The outline of `path` stroked with `style`, in user space, to be
/// filled with the non-zero rule; curves within `tolerance` user units.
/// Example: `MoveTo(0,0) LineTo(10,0)`, width 2, butt -> rectangle `(0,-1)-(10,1)`.
pub fn stroke(path: &Path, style: &StrokeStyle, tolerance: f32) -> Path {
    let hw = style.width.max(0.0) / 2.0;
    let mut out = Path::new();
    if hw <= 0.0 {
        return out;
    }
    for piece in dashed(subpaths(path, tolerance), style.dash.as_ref()) {
        stroke_piece(&piece, hw, style, tolerance, &mut out);
    }
    out
}

/// The flattened subpaths of `path`.
/// Example: a closed square -> one piece of 4 points, closed.
fn subpaths(path: &Path, tolerance: f32) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut cur = Point::default();
    let mut pts: Vec<Point> = Vec::new();
    let finish = |pts: &mut Vec<Point>, out: &mut Vec<Piece>| {
        if pts.is_empty() {
            return;
        }
        let mut p = std::mem::take(pts);
        p.dedup();
        let closed = p.len() > 2 && p.first() == p.last();
        if closed {
            p.pop();
        }
        out.push(Piece { pts: p, closed });
    };
    for op in &path.ops {
        match *op {
            PathOp::MoveTo(p) => {
                finish(&mut pts, &mut out);
                cur = p;
            }
            PathOp::LineTo(p) => {
                if pts.is_empty() {
                    pts.push(cur);
                }
                pts.push(p);
                cur = p;
            }
            PathOp::CubicTo(c1, c2, p) => {
                if pts.is_empty() {
                    pts.push(cur);
                }
                let n = cubic_segments(cur, c1, c2, p, tolerance);
                for i in 1..n {
                    pts.push(cubic_point(cur, c1, c2, p, i as f32 / n as f32));
                }
                pts.push(p);
                cur = p;
            }
        }
    }
    finish(&mut pts, &mut out);
    out
}

/// The pieces cut by a dash pattern (all open); unchanged without one
/// or when the pattern has no length.
/// Example: a 10-unit line, `[2 2]` -> pieces 0-2, 4-6, 8-10.
fn dashed(pieces: Vec<Piece>, dash: Option<&Dash>) -> Vec<Piece> {
    let Some(d) = dash else { return pieces };
    let total: f32 = d.array.iter().sum();
    if d.array.is_empty() || total <= 0.0 || d.array.iter().any(|&v| v < 0.0) {
        return pieces;
    }
    // An odd array repeats twice so that on and off alternate.
    let arr: Vec<f32> = if d.array.len() % 2 == 1 {
        d.array.iter().chain(d.array.iter()).copied().collect()
    } else {
        d.array.clone()
    };
    let period: f32 = arr.iter().sum();
    let mut out = Vec::new();
    for piece in pieces {
        let mut pts = piece.pts.clone();
        if piece.closed {
            pts.push(pts[0]);
        }
        // Position in the pattern at the start of the subpath.
        let mut idx = 0;
        let mut left = arr[0];
        let mut phase = d.phase.rem_euclid(period);
        while phase > 0.0 {
            if phase >= left {
                phase -= left;
                idx = (idx + 1) % arr.len();
                left = arr[idx];
            } else {
                left -= phase;
                phase = 0.0;
            }
        }
        let mut on = idx % 2 == 0;
        let mut cur: Vec<Point> = if on { vec![pts[0]] } else { Vec::new() };
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = dist(a, b);
            let mut t = 0.0;
            while len - t > left {
                t += left;
                let p = lerp(a, b, t / len);
                if on {
                    cur.push(p);
                    out.push(Piece {
                        pts: std::mem::take(&mut cur),
                        closed: false,
                    });
                } else {
                    cur = vec![p];
                }
                on = !on;
                idx = (idx + 1) % arr.len();
                left = arr[idx];
            }
            left -= len - t;
            if on {
                cur.push(b);
            }
        }
        if on && !cur.is_empty() {
            out.push(Piece {
                pts: cur,
                closed: false,
            });
        }
    }
    for p in &mut out {
        p.pts.dedup();
    }
    out
}

/// Appends the contours of one stroked piece to `out`.
/// Example: an open 2-point piece, butt -> one rectangle.
fn stroke_piece(piece: &Piece, hw: f32, style: &StrokeStyle, tol: f32, out: &mut Path) {
    let p = &piece.pts;
    if p.len() == 1 {
        // A zero-length subpath: only round and square caps paint.
        match style.cap {
            LineCap::Round => circle(p[0], hw, tol, out),
            LineCap::Square => {
                let (c, h) = (p[0], hw);
                contour(
                    &[
                        Point::new(c.x - h, c.y - h),
                        Point::new(c.x + h, c.y - h),
                        Point::new(c.x + h, c.y + h),
                        Point::new(c.x - h, c.y + h),
                    ],
                    out,
                );
            }
            LineCap::Butt => {}
        }
        return;
    }
    let n = p.len();
    let segs = if piece.closed { n } else { n - 1 };
    for i in 0..segs {
        let (a, b) = (p[i], p[(i + 1) % n]);
        let d = dir(a, b);
        let nrm = Point::new(-d.y * hw, d.x * hw);
        let (mut a2, mut b2) = (a, b);
        if !piece.closed && style.cap == LineCap::Square {
            if i == 0 {
                a2 = Point::new(a.x - d.x * hw, a.y - d.y * hw);
            }
            if i == segs - 1 {
                b2 = Point::new(b.x + d.x * hw, b.y + d.y * hw);
            }
        }
        contour(
            &[
                Point::new(a2.x + nrm.x, a2.y + nrm.y),
                Point::new(a2.x - nrm.x, a2.y - nrm.y),
                Point::new(b2.x - nrm.x, b2.y - nrm.y),
                Point::new(b2.x + nrm.x, b2.y + nrm.y),
            ],
            out,
        );
    }
    // Joins at the inner vertices (every vertex of a closed piece).
    let joins: Vec<usize> = if piece.closed {
        (0..n).collect()
    } else {
        (1..n - 1).collect()
    };
    for i in joins {
        let (a, v, b) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        join(a, v, b, hw, style, tol, out);
    }
    if !piece.closed && style.cap == LineCap::Round {
        circle(p[0], hw, tol, out);
        circle(p[n - 1], hw, tol, out);
    }
}

/// The join at `v` between segments `a -> v` and `v -> b`.
/// Example: a right angle, bevel -> one triangle on the outer side.
fn join(a: Point, v: Point, b: Point, hw: f32, style: &StrokeStyle, tol: f32, out: &mut Path) {
    let (d0, d1) = (dir(a, v), dir(v, b));
    let cross = d0.x * d1.y - d0.y * d1.x;
    if cross.abs() < 1e-6 && d0.x * d1.x + d0.y * d1.y > 0.0 {
        return; // Straight on.
    }
    if style.join == LineJoin::Round {
        circle(v, hw, tol, out);
        return;
    }
    // The outer side is to the right of a left turn.
    let s = if cross > 0.0 { -1.0 } else { 1.0 };
    let o0 = Point::new(v.x - d0.y * hw * s, v.y + d0.x * hw * s);
    let o1 = Point::new(v.x - d1.y * hw * s, v.y + d1.x * hw * s);
    if style.join == LineJoin::Miter {
        // Miter length over width = 1 / sin(θ/2), θ the angle between
        // the segments; cos θ = -d0·d1.
        let cos_t = -(d0.x * d1.x + d0.y * d1.y);
        let sin_half = ((1.0 - cos_t) / 2.0).max(0.0).sqrt();
        if sin_half > 1e-6 && 1.0 / sin_half <= style.miter_limit {
            let bis = Point::new(o0.x + o1.x - 2.0 * v.x, o0.y + o1.y - 2.0 * v.y);
            let bl = (bis.x * bis.x + bis.y * bis.y).sqrt();
            if bl > 1e-9 {
                let ml = hw / sin_half;
                let m = Point::new(v.x + bis.x / bl * ml, v.y + bis.y / bl * ml);
                contour(&[v, o0, m, o1], out);
                return;
            }
        }
    }
    contour(&[v, o0, o1], out);
}

/// A polygonal disc of radius `r` around `c`, within `tol` of the circle.
/// Example: radius 1, tolerance 0.01 -> about 23 vertices.
fn circle(c: Point, r: f32, tol: f32, out: &mut Path) {
    let n = if tol < r {
        (std::f32::consts::PI / (1.0 - tol / r).acos()).ceil() as usize
    } else {
        8
    };
    let n = n.clamp(8, 256);
    let pts: Vec<Point> = (0..n)
        .map(|i| {
            let t = i as f32 / n as f32 * std::f32::consts::TAU;
            Point::new(c.x + r * t.cos(), c.y + r * t.sin())
        })
        .collect();
    contour(&pts, out);
}

/// Appends a closed contour with positive (counterclockwise) area.
/// Example: a clockwise triangle -> appended reversed.
fn contour(pts: &[Point], out: &mut Path) {
    let area: f32 = (0..pts.len())
        .map(|i| {
            let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
            p.x * q.y - q.x * p.y
        })
        .sum();
    let mut v = pts.to_vec();
    if area < 0.0 {
        v.reverse();
    }
    out.move_to(v[0].x, v[0].y);
    for p in &v[1..] {
        out.line_to(p.x, p.y);
    }
}

/// Unit direction from `a` to `b` (zero for equal points).
/// Example: `(0,0) -> (2,0)` -> `(1,0)`.
fn dir(a: Point, b: Point) -> Point {
    let l = dist(a, b);
    if l == 0.0 {
        Point::default()
    } else {
        Point::new((b.x - a.x) / l, (b.y - a.y) / l)
    }
}

/// Euclidean distance. Example: `(0,0)`, `(3,4)` -> `5`.
fn dist(a: Point, b: Point) -> f32 {
    ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
}

/// The point at `t` from `a` to `b`. Example: `t = 0.5` -> midpoint.
fn lerp(a: Point, b: Point, t: f32) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}
