//! Font-agnostic outlines: contours of `MoveTo` / `LineTo` / `CubicTo`
//! in font units (y up), the shape a Type 1 charstring interpreter
//! produces, plus the affine map that places them in pixels.
//!
//! Every `MoveTo` starts a contour; contours are closed implicitly (a
//! straight edge from the last point back to the contour's start), as
//! filling closes them in PostScript. `Close` (PDF `h`) matters only to
//! stroking: it joins the contour's end to its start instead of capping
//! both; a segment after it starts a new contour at that start.

/// A point in font units or pixels, depending on the space.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Point {
    /// Horizontal coordinate.
    pub x: f32,
    /// Vertical coordinate (font units: up; pixels: down).
    pub y: f32,
}

impl Point {
    /// A point from its coordinates. Example: `Point::new(1.0, 2.0)` -> `(1, 2)`.
    pub const fn new(x: f32, y: f32) -> Point {
        Point { x, y }
    }
}

/// One drawing operation; the current point is the end of the previous one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PathOp {
    /// Starts a new contour at the point.
    MoveTo(Point),
    /// A straight edge to the point.
    LineTo(Point),
    /// A cubic Bézier with two control points and the end point.
    CubicTo(Point, Point, Point),
    /// Closes the contour (PDF `h`); the current point returns to its start.
    Close,
}

/// An outline: its operations in drawing order. An operation before the
/// first `MoveTo` starts from `(0, 0)`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Path {
    /// The operations, one contour per `MoveTo`.
    pub ops: Vec<PathOp>,
}

/// An axis-aligned rectangle, `min <= max` on both axes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    /// Smallest x and y.
    pub min: Point,
    /// Largest x and y.
    pub max: Point,
}

/// `p -> (p.x * scale_x + tx, p.y * scale_y + ty)`: scaling, an optional
/// flip (negative scale) and a translation, which is all that placing a
/// glyph needs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Transform {
    /// Factor on x.
    pub scale_x: f32,
    /// Factor on y; negative flips font units (y up) into pixels (y down).
    pub scale_y: f32,
    /// Added to x after scaling.
    pub tx: f32,
    /// Added to y after scaling.
    pub ty: f32,
}

impl Transform {
    /// The map that changes nothing.
    pub const IDENTITY: Transform = Transform {
        scale_x: 1.0,
        scale_y: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    /// Font units (y up) at `scale` pixels per unit with the glyph origin
    /// at pixel `(x, y)` (y down).
    /// Example: `glyph(0.01, 5.0, 20.0).apply((100, 700))` -> `(6, 13)`.
    pub fn glyph(scale: f32, x: f32, y: f32) -> Transform {
        Transform {
            scale_x: scale,
            scale_y: -scale,
            tx: x,
            ty: y,
        }
    }

    /// The image of a point. Example: identity, `(1, 2)` -> `(1, 2)`.
    pub fn apply(&self, p: Point) -> Point {
        Point::new(p.x * self.scale_x + self.tx, p.y * self.scale_y + self.ty)
    }

    /// The image of a rectangle, normalized (a flip swaps min and max).
    /// Example: `glyph(1, 0, 0)` on `(0,0)-(2,3)` -> `(0,-3)-(2,0)`.
    pub fn rect(&self, r: Rect) -> Rect {
        let (a, b) = (self.apply(r.min), self.apply(r.max));
        Rect {
            min: Point::new(a.x.min(b.x), a.y.min(b.y)),
            max: Point::new(a.x.max(b.x), a.y.max(b.y)),
        }
    }
}

impl Rect {
    /// The smallest rectangle holding both. Example: `(0,0)-(1,1) ∪ (2,2)-(3,3)` -> `(0,0)-(3,3)`.
    pub fn union(self, o: Rect) -> Rect {
        Rect {
            min: Point::new(self.min.x.min(o.min.x), self.min.y.min(o.min.y)),
            max: Point::new(self.max.x.max(o.max.x), self.max.y.max(o.max.y)),
        }
    }

    /// The rectangle grown to hold `p`. Example: `(0,0)-(1,1)` + `(2,-1)` -> `(0,-1)-(2,1)`.
    fn include(self, p: Point) -> Rect {
        self.union(Rect { min: p, max: p })
    }
}

impl Path {
    /// An empty outline. Example: `Path::new().bbox()` -> `None`.
    pub fn new() -> Path {
        Path::default()
    }

    /// Starts a contour at `(x, y)`. Example: `move_to(0, 0)` -> `[MoveTo(0,0)]`.
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.ops.push(PathOp::MoveTo(Point::new(x, y)));
    }

