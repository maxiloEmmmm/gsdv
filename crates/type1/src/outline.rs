//! Glyph outlines in character space (font units, 1000 per em with the
//! usual FontMatrix `[0.001 0 0 0.001 0 0]`): closed contours of lines and
//! cubic Bézier curves, as `endchar` fills them (black book §6.4), and the
//! exact bounding box of the curves.

/// A point in character space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    /// x in font units.
    pub x: f64,
    /// y in font units, up.
    pub y: f64,
}

/// One piece of a contour, from the end of the previous piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    /// Straight line to the point.
    Line(Point),
    /// Cubic Bézier curve: two control points, then the end point.
    Cubic(Point, Point, Point),
}

/// One subpath; filling closes it from its last point back to `start`.
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    /// First point (the `rmoveto` target).
    pub start: Point,
    /// The pieces after `start`; never empty.
    pub segments: Vec<Segment>,
}

/// The path of a glyph: every subpath, filled with the nonzero winding rule.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    /// Subpaths in charstring order.
    pub contours: Vec<Contour>,
}

/// An axis-aligned box in font units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BBox {
    /// Left edge.
    pub x_min: f64,
    /// Bottom edge.
    pub y_min: f64,
    /// Right edge.
    pub x_max: f64,
    /// Top edge.
    pub y_max: f64,
}

/// A glyph: its outline and horizontal advance.
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    /// CharStrings name, e.g. `parenleft`.
    pub name: String,
    /// Width vector x from `hsbw`/`sbw` (`wx`), in font units.
    pub advance: f64,
    /// The outline; empty for blank glyphs such as `space`.
    pub outline: Outline,
}

impl Outline {
    /// Exact bounding box of the filled area: every on-curve point and the
    /// true extrema of the cubics (roots of the derivative), not the control
    /// polygon. `None` for an empty outline.
    /// Example: one cubic (0,0) (0,100) (100,100) (100,0) -> x 0..100, y 0..75.
    pub fn bbox(&self) -> Option<BBox> {
        let mut b: Option<BBox> = None;
        let mut add = |p: Point| {
            let r = b.get_or_insert(BBox {
                x_min: p.x,
                y_min: p.y,
                x_max: p.x,
                y_max: p.y,
            });
            r.x_min = r.x_min.min(p.x);
            r.y_min = r.y_min.min(p.y);
            r.x_max = r.x_max.max(p.x);
            r.y_max = r.y_max.max(p.y);
        };
        for c in &self.contours {
            add(c.start);
            let mut from = c.start;
            for s in &c.segments {
                match *s {
                    Segment::Line(p) => {
                        add(p);
                        from = p;
                    }
                    Segment::Cubic(c1, c2, p) => {
                        add(p);
                        for t in extrema(from.x, c1.x, c2.x, p.x)
                            .into_iter()
                            .chain(extrema(from.y, c1.y, c2.y, p.y))
                            .flatten()
                        {
                            add(cubic_at(from, c1, c2, p, t));
                        }
                        from = p;
                    }
                }
            }
        }
        b
    }

    /// Starts a subpath at `p`; a subpath that got no segments is dropped,
    /// as a PostScript `moveto` replaces a lone previous `moveto`.
    /// Example: `move_to(a); move_to(b); line_to(c)` -> one contour b-c.
    pub(crate) fn move_to(&mut self, p: Point) {
        match self.contours.last_mut() {
            Some(c) if c.segments.is_empty() => c.start = p,
            _ => self.contours.push(Contour {
                start: p,
                segments: Vec::new(),
            }),
        }
    }

    /// Appends a segment to the last subpath (the caller has started one).
    /// Example: after `move_to(a)`, `push(Segment::Line(b))` -> contour a-b.
    pub(crate) fn push(&mut self, s: Segment) {
        if let Some(c) = self.contours.last_mut() {
            c.segments.push(s);
        }
    }

    /// Drops a trailing subpath without segments (a final lone `rmoveto`).
    /// Example: contours `[a-b, c]` -> `[a-b]`.
    pub(crate) fn finish(&mut self) {
        if self.contours.last().is_some_and(|c| c.segments.is_empty()) {
            self.contours.pop();
        }
    }
}

/// Parameters `t` in (0, 1) where one coordinate of the cubic
/// `p0 p1 p2 p3` has a zero derivative: `a t² + b t + c = 0` with
/// `a = -p0 + 3p1 - 3p2 + p3`, `b = 2(p0 - 2p1 + p2)`, `c = p1 - p0`.
/// Example: `extrema(0, 100, 100, 0)` -> `[Some(0.5), None]`.
fn extrema(p0: f64, p1: f64, p2: f64, p3: f64) -> [Option<f64>; 2] {
    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b = 2.0 * (p0 - 2.0 * p1 + p2);
    let c = p1 - p0;
    let inside = |t: f64| (t > 0.0 && t < 1.0).then_some(t);
    if a == 0.0 {
        return [if b == 0.0 { None } else { inside(-c / b) }, None];
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return [None, None];
    }
    // Stable roots: q = -(b + sign(b)·√disc)/2, t1 = q/a, t2 = c/q.
    let q = -0.5 * (b + b.signum() * disc.sqrt());
    let t1 = q / a;
    let t2 = if q == 0.0 { t1 } else { c / q };
    [inside(t1), inside(t2)]
}

/// The point at `t` on the cubic `p0 c1 c2 p3` (Bernstein form).
/// Example: `t = 0.5` on (0,0) (0,100) (100,100) (100,0) -> (50, 75).
fn cubic_at(p0: Point, c1: Point, c2: Point, p3: Point, t: f64) -> Point {
    let u = 1.0 - t;
    let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    Point {
        x: w0 * p0.x + w1 * c1.x + w2 * c2.x + w3 * p3.x,
        y: w0 * p0.y + w1 * c1.y + w2 * c2.y + w3 * p3.y,
    }
}
