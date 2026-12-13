//! Stroking: a path and a line style -> the outline of its stroke, to be
//! filled with the non-zero rule (PDF 1.7 §8.4.3 line width, cap, join,
//! miter limit, dash; §8.5.3.2 stroking).
//!
//! # Semantics
//!
//! - Everything is in user space: the caller maps the result by the CTM
//!   afterwards, which gives PDF's pen under a non-uniform scale (an
//!   ellipse, not a circle).
//! - Every `MoveTo` starts a subpath; `Close` closes it with a straight
//!   segment back to its start (none when already there) and a join
//!   there; open subpaths get caps at both ends. A segment after `Close`
//!   starts a new subpath at the closed one's start.
//! - Zero-length segments are dropped. A subpath with no other segment
//!   (`m l` to the same point, or `m h`) is degenerate and, per ISO
//!   32000-1 §8.5.3.2, painted only with round caps (a filled circle of
//!   diameter `width`); with butt or projecting square caps it is not
//!   painted, the caps' orientation being indeterminate (CoreGraphics
//!   deviates: it draws a square turned 45°). A zero-length dash is not a
//!   degenerate subpath: the path gives its direction, so square caps
//!   draw a square along it (see [`crate::dash`]). A lone `MoveTo` draws
//!   nothing.
//! - A cubic's cusp (derivative zero inside it) gets nothing: the
//!   tangent reverses there, the normals on both sides coincide and sweep
//!   no area (CoreGraphics agrees), so the halves are stroked apart.
//! - Joins: miter when `1 / sin(φ/2) <= miter_limit` (φ the angle
//!   between the segments, i.e. miter length / width), else bevel; round
//!   joins are the pie between the two outer edges.
//! - Dashes: see [`crate::dash`].
//! - `width == 0` (PDF: the thinnest line the device can render) gives an
//!   empty outline here, since the device is unknown in user space
//!   ([`StrokeStyle::is_hairline`] tells the case). The caller maps the
//!   path to device space and strokes it there with width 1 (one device
//!   pixel), keeping cap and join, dash lengths times the CTM's mean
//!   scale `√|det|`; under a uniform CTM `s` that equals stroking in user
//!   space with width `1/s`. CoreGraphics draws `0 w` exactly as a
//!   1-device-pixel line. A negative width counts as its absolute value.
//!
//! # Outline
//!
//! The stroke is a union of convex pieces: per straight segment or curve
//! chord a rectangle; per join a triangle (bevel), a quadrilateral
//! (miter) or a pie (round), on the outer side of the turn; per end a
//! rectangle (square cap) or a half disc (round cap). Non-zero filling
//! paints a union exactly when every piece winds the same way.
//!
//! A run of connected segments is emitted as one contour (two loops for
//! a closed run): its right side forward, the end cap, its left side
//! backward, the start cap; at every join the outer side takes the
//! join's points, the inner side passes through the join's centre.
//! Written as closed chains, that contour is exactly the sum of the
//! pieces' boundaries, all counterclockwise (each rectangle's end edge
//! through the centre cancels against the next piece's): its winding
//! number is the number of pieces covering a point, never cancelling,
//! whatever the overlaps (sharp turns, curvature radius below `d`).
//! Dots are counterclockwise too, so nothing ever cancels.
//!
//! # Curves and the error bound
//!
//! A curve's stroke is the set of normal segments of half-length
//! `d = width/2` along it. For a point `q` within `d` of the curve whose
//! nearest curve point is not an end point (cusps are ends: curves are
//! split there), `q` lies on that point's normal (the distance is
//! stationary there); so away from the ends the stroke is the Minkowski
//! sum `C ⊕ disc(d)`. The same argument for a polyline `P` shows that the
//! chord rectangles plus the outer pies at its inner vertices (round
//! joins) are exactly `P ⊕ disc(d)` away from its ends. Minkowski sums
//! with the same disc are no farther apart than the sets:
//! `H(C ⊕ D, P ⊕ D) <= H(C, P)`. So:
//!
//! 1. Each cubic is cut into `n` pieces by Wang's formula at
//!    `0.3·tol` ([`FLATTEN_SHARE`], [`crate::flatten`]): every curve
//!    point is within that of its chord and vertices lie on the curve, so
//!    `H(C, P) <= 0.3·tol`.
//! 2. Arcs (pies, round caps, discs) are inscribed polygons whose sagitta
//!    `d(1 - cos(step/2))` is at most `tol/2`. Between two chords of a
//!    curve that turn little, the pie is replaced by the corner where the
//!    offset edges meet, outside the arc by `d(1/cos(θ/2) - 1) <= tol/2`,
//!    and the inner side by the crossing of the offset edges (a corner of
//!    the two rectangles' overlap, so nothing changes there).
//! 3. At a curve's ends the stroke must end on the true normal, not the
//!    chord's (angle θ apart). Caps and joins are built on the true
//!    tangents, and the thin wedge between the chord's normal and the
//!    true one is added on the side where they gap (inscribed: it misses
//!    `d·θ²/8`). On the other side the chord's rectangle sticks out
//!    behind the true end by up to `d·sin θ`: the end chords are
//!    shortened (to the length the end curvature allows, then by halving)
//!    until `d·sin θ <= tol/2` where nothing covers that corner (butt
//!    caps, miter and bevel joins, cusps), or until `d·tan²θ/2 <= tol/2`
//!    where a round cap or join (radius `d`) or a square cap holds the
//!    corner and only the rectangle's side edge leaves it, by that much.
//!    Then the wedges miss at most `tol/8`.
//!
//! The outline is thus within `0.3·tol + tol/2 < tol` (Hausdorff) of the
//! exact stroke; joins and caps of straight segments are exact up to
//! their arcs (2.).

