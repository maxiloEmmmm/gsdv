//! The graphics state (PDF 32000-1 §8.4, tables 52 and 53) as far as
//! the instruction model sets it, saved and restored by `q`/`Q`.

use std::rc::Rc;

use texmath::pgf::{ColorSpace, Matrix, Pattern};

use super::blend::BlendMode;
use super::color::{BLACK, Rgb};
use super::mask::Mask;

/// What fills or strokes paint with.
#[derive(Clone, Debug)]
pub enum Paint {
    /// A device color.
    Color(Rgb),
    /// A tiling pattern; for an uncolored one (paint type 2) its color.
    Pattern(Rc<Pattern>, Rgb),
    /// Nothing (the initial color of a pattern color space, §8.6.8).
    None,
}

/// A device-space bounding box `[x0, y0, x1, y1]` in pixels.
pub type DBox = [f64; 4];

/// The overlap of two optional boxes (`None`: unbounded).
/// Example: `Some([0,0,4,4]) ∩ None` -> `Some([0,0,4,4])`.
pub fn meet(a: Option<DBox>, b: Option<DBox>) -> Option<DBox> {
    match (a, b) {
        (Some(a), Some(b)) => Some([
            a[0].max(b[0]),
            a[1].max(b[1]),
            a[2].min(b[2]),
            a[3].min(b[3]),
        ]),
        (a, None) => a,
        (None, b) => b,
    }
}

/// The graphics state.
#[derive(Clone, Debug)]
pub struct GState {
    /// User space to device pixels (absolute, y down, origin at the
    /// reference point).
    pub ctm: Matrix,
    /// Device bounds of the clipping path (`None`: unclipped).
    pub clip_box: Option<DBox>,
    /// The clipping path's coverage (raster pass; `None`: unclipped).
    pub clip: Option<Rc<Mask>>,
    /// Device bounds of the soft mask's extent (`None`: no mask).
    pub mask_box: Option<DBox>,
    /// The soft mask (raster pass).
    pub soft_mask: Option<Rc<Mask>>,
    /// Nonstroking paint.
    pub fill: Paint,
    /// Stroking paint.
    pub stroke: Paint,
    /// Nonstroking color space.
    pub fill_space: ColorSpace,
    /// Stroking color space.
    pub stroke_space: ColorSpace,
    /// Line width, user space.
    pub line_width: f64,
    /// `J`: 0 butt, 1 round, 2 square.
    pub line_cap: u8,
    /// `j`: 0 miter, 1 round, 2 bevel.
    pub line_join: u8,
    /// `M`.
    pub miter_limit: f64,
    /// `d`: on/off lengths and phase; `None` solid.
    pub dash: Option<(Vec<f64>, f64)>,
    /// `/ca`.
    pub fill_alpha: f32,
    /// `/CA`.
    pub stroke_alpha: f32,
    /// `/BM`.
    pub blend: BlendMode,
}

impl GState {
    /// The initial state (table 52) with the given CTM.
    /// Example: `GState::new(m).line_width` -> `1`.
    pub fn new(ctm: Matrix) -> GState {
        GState {
            ctm,
            clip_box: None,
            clip: None,
            mask_box: None,
            soft_mask: None,
            fill: Paint::Color(BLACK),
            stroke: Paint::Color(BLACK),
            fill_space: ColorSpace::Gray,
            stroke_space: ColorSpace::Gray,
            line_width: 1.0,
            line_cap: 0,
            line_join: 0,
            miter_limit: 10.0,
            dash: None,
            fill_alpha: 1.0,
            stroke_alpha: 1.0,
            blend: BlendMode::Normal,
        }
    }

    /// Bounds of what may be painted: clip and soft mask extents.
    /// Example: no clip, no mask -> `None`.
    pub fn paint_box(&self) -> Option<DBox> {
        meet(self.clip_box, self.mask_box)
    }
}
