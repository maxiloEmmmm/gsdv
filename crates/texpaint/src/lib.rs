//! Formula painting for texmath: glyph outlines and rules of a typeset
//! formula into one 8-bit coverage image, in pure Rust.
//!
//! - [`Path`]: font-agnostic outlines (move / line / cubic, font units,
//!   y up) with an exact bounding box; [`Transform`] places them.
//! - [`flatten`]: cubics to polylines within a pixel tolerance
//!   (Wang's formula, [`DEFAULT_TOLERANCE`] = 0.2 px).
//! - [`Rasterizer`]: exact-area coverage by signed-area accumulation,
//!   non-zero winding; exact fractional rectangles for rules.
//! - [`render`]: texmath's draw list + a [`GlyphSource`] -> [`Coverage`]
//!   (ink-sized image with the reference point's pixel corner).
//! - [`FontStore`]: the glyph source of Type 1 fonts (TFM name -> PFB
//!   file via [`pfb_file`] -> bytes from a swappable loader).
//! - [`BoxGlyphs`]: a glyph source drawing TFM boxes (tests, placement).

mod box_glyphs;
mod coverage;
mod flatten;
mod font_store;
mod formula;
mod path;
mod pfb_names;

pub use box_glyphs::BoxGlyphs;
pub use coverage::Rasterizer;
pub use flatten::{DEFAULT_TOLERANCE, MAX_SEGMENTS, Polygon, cubic_segments, flatten};
pub use font_store::{FontStore, outline_path};
pub use formula::{Coverage, GlyphSource, TooLarge, render};
pub use path::{Path, PathOp, Point, Rect, Transform, cubic_point};
pub use pfb_names::pfb_file;