use crate::dash::{self, Dash, Pattern, Piece};
use crate::flatten::cubic_segments;
use crate::path::{Path, PathOp, Point};
use crate::segment::{Seg, V2};

/// How open subpath ends (and dashes) are finished (PDF `J`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LineCap {
    /// The stroke stops square at the end point (`0 J`).
    #[default]
    Butt,
    /// A half disc of diameter `width` around the end point (`1 J`).
    Round,
    /// A half square of side `width` beyond the end point (`2 J`).
    Square,
}

/// How segments meet (PDF `j`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LineJoin {
    /// Outer edges extended to their intersection, within the miter
    /// limit (`0 j`).
    #[default]
    Miter,
    /// A pie of radius `width/2` between the outer edges (`1 j`).
    Round,
    /// The outer corners joined by a straight edge (`2 j`).
    Bevel,
}

impl LineCap {
    /// The cap of PDF's `J` operand; unknown values are butt.
    /// Example: `1` -> `Round`; `7` -> `Butt`.
    pub fn from_pdf(v: u8) -> LineCap {
        match v {
            1 => LineCap::Round,
            2 => LineCap::Square,
            _ => LineCap::Butt,
        }
    }
}

impl LineJoin {
    /// The join of PDF's `j` operand; unknown values are miter.
    /// Example: `2` -> `Bevel`; `7` -> `Miter`.
    pub fn from_pdf(v: u8) -> LineJoin {
        match v {
            1 => LineJoin::Round,
            2 => LineJoin::Bevel,
            _ => LineJoin::Miter,
        }
    }
}

/// The line parameters of the graphics state, in user-space units.
#[derive(Clone, PartialEq, Debug)]
pub struct StrokeStyle {
    /// Line width (`w`); 0 is a hairline (module docs).
    pub width: f32,
    /// End caps (`J`).
    pub cap: LineCap,
    /// Joins (`j`).
    pub join: LineJoin,
    /// Miter limit (`M`): longest miter length / width; below 1 counts as 1.
    pub miter_limit: f32,
    /// Dash pattern (`d`); `None` is solid.
    pub dash: Option<Dash>,
}

