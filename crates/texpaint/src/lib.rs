//! Formula painting for texmath: glyph outlines and rules of a typeset
//! formula into 8-bit coverage images (one per colour), in pure Rust.
//!
//! - [`Path`]: font-agnostic outlines (move / line / cubic, font units,
//!   y up) with an exact bounding box; [`Transform`] places them.
//! - [`flatten`]: cubics to polylines within a pixel tolerance
//!   (Wang's formula, [`DEFAULT_TOLERANCE`] = 0.05 px).
//! - [`Rasterizer`]: exact-area coverage by signed-area accumulation,
//!   non-zero winding; exact fractional rectangles for rules.
//! - [`render`]: texmath's draw list + a [`GlyphSource`] -> [`Painting`]:
//!   [`Layer`]s in paint order, one per colour run (dvips colour specials,
//!   [`color_op`]), each an ink-sized [`Coverage`] with the reference
//!   point's pixel corner; `None` colour = the host's text colour.
//! - [`FontStore`]: the glyph source of Type 1 fonts (TFM name -> PFB
//!   bytes from a swappable loader, e.g. `texbundle::pfb`).
//! - [`BoxGlyphs`]: a glyph source drawing TFM boxes (tests, placement).
//! - [`stroke`]: a path and a [`StrokeStyle`] (width, [`LineCap`],
//!   [`LineJoin`], miter limit, [`Dash`]) -> the outline of its stroke in
//!   the same space, PDF semantics, to fill with non-zero winding.
//! - [`render_picture`]: a TikZ/PGF picture (texmath's PGF instruction
//!   model) by the PDF imaging model into a premultiplied RGBA image
//!   ([`PictureImage`]): clipping, strokes, transparency, blend modes,
//!   groups, soft masks, shadings, patterns, glyphs.

mod box_glyphs;
mod color;
mod coverage;
mod dash;
mod flatten;
mod font_store;
mod formula;
mod path;
mod picture;
mod segment;
mod stroke;

pub use box_glyphs::BoxGlyphs;
pub use color::{ColorOp, Rgb, color_op};
pub use coverage::{FillRule, Rasterizer};
pub use dash::{Dash, MAX_DASHES};
pub use flatten::{DEFAULT_TOLERANCE, MAX_SEGMENTS, Polygon, cubic_segments, flatten};
pub use font_store::{FontStore, outline_path};
pub use formula::{Coverage, GlyphSource, Layer, Painting, TooLarge, render};
pub use path::{Path, PathOp, Point, Rect, Transform, cubic_point};
pub use picture::{PictureImage, render_picture};
pub use stroke::{LineCap, LineJoin, StrokeStyle, stroke};