    /// A straight edge to `(x, y)`. Example: `line_to(1, 0)` -> `LineTo(1,0)`.
    pub fn line_to(&mut self, x: f32, y: f32) {
        self.ops.push(PathOp::LineTo(Point::new(x, y)));
    }

    /// A cubic to `(x, y)` with control points `(x1, y1)`, `(x2, y2)`.
    /// Example: `cubic_to(0,1, 1,1, 1,0)` -> `CubicTo((0,1),(1,1),(1,0))`.
    pub fn cubic_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.ops.push(PathOp::CubicTo(
            Point::new(x1, y1),
            Point::new(x2, y2),
            Point::new(x, y),
        ));
    }

    /// Closes the current contour (PDF `h`). Example: `close()` -> `Close`.
    pub fn close(&mut self) {
        self.ops.push(PathOp::Close);
    }

    /// A rectangle contour `(x0, y0)-(x1, y1)`, counterclockwise with y up.
    /// Example: `rect(0,0,2,1)` -> `MoveTo(0,0) LineTo(2,0) LineTo(2,1) LineTo(0,1)`.
    pub fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.move_to(x0, y0);
        self.line_to(x1, y0);
        self.line_to(x1, y1);
        self.line_to(x0, y1);
    }

    /// The exact bounding box of the ink: segment end points and the
    /// extrema of every cubic (roots of its derivative), not the control
    /// points. A `MoveTo` that no segment follows adds nothing; `None`
    /// when there is no segment.
    /// Example: `MoveTo(0,0) CubicTo((0,4),(4,4),(4,0))` -> `(0,0)-(4,3)`.
    pub fn bbox(&self) -> Option<Rect> {
        let mut bb: Option<Rect> = None;
        let mut cur = Point::default();
        let mut start = cur;
        let add = |bb: &mut Option<Rect>, p: Point| {
            *bb = Some(match *bb {
                Some(r) => r.include(p),
                None => Rect { min: p, max: p },
            });
        };
        for op in &self.ops {
            match *op {
                PathOp::MoveTo(p) => {
                    cur = p;
                    start = p;
                }
                PathOp::Close => cur = start,
                PathOp::LineTo(p) => {
                    add(&mut bb, cur);
                    add(&mut bb, p);
                    cur = p;
                }
                PathOp::CubicTo(c1, c2, p) => {
                    add(&mut bb, cur);
                    add(&mut bb, p);
                    let xs = cubic_extrema(cur.x, c1.x, c2.x, p.x);
                    let ys = cubic_extrema(cur.y, c1.y, c2.y, p.y);
                    for t in xs.into_iter().chain(ys).flatten() {
                        add(&mut bb, cubic_point(cur, c1, c2, p, t));
                    }
                    cur = p;
                }
            }
        }
        bb
    }
}

/// The point at parameter `t` of the cubic `p0 c1 c2 p3`.
/// Example: `t = 0` -> `p0`; `t = 1` -> `p3`.
pub fn cubic_point(p0: Point, c1: Point, c2: Point, p3: Point, t: f32) -> Point {
    let u = 1.0 - t;
    let (b0, b1, b2, b3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    Point::new(
        b0 * p0.x + b1 * c1.x + b2 * c2.x + b3 * p3.x,
        b0 * p0.y + b1 * c1.y + b2 * c2.y + b3 * p3.y,
    )
}

/// The parameters in `(0, 1)` where one coordinate of a cubic has a
/// zero derivative: roots of `a t² + b t + c` with
/// `a = -p0 + 3p1 - 3p2 + p3`, `b = 2(p0 - 2p1 + p2)`, `c = p1 - p0`
/// (the derivative over 3).
/// Example: `(0, 4, 4, 0)` -> `[Some(0.5), None]`.
fn cubic_extrema(p0: f32, p1: f32, p2: f32, p3: f32) -> [Option<f32>; 2] {
    let (p0, p1, p2, p3) = (p0 as f64, p1 as f64, p2 as f64, p3 as f64);
    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b = 2.0 * (p0 - 2.0 * p1 + p2);
    let c = p1 - p0;
    let inside = |t: f64| (t > 0.0 && t < 1.0).then_some(t as f32);
    let scale = a.abs().max(b.abs()).max(c.abs());
    if scale == 0.0 {
        return [None, None];
    }
    if a.abs() <= 1e-12 * scale {
        // Quadratic term vanishes: the derivative is linear.
        return [if b != 0.0 { inside(-c / b) } else { None }, None];
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return [None, None];
    }
    // Citardauq form avoids cancellation for the smaller root.
    let q = -0.5 * (b + b.signum() * disc.sqrt());
    let r1 = q / a;
    let r2 = if q != 0.0 { c / q } else { r1 };
    [inside(r1), inside(r2)]
}

#[cfg(test)]
#[path = "path_test.rs"]
mod tests;