impl Default for StrokeStyle {
    /// PDF's initial graphics state: width 1, butt caps, miter joins,
    /// miter limit 10, solid. Example: `StrokeStyle::default().width` -> `1`.
    fn default() -> StrokeStyle {
        StrokeStyle {
            width: 1.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 10.0,
            dash: None,
        }
    }
}

impl StrokeStyle {
    /// True for `w 0`, which [`stroke`] cannot draw without the device
    /// (module docs). Example: `width 0` -> `true`; `width 0.1` -> `false`.
    pub fn is_hairline(&self) -> bool {
        self.width == 0.0
    }
}

/// The outline of `path` stroked with `style`, in the same space,
/// within `tolerance` of the exact stroke (module docs); fill it with the
/// non-zero rule. Empty for a hairline (`width 0`) or an empty path.
/// Example: `MoveTo(0,0) LineTo(10,0)`, width 2, butt ->
/// one rectangle `(0,-1)-(10,1)`.
pub fn stroke(path: &Path, style: &StrokeStyle, tolerance: f32) -> Path {
    let d = (style.width.abs() as f64) * 0.5;
    if d <= 0.0 || !d.is_finite() {
        return Path::new();
    }
    let tol = (tolerance as f64).max(1e-6);
    let arc_step =
        (2.0 * (1.0 - 0.5 * tol / d).clamp(-1.0, 1.0).acos()).min(std::f64::consts::FRAC_PI_2);
    let mut s = Stroker {
        d,
        cap: style.cap,
        join: style.join,
        miter_limit: (style.miter_limit as f64).max(1.0),
        tol,
        flat_err: FLATTEN_SHARE * tol,
        arc_step,
        arc_cos: arc_step.cos(),
        tip_cos: {
            let half = d / (d + 0.5 * tol);
            2.0 * half * half - 1.0
        },
        strict: (0.5 * tol / d).min(1.0),
        loose: (tol / d).sqrt().min(1.0).atan().sin(),
        out: Path::new(),
        poly: Vec::new(),
        left: Vec::new(),
        right: Vec::new(),
        ts: Vec::new(),
        cap_buf: Vec::new(),
        dash: dash::Scratch::default(),
    };
    s.out.ops.reserve(estimate_ops(path, s.flat_err));
    let pattern = style.dash.as_ref().and_then(Pattern::new);
    let mut segs = Vec::new();
    subpaths(path, &mut segs, |segs, start, closed| {
        s.subpath(segs, start, closed, pattern.as_ref())
    });
    s.out
}

/// About how many outline operations a solid stroke of `path` takes
/// (two points per chord, a few per segment), to size the output once.
/// Example: one line -> `8`.
fn estimate_ops(path: &Path, err: f64) -> usize {
    let mut cur = Point::default();
    let mut n = 0;
    for op in &path.ops {
        n += match *op {
            PathOp::MoveTo(p) => {
                cur = p;
                0
            }
            PathOp::LineTo(p) => {
                cur = p;
                8
            }
            PathOp::CubicTo(c1, c2, p) => {
                let k = cubic_segments(cur, c1, c2, p, err as f32) as usize;
                cur = p;
                2 * k + 12
            }
            PathOp::Close => 8,
        };
    }
    n
}

/// Calls `f(segments, start, closed)` for every subpath that draws
/// something (module docs: a lone `MoveTo` does not), with zero-length
/// segments dropped. An operation before the first `MoveTo` starts at
/// `(0, 0)`.
/// Example: `m(0,0) l(1,0) h m(5,5)` -> one call, closed, one line.
fn subpaths(path: &Path, segs: &mut Vec<Seg>, mut f: impl FnMut(&mut Vec<Seg>, V2, bool)) {
    let mut start = V2::default();
    let mut cur = start;
    // A subpath is open (begun) and has had a segment operation.
    let (mut open, mut drawn) = (false, false);
    let push = |segs: &mut Vec<Seg>, s: Seg| {
        if !s.is_point() {
            segs.push(s);
        }
    };
    segs.clear();
    for op in &path.ops {
        match *op {
            PathOp::MoveTo(p) => {
                if drawn {
                    f(segs, start, false);
                }
                segs.clear();
                (open, drawn) = (true, false);
                start = V2::of(p);
                cur = start;
            }
            PathOp::LineTo(p) => {
                let p = V2::of(p);
                push(segs, Seg::Line(cur, p));
                (open, drawn) = (true, true);
                cur = p;
            }
            PathOp::CubicTo(c1, c2, p) => {
                let p = V2::of(p);
                push(segs, Seg::Cubic(cur, V2::of(c1), V2::of(c2), p));
                (open, drawn) = (true, true);
                cur = p;
            }
            PathOp::Close => {
                if open {
                    f(segs, start, true);
                }
                segs.clear();
                (open, drawn) = (false, false);
                cur = start;
            }
        }
    }
    if drawn {
        f(segs, start, false);
    }
}

