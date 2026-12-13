//! Coverage masks over a pixel rectangle of the canvas: clipping paths
//! (PDF 32000-1 §8.5.4) and soft masks (§11.6.5). Outside its rectangle
//! a mask is 0.

/// A pixel rectangle `[x0, y0, x1, y1]` (x1, y1 exclusive) of the canvas.
pub type IRect = [i32; 4];

/// The overlap of two rectangles (empty: `x1 <= x0` or `y1 <= y0`).
/// Example: `[0,0,4,4] ∩ [2,2,6,6]` -> `[2,2,4,4]`.
pub fn intersect(a: IRect, b: IRect) -> IRect {
    [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ]
}

/// Whether a rectangle has no pixel. Example: `[2,2,2,5]` -> `true`.
pub fn is_empty(r: IRect) -> bool {
    r[2] <= r[0] || r[3] <= r[1]
}

/// Values in `[0, 1]` over a rectangle.
#[derive(Clone, Debug)]
pub struct Mask {
    /// The rectangle the values cover.
    pub rect: IRect,
    /// Row-major values, `width · height` of `rect`.
    pub data: Vec<f32>,
}

impl Mask {
    /// A mask covering nothing. Example: `empty().at(0, 0)` -> `0`.
    pub fn empty() -> Mask {
        Mask {
            rect: [0, 0, 0, 0],
            data: Vec::new(),
        }
    }

    /// The value at canvas pixel `(x, y)`, 0 outside the rectangle.
    /// Example: a mask of `[0,0,1,1]` with `[0.5]` at `(0, 0)` -> `0.5`.
    #[inline]
    pub fn at(&self, x: i32, y: i32) -> f32 {
        let [x0, y0, x1, y1] = self.rect;
        if x < x0 || y < y0 || x >= x1 || y >= y1 {
            return 0.0;
        }
        self.data[((y - y0) * (x1 - x0) + (x - x0)) as usize]
    }
}
