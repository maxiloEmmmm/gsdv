//! The one error type of the crate.

use std::fmt;

/// Why a font program or one of its charstrings could not be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Broken PFB segment framing (Adobe TN #5040 §3.3).
    Pfb(&'static str),
    /// The font program text (clear or eexec part) lacks an expected token.
    Syntax(&'static str),
    /// A charstring breaks the Type 1 BuildChar rules (black book ch. 6, 8).
    Charstring(&'static str),
    /// The font has no CharStrings entry of that name.
    NoGlyph,
}

impl fmt::Display for Error {
    /// Formats the error for people.
    /// Example: `Error::Syntax("no CharStrings")` -> `font syntax: no CharStrings`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Pfb(m) => write!(f, "pfb: {m}"),
            Error::Syntax(m) => write!(f, "font syntax: {m}"),
            Error::Charstring(m) => write!(f, "charstring: {m}"),
            Error::NoGlyph => write!(f, "no such glyph"),
        }
    }
}

impl std::error::Error for Error {}