/// Share of the tolerance for flattening curves (module docs 1). Chords
/// cut inside convex arcs, so a curve's stroke drifts towards its centre
/// of curvature by 2/3 of the sagitta on average: on a 1-px hairline ring
/// at 0.05 px tolerance, a share of 0.5 cost 2.1% IoU against an
/// exact-area reference, 0.3 costs 1.2%. Arcs, miter corners and curve
/// ends get 0.5.
const FLATTEN_SHARE: f64 = 0.3;

/// Stroke state for one call: style, tolerances, output and scratch.
struct Stroker {
    /// Half the line width.
    d: f64,
    /// End caps.
    cap: LineCap,
    /// Joins.
    join: LineJoin,
    /// Miter limit, at least 1.
    miter_limit: f64,
    /// The whole tolerance (dash arc lengths).
    tol: f64,
    /// The flattening budget, [`FLATTEN_SHARE`] of the tolerance.
    flat_err: f64,
    /// Largest arc step whose sagitta `d(1 - cos(step/2))` is within
    /// `tol/2`, at most 90°.
    arc_step: f64,
    /// Its cosine: joins turning less need no subdivision.
    arc_cos: f64,
    /// Cosine of the largest turn whose miter corner stays within
    /// `tol/2` of the arc: `d(1/cos(θ/2) - 1) <= tol/2`.
    tip_cos: f64,
    /// Largest sine of the angle between a curve's end chord and its end
    /// tangent where the chord's corner would stick out (butt caps, miter
    /// and bevel joins, cusps): `(tol/2) / d`.
    strict: f64,
    /// The same where a round cap or join or a square cap holds the
    /// corner: the side edge leaves the disc by `d·tan²θ/2 <= tol/2`.
    loose: f64,
    /// The outline being built.
    out: Path,
    /// The contour being built.
    poly: Vec<V2>,
    /// Left side of the run being built, in path order.
    left: Vec<V2>,
    /// Right side of the run being built, in path order.
    right: Vec<V2>,
    /// A cubic's chord parameters.
    ts: Vec<f64>,
    /// A run's end cap points (kept for its memory; `poly` holds the
    /// start cap's).
    cap_buf: Vec<V2>,
    /// Dashing buffers.
    dash: dash::Scratch,
}

/// Direction used where a segment has none (never for kept segments).
const NO_DIR: V2 = V2::new(1.0, 0.0);

impl Stroker {
    /// Strokes one subpath: a disc when degenerate with round caps
    /// (nothing with other caps), else its dashes or the whole run.
    /// `segs` gets the closing segment of a closed subpath.
    /// Example: closed square, solid -> two contours (outer and inner).
    fn subpath(&mut self, segs: &mut Vec<Seg>, start: V2, closed: bool, pat: Option<&Pattern>) {
        let Some(last) = segs.last().map(Seg::end) else {
            // ISO 32000-1 §8.5.3.2: a degenerate subpath is painted only
            // with round caps (a filled circle); butt and projecting
            // square caps paint nothing (orientation indeterminate).
            if self.cap == LineCap::Round && pat.is_none_or(Pattern::starts_on) {
                self.dot(start, NO_DIR);
            }
            return;
        };
        if closed && last != start {
            segs.push(Seg::Line(last, start));
        }
        if let Some(p) = pat {
            let mut scratch = std::mem::take(&mut self.dash);
            let dashed = dash::split(segs, p, self.tol, &mut scratch, |piece| match piece {
                Piece::Run(r) => self.run(r, false),
                Piece::Dot(at, dir) => self.dot(at, dir),
            });
            self.dash = scratch;
            if dashed {
                return;
            }
        }
        self.run(segs, closed);
    }

