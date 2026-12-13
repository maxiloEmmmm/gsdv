//! Layers of the transparency model (PDF 32000-1 §11): premultiplied
//! RGBA over a pixel rectangle, with the basic compositing formula
//! (§11.3.6) and the group computations (§11.4.8) for non-isolated and
//! knockout groups.
//!
//! In premultiplied terms (`c = α·C`), compositing a source of color
//! `Cs`, shape `f` and opacity `q` (`αs = f·q`) over a backdrop is
//!
//! ```text
//! c' = (1 − αs)·cb + αs·((1 − αb)·Cs + αb·B(Cb, Cs)),  α' = αb + αs − αb·αs
//! ```
//!
//! and in a knockout group, against the group's initial backdrop
//! `(c0, α0)` instead of the previous result:
//!
//! ```text
//! c' = (1 − f)·cb + (f − αs)·c0 + αs·((1 − α0)·Cs + α0·B(C0, Cs))
//! αg' = (1 − f)·αg + αs,   α' = α0 + αg' − α0·αg'
//! ```

use super::blend::BlendMode;
use super::color::Rgb;
use super::mask::IRect;

/// Premultiplied red, green, blue, alpha.
pub type Px = [f32; 4];

/// A layer: the page, a transparency group, a pattern's tiles or a soft
/// mask's contents.
#[derive(Clone, Debug)]
pub struct Layer {
    /// Its pixel rectangle of the canvas.
    pub rect: IRect,
    /// Premultiplied pixels, row-major over `rect`.
    pub px: Vec<Px>,
    /// The group's initial backdrop `(c0, α0)` (non-isolated groups and
    /// knockout groups; transparent for an isolated knockout group).
    pub initial: Option<Vec<Px>>,
    /// The group alpha `αg` (non-isolated and knockout groups).
    pub group_alpha: Option<Vec<f32>>,
    /// Objects composite with the initial backdrop (`/K true`).
    pub knockout: bool,
}

impl Layer {
    /// A transparent isolated, non-knockout layer over `rect`.
    /// Example: `Layer::new([0,0,2,2]).px` -> four transparent pixels.
    pub fn new(rect: IRect) -> Layer {
        let n = ((rect[2] - rect[0]).max(0) * (rect[3] - rect[1]).max(0)) as usize;
        Layer {
            rect,
            px: vec![[0.0; 4]; n],
            initial: None,
            group_alpha: None,
            knockout: false,
        }
    }

    /// A group layer over `rect` (§11.4): isolated groups start
    /// transparent, non-isolated ones with `backdrop`'s pixels (the
    /// parent layer); the group alpha is tracked when the group is
    /// non-isolated or knockout.
    /// Example: `group(r, false, false, &page)` -> a copy of the page over `r`.
    pub fn group(rect: IRect, isolated: bool, knockout: bool, backdrop: &Layer) -> Layer {
        let mut l = Layer::new(rect);
        if !isolated {
            for y in rect[1]..rect[3] {
                for x in rect[0]..rect[2] {
                    if let (Some(i), Some(j)) = (l.index(x, y), backdrop.index(x, y)) {
                        l.px[i] = backdrop.px[j];
                    }
                }
            }
        }
        if !isolated || knockout {
            l.initial = Some(l.px.clone());
            l.group_alpha = Some(vec![0.0; l.px.len()]);
        }
        l.knockout = knockout;
        l
    }

    /// Index of canvas pixel `(x, y)` in `px`, `None` outside `rect`.
    /// Example: rect `[2,2,4,4]`, `(3, 2)` -> `Some(1)`.
    #[inline]
    pub fn index(&self, x: i32, y: i32) -> Option<usize> {
        let [x0, y0, x1, y1] = self.rect;
        (x >= x0 && y >= y0 && x < x1 && y < y1).then(|| ((y - y0) * (x1 - x0) + (x - x0)) as usize)
    }

