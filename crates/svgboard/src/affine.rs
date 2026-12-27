//! Plane transforms and rectangles as plain numbers, so that a host needs no renderer types.
use resvg::usvg::Transform;

/// A transform in the order of SVG's `matrix(a b c d e f)`: x' = a·x + c·y + e, y' = b·x + d·y + f.
/// Example: a move by (10, 5) -> {a: 1, b: 0, c: 0, d: 1, e: 10, f: 5}.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Affine {
    /// x to x.
    pub a: f32,
    /// x to y.
    pub b: f32,
    /// y to x.
    pub c: f32,
    /// y to y.
    pub d: f32,
    /// Move along x, in board units.
    pub e: f32,
    /// Move along y, in board units.
    pub f: f32,
}

/// What a transform does to a shape around a point: turn, stretch and slant. Example: 90° clockwise
/// at twice the size -> {angle: π/2, sx: 2, sy: 2, slant: 0}.
#[derive(Debug, Clone, Copy)]
struct Parts {
    /// Radians, clockwise on screen.
    angle: f32,
    /// Stretch along the turned x axis.
    sx: f32,
    /// Stretch along the turned y axis; negative when mirrored.
    sy: f32,
    /// How far y leans along x.
    slant: f32,
}

impl Affine {
    /// Leaves everything where it is.
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    /// A move. Example: (10, 5) applied to (1, 1) -> (11, 6).
    pub fn translate(x: f32, y: f32) -> Self {
        Self {
            e: x,
            f: y,
            ..Self::IDENTITY
        }
    }

    /// `self` after `inner`. Example: translate(10, 0).then_inner(scale 2) takes (1, 0) to (12, 0).
    pub fn mul(&self, inner: &Self) -> Self {
        Self {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            e: self.a * inner.e + self.c * inner.f + self.e,
            f: self.b * inner.e + self.d * inner.f + self.f,
        }
    }