    /// Strokes connected segments as one contour (two when closed):
    /// bodies and joins into the side chains, then caps or the closing
    /// join (module docs, Outline).
    /// Example: open `(0,0)-(10,0)-(10,10)` -> one contour with its miter.
    fn run(&mut self, segs: &[Seg], closed: bool) {
        let (Some(first), Some(last)) = (segs.first(), segs.last()) else {
            return;
        };
        self.left.clear();
        self.right.clear();
        // How closely a curve's end chord must follow the end tangent
        // depends on what attaches there (module docs 3).
        let cap_lim = if self.cap == LineCap::Butt {
            self.strict
        } else {
            self.loose
        };
        let join_lim = if self.join == LineJoin::Round {
            self.loose
        } else {
            self.strict
        };
        let n = segs.len();
        let mut prev = NO_DIR;
        for (k, s) in segs.iter().enumerate() {
            let dir = s.start_dir().unwrap_or(NO_DIR);
            if k > 0 {
                self.join(s.start(), prev, dir, self.join);
            }
            let lim0 = if k == 0 && !closed { cap_lim } else { join_lim };
            let lim1 = if k + 1 == n && !closed {
                cap_lim
            } else {
                join_lim
            };
            self.body(s, lim0, lim1);
            prev = s.end_dir().unwrap_or(NO_DIR);
        }
        let start_dir = first.start_dir().unwrap_or(NO_DIR);
        // Counterclockwise (module docs, Outline): the right side forward
        // and the left side backward; closed, as two loops; open, as one
        // contour with the end cap between them and the start cap last.
        let mut end_cap = std::mem::take(&mut self.cap_buf);
        let mut start_cap = std::mem::take(&mut self.poly);
        end_cap.clear();
        start_cap.clear();
        if closed {
            self.join(first.start(), prev, start_dir, self.join);
        } else {
            self.cap(&mut end_cap, last.end(), prev);
            self.cap(&mut start_cap, first.start(), -start_dir);
        }
        let Stroker {
            out, left, right, ..
        } = self;
        let ops = &mut out.ops;
        ops.reserve(left.len() + right.len() + end_cap.len() + start_cap.len());
        if closed {
            contour(ops, right.iter().copied());
            contour(ops, left.iter().rev().copied());
        } else {
            let all = right
                .iter()
                .chain(&end_cap)
                .chain(left.iter().rev())
                .chain(&start_cap);
            contour(ops, all.copied());
        }
        self.poly = start_cap;
        self.cap_buf = end_cap;
    }

    /// Pushes one straight piece `a -> b` (unit direction `u`) onto the
    /// side chains: its rectangle's left and right edges.
    /// Example: `(0,0) -> (4,0)`, `d = 1` -> left `(0,1) (4,1)`, right `(0,-1) (4,-1)`.
    fn edge(&mut self, a: V2, b: V2, u: V2) {
        self.pair(a, u);
        self.pair(b, u);
    }

    /// Pushes the two corners at `p` of a piece with unit direction `u`:
    /// `p ± d·perp(u)` onto the left and right chains.
    /// Example: `p = (0,0)`, `u = (1,0)`, `d = 1` -> left `(0,1)`, right `(0,-1)`.
    fn pair(&mut self, p: V2, u: V2) {
        let n = u.perp() * self.d;
        self.left.push(p + n);
        self.right.push(p - n);
    }

