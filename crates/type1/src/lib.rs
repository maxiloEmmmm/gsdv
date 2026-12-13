//! type1: Adobe Type 1 fonts (PFB or PFA) to glyph outlines, following
//! "Adobe Type 1 Font Format" (Adobe, 1990; the "black book") and
//! Technical Note #5015 "Type 1 Font Format Supplement". No dependencies.
//!
//! | Module | Spec |
//! |---|---|
//! | `pfb` | TN #5040 §3.3 PFB segments |
//! | `eexec` | ch. 7 encryption (eexec 55665, charstrings 4330, lenIV) |
//! | `token` | PLRM §3.2 syntax, black book §2.4 `RD` binary data |
//! | `font` | ch. 2 font program, ch. 5 Private dictionary (lenIV, Subrs), CharStrings |
//! | `charstring` | ch. 6 and ch. 8: the Type 1 BuildChar interpreter, flex, hint replacement, seac |
//! | `outline` | the resulting contours, advance and exact bounding box |
//! | `standard_encoding` | PLRM Appendix E StandardEncoding |
//!
//! ```no_run
//! let font = type1::Font::parse(&std::fs::read("cmr10.pfb").unwrap()).unwrap();
//! let glyph = font.glyph_by_code(b'(').unwrap();
//! println!("{} {:?}", glyph.advance, glyph.outline.bbox());
//! ```

pub mod charstring;
pub mod eexec;
pub mod error;
pub mod font;
pub mod outline;
pub mod pfb;
pub mod standard_encoding;
pub mod token;

pub use error::Error;
pub use font::Font;
pub use outline::{BBox, Contour, Glyph, Outline, Point, Segment};
