//! PGF/TikZ pictures as drawing instructions: the gsdv PGF system
//! driver (`pgfsys-gsdv.def`, which [`crate::TIKZ_PREAMBLE`] loads) and
//! the parser of its specials into a typed instruction list.
//!
//! ```ignore
//! let b = engine.typeset(r"\tikz \draw (0,0) -- (1,1);", Mode::Text)?;
//! let ops = texmath::pgf::parse(&b.draw_list(), &b.specials);
//! // [Picture { x, y, ops: [Save, StrokeColor(Gray(0.0)), …, MoveTo, LineTo, Stroke, …] }]
//! ```
//!
//! The special syntax and the semantics of each instruction are in the
//! crate README, "PGF driver".

mod assemble;
mod content;
mod model;
mod pdfobj;
mod special;

pub use assemble::parse;
pub use content::parse_ops;
pub use model::{
    Color, ColorSpace, ExtGState, FillRule, Function, Matrix, Op, Pattern, SP_PER_BP, Shading,
    unsupported,
};
pub use pdfobj::{Object, Token, object, tokens};
pub use special::PREFIX;

/// File name of the driver, as `\pgfsysdriver` names it.
pub const DRIVER_FILE: &str = "pgfsys-gsdv.def";

/// The driver's source (`crates/texmath/tex/pgfsys-gsdv.def`); every
/// snapshot can read it under [`DRIVER_FILE`].
pub const DRIVER: &str = include_str!("../../tex/pgfsys-gsdv.def");