    /// The round join at chord vertex `p` from chord `(a, la)` to chord
    /// `(b, lb)` (unit directions, lengths) inside a curve. A small turn
    /// takes one point per side: outside, the corner where the offset
    /// edges meet, beyond the arc by `d(1/cos(θ/2) - 1) <= tol/2`; inside,
    /// where they cross, a corner of the two rectangles' overlap, valid
    /// while that crossing (`d·tan(θ/2)` from `p`) lies on both chords.
    /// Else both corners and the join, as everywhere.
    /// Example: straight on -> `p ± d·perp(a)`.
    fn chord_join(&mut self, p: V2, a: V2, la: f64, b: V2, lb: f64) {
        let (cross, dot) = (a.cross(b), a.dot(b));
        if dot >= self.tip_cos && self.d * cross.abs() <= (1.0 + dot) * la.min(lb) {
            let off = (a.perp() + b.perp()) * (self.d / (1.0 + dot));
            self.left.push(p + off);
            self.right.push(p - off);
        } else {
            self.pair(p, a);
            self.join(p, a, b, LineJoin::Round);
            self.pair(p, b);
        }
    }

    /// The body of one segment: a rectangle for a line; a cubic's curve
    /// bodies, split at its cusp. `lim0`, `lim1`: the end chords' largest
    /// sine of angle to the end tangents ([`Stroker::chord_params`]).
    /// Example: line `(0,0)-(4,0)`, `d = 1` -> rectangle `(0,-1)-(4,1)`.
    fn body(&mut self, seg: &Seg, lim0: f64, lim1: f64) {
        match *seg {
            Seg::Line(a, b) => {
                if let Some(u) = (b - a).unit() {
                    self.edge(a, b, u);
                }
            }
            Seg::Cubic(..) => match seg.cusp() {
                // At a cusp the tangent reverses: the normals on both
                // sides are one segment and sweep nothing, so the halves
                // meet with nothing between them (a bevel of a reversal).
                Some(t) => {
                    let (h0, h1) = (seg.sub(0.0, t), seg.sub(t, 1.0));
                    self.curve(&h0, lim0, self.strict);
                    let (a, b) = (h0.end_dir(), h1.start_dir());
                    self.join(
                        h1.start(),
                        a.unwrap_or(NO_DIR),
                        b.unwrap_or(NO_DIR),
                        LineJoin::Bevel,
                    );
                    self.curve(&h1, self.strict, lim1);
                }
                None => self.curve(seg, lim0, lim1),
            },
        }
    }

    /// The body of a cubic without cusps: its true end normals, the chord
    /// rectangles, round joins between chords and from the true normals
    /// to the end chords (module docs 3).
    /// Example: a quarter circle, thin line -> `n` rectangles, `n + 1` joins.
    fn curve(&mut self, seg: &Seg, lim0: f64, lim1: f64) {
        let (p0, p3) = (seg.start(), seg.end());
        let (t0, t1) = (
            seg.start_dir().unwrap_or(NO_DIR),
            seg.end_dir().unwrap_or(NO_DIR),
        );
        let mut ts = std::mem::take(&mut self.ts);
        self.chord_params(seg, lim0, lim1, &mut ts);
        // The previous chord: direction and length; none before the first.
        let mut prev: Option<(V2, f64)> = None;
        let mut a = p0;
        for (i, &t) in ts.iter().enumerate().skip(1) {
            let b = if i + 1 == ts.len() { p3 } else { seg.point(t) };
            let chord = b - a;
            let Some(u) = chord.unit() else {
                continue;
            };
            let len = chord.len();
            match prev {
                // The true start normal (a piece of zero length), the
                // join onto the first chord.
                None => {
                    self.pair(p0, t0);
                    self.join(p0, t0, u, LineJoin::Round);
                    self.pair(p0, u);
                }
                Some((pu, plen)) => self.chord_join(a, pu, plen, u, len),
            }
            prev = Some((u, len));
            a = b;
        }
        if let Some((pu, _)) = prev {
            self.pair(p3, pu);
            self.join(p3, pu, t1, LineJoin::Round);
            self.pair(p3, t1);
        }
        self.ts = ts;
    }

