//! Affine maps `[a b c d e f]` (PDF 32000-1 §8.3.4):
//! `(x, y) -> (a x + c y + e, b x + d y + f)`.

use texmath::pgf::Matrix;

/// A translation. Example: `translate(2, 3)` -> `[1 0 0 1 2 3]`.
pub fn translate(x: f64, y: f64) -> Matrix {
    [1.0, 0.0, 0.0, 1.0, x, y]
}

/// `outer ∘ inner`: first `inner`, then `outer`. PDF's `cm` makes the
/// new CTM `compose(ctm, m)` (§8.4.4: `CTM' = M × CTM` in row vectors).
/// Example: `compose(translate(1, 0), scale 2)` maps `(1, 0)` to `(3, 0)`.
pub fn compose(outer: &Matrix, inner: &Matrix) -> Matrix {
    let [a, b, c, d, e, f] = *outer;
    let [p, q, r, s, t, u] = *inner;
    [
        a * p + c * q,
        b * p + d * q,
        a * r + c * s,
        b * r + d * s,
        a * t + c * u + e,
        b * t + d * u + f,
    ]
}

/// The image of a point. Example: `translate(1, 2)`, `(0, 0)` -> `(1, 2)`.
pub fn apply(m: &Matrix, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// The inverse map, `None` when singular.
/// Example: `translate(1, 2)` -> `translate(-1, -2)`.
pub fn invert(m: &Matrix) -> Option<Matrix> {
    let [a, b, c, d, e, f] = *m;
    let det = a * d - b * c;
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    Some([ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)])
}

/// The largest factor by which the map stretches a length (its largest
/// singular value). Example: `[2 0 0 -3 5 5]` -> `3`.
pub fn max_scale(m: &Matrix) -> f64 {
    let [a, b, c, d, _, _] = *m;
    // Singular values of [[a c] [b d]]: sqrt of the eigenvalues of MᵀM.
    let p = a * a + b * b;
    let q = a * c + b * d;
    let r = c * c + d * d;
    let mean = (p + r) / 2.0;
    let dev = (((p - r) / 2.0).powi(2) + q * q).sqrt();
    (mean + dev).max(0.0).sqrt()
}

/// The square root of the area factor `|det|`: the mean stretch.
/// Example: `[2 0 0 8 0 0]` -> `4`.
pub fn mean_scale(m: &Matrix) -> f64 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
}