    /// Composites a source of non-premultiplied color `cs`, shape
    /// `shape` and opacity `opacity` into pixel `i` (module docs).
    /// Example: opaque red at shape 0.5 over transparent -> `[0.5, 0, 0, 0.5]`.
    #[inline]
    pub fn composite(&mut self, i: usize, cs: Rgb, shape: f32, opacity: f32, blend: BlendMode) {
        let a_s = shape * opacity;
        if self.knockout {
            self.composite_knockout(i, cs, shape, a_s, blend);
            return;
        }
        if a_s <= 0.0 {
            return;
        }
        let d = self.px[i];
        let ab = d[3];
        let k = 1.0 - a_s;
        if blend == BlendMode::Normal || ab <= 0.0 {
            self.px[i] = [
                d[0] * k + cs[0] * a_s,
                d[1] * k + cs[1] * a_s,
                d[2] * k + cs[2] * a_s,
                ab + a_s - ab * a_s,
            ];
        } else {
            let cb = [d[0] / ab, d[1] / ab, d[2] / ab];
            let b = blend.blend(cb, cs);
            let mut out = [0.0; 4];
            for c in 0..3 {
                out[c] = d[c] * k + a_s * ((1.0 - ab) * cs[c] + ab * b[c]);
            }
            out[3] = ab + a_s - ab * a_s;
            self.px[i] = out;
        }
        if let Some(g) = &mut self.group_alpha {
            g[i] += a_s - g[i] * a_s;
        }
    }

    /// The knockout form of [`Layer::composite`] (module docs).
    /// Example: a second opaque object over the first in an isolated
    /// knockout group replaces it.
    fn composite_knockout(&mut self, i: usize, cs: Rgb, f: f32, a_s: f32, blend: BlendMode) {
        if f <= 0.0 {
            return;
        }
        let c0 = self.initial.as_ref().map_or([0.0; 4], |v| v[i]);
        let a0 = c0[3];
        let src = if a0 > 0.0 && blend != BlendMode::Normal {
            let b = blend.blend([c0[0] / a0, c0[1] / a0, c0[2] / a0], cs);
            [
                (1.0 - a0) * cs[0] + a0 * b[0],
                (1.0 - a0) * cs[1] + a0 * b[1],
                (1.0 - a0) * cs[2] + a0 * b[2],
            ]
        } else {
            cs
        };
        let d = self.px[i];
        let mut out = [0.0; 4];
        for c in 0..3 {
            out[c] = (1.0 - f) * d[c] + (f - a_s) * c0[c] + a_s * src[c];
        }
        let g = match &mut self.group_alpha {
            Some(g) => {
                g[i] = (1.0 - f) * g[i] + a_s;
                g[i]
            }
            None => (1.0 - f) * d[3] + a_s,
        };
        out[3] = a0 + g - a0 * g;
        self.px[i] = out;
    }

    /// The group's result to composite onto its parent: for a
    /// non-isolated group the backdrop is taken out again (§11.4.8:
    /// `C = Cn + (Cn − C0)·(α0/αgn − α0)`, `α = αgn`); isolated groups
    /// are their pixels. Afterwards `px` holds premultiplied result
    /// pixels with alpha `αgn`.
    /// Example: a non-isolated group that painted nothing -> transparent.
    pub fn finish_group(&mut self) {
        let (Some(initial), Some(ga)) = (&self.initial, &self.group_alpha) else {
            return;
        };
        for i in 0..self.px.len() {
            let (cn, c0, agn) = (self.px[i], initial[i], ga[i]);
            let a0 = c0[3];
            if a0 <= 0.0 {
                // Isolated (knockout) group or a transparent backdrop:
                // the pixels are the group's own.
                continue;
            }
            if agn <= 0.0 {
                self.px[i] = [0.0; 4];
                continue;
            }
            let an = cn[3].max(1e-12);
            let mut out = [0.0; 4];
            for c in 0..3 {
                let (vn, v0) = (cn[c] / an, c0[c] / a0);
                let v = vn + (vn - v0) * (a0 / agn - a0);
                out[c] = v.clamp(0.0, 1.0) * agn;
            }
            out[3] = agn;
            self.px[i] = out;
        }
    }
}