    /// A cubic's chord parameters: `n` equal steps by Wang's formula at
    /// `0.3·tol` ([`FLATTEN_SHARE`]), the first and last chords shortened
    /// until the sine of their
    /// angle to the end tangent is at most `lim0`, `lim1`: first to the
    /// length the end curvature allows (θ ≈ κℓ/2), then by halving.
    /// Example: a gentle arc, thin line -> `[0, 1/n, …, 1]` unrefined.
    fn chord_params(&self, seg: &Seg, lim0: f64, lim1: f64, ts: &mut Vec<f64>) {
        let n = seg.pieces(self.flat_err).max(1);
        ts.clear();
        ts.extend((0..=n).map(|i| i as f64 / n as f64));
        let Seg::Cubic(p0, p1, p2, p3) = *seg else {
            return;
        };
        let ok = |chord: V2, tangent: V2, lim: f64| match chord.unit() {
            Some(c) => c.dot(tangent) > 0.0 && c.cross(tangent).abs() <= lim,
            None => true,
        };
        // Parameter span of a chord whose angle to the end tangent is
        // within the limit: ℓ = 2θ/κ with κ = |B' × B''| / |B'|³.
        let span = |d1: V2, d2: V2, lim: f64| {
            let speed = d1.len();
            let k = d1.cross(d2).abs() / (speed * speed * speed);
            let s = 0.8 * 2.0 * lim.min(1.0).asin() / k / speed;
            if s.is_finite() { s } else { 1.0 }
        };
        let t0 = seg.start_dir().unwrap_or(NO_DIR);
        if !ok(seg.point(ts[1]) - p0, t0, lim0) {
            let first = span((p1 - p0) * 3.0, (p0 - p1 * 2.0 + p2) * 6.0, lim0);
            for _ in 0..48 {
                ts.insert(1, (0.5 * ts[1]).min(first));
                if ok(seg.point(ts[1]) - p0, t0, lim0) {
                    break;
                }
            }
        }
        let t1 = seg.end_dir().unwrap_or(NO_DIR);
        let k = ts.len() - 2;
        if !ok(p3 - seg.point(ts[k]), t1, lim1) {
            let last = span((p3 - p2) * 3.0, (p1 - p2 * 2.0 + p3) * 6.0, lim1);
            for _ in 0..48 {
                let k = ts.len() - 2;
                ts.insert(k + 1, (0.5 * (ts[k] + 1.0)).max(1.0 - last));
                if ok(p3 - seg.point(ts[k + 1]), t1, lim1) {
                    break;
                }
            }
        }
    }

    /// The join at `p` from incoming unit direction `a` to outgoing `b`
    /// onto the side chains: the outer side of the turn takes the join's
    /// points between the two pieces' corners (miter tip, arc; none for
    /// a bevel), the inner side passes through `p` (module docs, Outline).
    /// A miter beyond the limit is a bevel: `1 / cos(θ/2)` (θ the turning
    /// angle, `cos θ = a·b`) is miter length / width.
    /// Example: right angle left turn, miter, `d = 1` -> right `+tip`, left `+p`.
    fn join(&mut self, p: V2, a: V2, b: V2, kind: LineJoin) {
        let (cross, dot) = (a.cross(b), a.dot(b));
        if cross == 0.0 && dot > 0.0 {
            return; // Straight on: the pieces share their end edge.
        }
        // Outer side: right of a left turn (and of a reversal), else left.
        let right_outer = cross >= 0.0;
        let s = if right_outer { -self.d } else { self.d };
        let (na, nb) = (a.perp() * s, b.perp() * s);
        let (arc_step, arc_cos, limit) = (self.arc_step, self.arc_cos, self.miter_limit);
        let (outer, inner) = if right_outer {
            (&mut self.right, &mut self.left)
        } else {
            (&mut self.left, &mut self.right)
        };
        inner.push(p);
        match kind {
            LineJoin::Bevel => {}
            LineJoin::Miter => {
                let half = (0.5 * (1.0 + dot)).max(0.0).sqrt();
                if half > 0.0 && 1.0 / half <= limit {
                    outer.push(p + (na + nb) * (1.0 / (1.0 + dot)));
                }
            }
            LineJoin::Round => {
                // Within one arc step (most chord vertices): the corners
                // connect straight. A reversal sweeps through `a`.
                if cross == 0.0 || dot < arc_cos {
                    let angle = if cross == 0.0 {
                        std::f64::consts::PI
                    } else {
                        cross.atan2(dot)
                    };
                    arc(outer, p, na, angle, arc_step, false);
                }
            }
        }
    }