    /// Where a point goes. Example: translate(10, 5) and (1, 1) -> (11, 6).
    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    /// The way back; None when the shape is squashed to a line or a point. Example: translate(10, 5)
    /// -> translate(-10, -5); scale 0 -> None.
    pub fn inverse(&self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if !det.is_finite() || det.abs() < 1e-9 {
            return None;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(Self {
            a,
            b,
            c,
            d,
            e: -(a * self.e + c * self.f),
            f: -(b * self.e + d * self.f),
        })
    }

    /// Whether both put a board-sized drawing on the same pixels. Example: e = 10 and 10.001 -> true.
    pub fn near(&self, other: &Self) -> bool {
        let turn = [
            (self.a, other.a),
            (self.b, other.b),
            (self.c, other.c),
            (self.d, other.d),
        ];
        turn.iter().all(|(x, y)| (x - y).abs() < 1e-5)
            && (self.e - other.e).abs() < 0.02
            && (self.f - other.f).abs() < 0.02
    }

    /// Between `self` (0) and `to` (1) as a body moves: `pivot` goes straight, the turn takes the short
    /// way, sizes grow evenly. Example: from 0° to 90° around its middle, at 0.5 -> 45°, full size.
    pub fn between(&self, to: &Self, pivot: (f32, f32), at: f32) -> Self {
        let mix = |x: f32, y: f32| x + (y - x) * at;
        let (from, goal) = (self.parts(), to.parts());
        // A mirrored end has no turn that leads there: the numbers go over one by one.
        let turned = if from.sy * goal.sy > 0.0 {
            let mut angle = goal.angle - from.angle;
            if angle > std::f32::consts::PI {
                angle -= std::f32::consts::TAU;
            } else if angle < -std::f32::consts::PI {
                angle += std::f32::consts::TAU;
            }
            let (sin, cos) = (from.angle + angle * at).sin_cos();
            let (sx, sy) = (mix(from.sx, goal.sx), mix(from.sy, goal.sy));
            let slant = mix(from.slant, goal.slant);
            Self {
                a: cos * sx,
                b: sin * sx,
                c: cos * slant - sin * sy,
                d: sin * slant + cos * sy,
                e: 0.0,
                f: 0.0,
            }
        } else {
            Self {
                a: mix(self.a, to.a),
                b: mix(self.b, to.b),
                c: mix(self.c, to.c),
                d: mix(self.d, to.d),
                e: 0.0,
                f: 0.0,
            }
        };
        let (start, end) = (self.apply(pivot.0, pivot.1), to.apply(pivot.0, pivot.1));
        let (x, y) = turned.apply(pivot.0, pivot.1);
        Self {
            e: mix(start.0, end.0) - x,
            f: mix(start.1, end.1) - y,
            ..turned
        }
    }

    /// Turn, stretch and slant of the transform. Example: scale 2 -> {angle: 0, sx: 2, sy: 2, slant: 0}.
    fn parts(&self) -> Parts {
        let sx = self.a.hypot(self.b);
        if sx < 1e-9 {
            return Parts {
                angle: 0.0,
                sx,
                sy: self.d,
                slant: self.c,
            };
        }
        let (cos, sin) = (self.a / sx, self.b / sx);
        Parts {
            angle: sin.atan2(cos),
            sx,
            sy: cos * self.d - sin * self.c,
            slant: cos * self.c + sin * self.d,
        }
    }
}

impl From<Transform> for Affine {
    fn from(t: Transform) -> Self {
        Self {
            a: t.sx,
            b: t.ky,
            c: t.kx,
            d: t.sy,
            e: t.tx,
            f: t.ty,
        }
    }
}

impl From<Affine> for Transform {
    fn from(t: Affine) -> Self {
        Transform::from_row(t.a, t.b, t.c, t.d, t.e, t.f)
    }
}

/// A rectangle in board units. Example: {x: 10, y: 20, width: 30, height: 5}.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

impl Rect {
    /// From two corners. Example: (1, 2, 4, 6) -> {x: 1, y: 2, width: 3, height: 4}.
    pub fn of_corners(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }

    /// The middle, e.g. {0, 0, 10, 4} -> (5, 2).
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// Whether the point is inside, edges included. Example: {0, 0, 10, 4} and (10, 4) -> true.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        (self.x..=self.x + self.width).contains(&x) && (self.y..=self.y + self.height).contains(&y)
    }

    /// The smallest one around both. Example: {0,0,1,1} and {5,5,1,1} -> {0,0,6,6}.
    pub fn union(&self, other: &Self) -> Self {
        Self::of_corners(
            self.x.min(other.x),
            self.y.min(other.y),
            (self.x + self.width).max(other.x + other.width),
            (self.y + self.height).max(other.y + other.height),
        )
    }

    /// The smallest upright one around the transformed corners. Example: {0,0,2,1} turned 90° ->
    /// 1 wide, 2 high.
    pub fn under(&self, t: &Affine) -> Self {
        let (r, b) = (self.x + self.width, self.y + self.height);
        let corners = [(self.x, self.y), (r, self.y), (self.x, b), (r, b)];
        let at = corners.map(|(x, y)| t.apply(x, y));
        let of = |f: fn(f32, f32) -> f32, g: fn(&(f32, f32)) -> f32, start| {
            at.iter().map(g).fold(start, f)
        };
        Self::of_corners(
            of(f32::min, |p| p.0, f32::INFINITY),
            of(f32::min, |p| p.1, f32::INFINITY),
            of(f32::max, |p| p.0, f32::NEG_INFINITY),
            of(f32::max, |p| p.1, f32::NEG_INFINITY),
        )
    }
}

impl From<resvg::usvg::Rect> for Rect {
    fn from(r: resvg::usvg::Rect) -> Self {
        Self::of_corners(r.left(), r.top(), r.right(), r.bottom())
    }
}