    /// Appends the cap at end point `p` facing outward along unit `e`:
    /// its points from the right corner `p - d·perp(e)` round the front to
    /// the left corner (counterclockwise), corners excluded (they end the
    /// side chains).
    /// Example: square, `p = (0,0)`, `e = (1,0)`, `d = 1` -> `(1,-1) (1,1)`.
    fn cap(&self, poly: &mut Vec<V2>, p: V2, e: V2) {
        let n = e.perp() * self.d;
        match self.cap {
            LineCap::Butt => {}
            LineCap::Square => {
                let f = e * self.d;
                poly.extend([p - n + f, p + n + f]);
            }
            LineCap::Round => arc(poly, p, -n, std::f64::consts::PI, self.arc_step, false),
        }
    }

    /// The mark of a zero-length dash at `p` with direction `e` (or of a
    /// degenerate subpath, round caps only): a disc (round), a square of
    /// side `width` along `e` (square), nothing (butt).
    /// Example: round, `d = 1` -> a unit disc around `p`.
    fn dot(&mut self, p: V2, e: V2) {
        let mut poly = std::mem::take(&mut self.poly);
        poly.clear();
        match self.cap {
            LineCap::Butt => {}
            LineCap::Square => {
                // Counterclockwise: n is e turned left.
                let (f, n) = (e * self.d, e.perp() * self.d);
                poly.extend([p - f - n, p + f - n, p + f + n, p - f + n]);
            }
            LineCap::Round => {
                let u0 = V2::new(self.d, 0.0);
                arc(&mut poly, p, u0, std::f64::consts::TAU, self.arc_step, true);
                poly.pop(); // The end repeats the start.
            }
        }
        // Built counterclockwise.
        contour(&mut self.out.ops, poly.iter().copied());
        self.poly = poly;
    }
}

/// Appends one contour (implicitly closed) to `ops`: `MoveTo` its first
/// point, `LineTo` the others; nothing for no points.
/// Example: `[(0,0), (1,0), (0,1)]` -> `MoveTo LineTo LineTo`.
fn contour(ops: &mut Vec<PathOp>, pts: impl Iterator<Item = V2>) {
    for (i, p) in pts.enumerate() {
        let p = p.point();
        ops.push(if i == 0 {
            PathOp::MoveTo(p)
        } else {
            PathOp::LineTo(p)
        });
    }
}

/// Appends to `out` the arc around `c` from `c + u0` through `angle`
/// radians (counterclockwise when positive) as an inscribed polyline of
/// steps of at most `max_step`; `ends` includes the end points, else only
/// the points between them.
/// Example: `u0 = (1,0)`, angle `π`, max step `π/2`, no ends -> `c + (0,1)`.
fn arc(out: &mut Vec<V2>, c: V2, u0: V2, angle: f64, max_step: f64, ends: bool) {
    let steps = (angle.abs() / max_step).ceil().max(1.0) as usize;
    let step = angle / steps as f64;
    let (cos, sin) = (step.cos(), step.sin());
    let mut u = u0;
    if ends {
        out.push(c + u);
    }
    for _ in 1..steps {
        u = u.rotate(cos, sin);
        out.push(c + u);
    }
    if ends {
        out.push(c + u.rotate(cos, sin));
    }
}

#[cfg(test)]
#[path = "stroke_test.rs"]
mod tests;
