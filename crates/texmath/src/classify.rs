//! Turning TeX's errors for one formula into a [`MathError`]: is the
//! input unfinished (a stream that has not been written to its end yet),
//! or wrong?
//!
//! The formula is a file of its own (`\input`), followed in the
//! placement line by a fence (`\texmathfence`, an `\outer` macro) and the
//! placement's closing tokens (`$}`, `\]}`, `}`), then `\texmathclose`,
//! which closes every group still open. The first error decides:
//!
//! 1. Reported while TeX was still reading the formula's file, before its
//!    last non-blank character: [`MathError::Error`] — no continuation can
//!    undo it.
//! 2. Reported while reading the formula's file, at its last non-blank
//!    character (the offending token is the formula's last):
//!    `Undefined control sequence` when the source ends inside a control
//!    word that can still grow into a defined one ([`OPEN_CONTROL_WORD`])
//!    is [`MathError::Incomplete`]; anything else (an extra `}`, `\end`
//!    of the wrong environment, a misplaced `&`, …) is an Error.
//! 3. Reported after the formula's file had ended (TeX was reading the
//!    fence, the closing tokens or `\texmathclose`): the formula left
//!    something open. Incomplete when the message says so ([`INCOMPLETE`]:
//!    runaway arguments, `Missing … inserted`, an environment ended by the
//!    placement, …), otherwise Error.
//! 4. Reported before the formula's file was opened: Error at offset 0.
//!
//! Without errors, the formula is Incomplete when `\texmathclose` had to
//! close a group (an environment or brace group the placement's own
//! closers did not reach) or when the source ends with a lone `\`.

use std::fmt;

use rtex::host::{ErrorRecord, LineSource};

use crate::placement::{FORMULA_FILE, FORMULA_NAME};
use crate::source::Source;

/// An error with where it happened.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Diagnostic {
    /// TeX's message without `! ` and the final `.`, e.g.
    /// `Undefined control sequence`.
    pub message: String,
    /// TeX's or LaTeX's help lines.
    pub help: Vec<String>,
    /// Character offset in the formula's source where TeX had read up to
    /// when it found the error (just after the offending token); the
    /// source's length when the formula had been read completely.
    pub position: usize,
}

/// Why a formula did not typeset.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MathError {
    /// The input ends in the middle of something (a group, environment,
    /// argument, `\left`, control word): more input may complete it.
    Incomplete(Diagnostic),
    /// The formula is wrong: the error lies before the end of the input,
    /// or no continuation can repair it.
    Error(Diagnostic),
    /// TeX stopped (Emergency stop, capacity exceeded, 100 errors) or the
    /// formula left the document's state broken; the engine has been
    /// restored from its snapshot, so definitions made since are gone.
    Fatal(Diagnostic),
}

impl MathError {
    /// The diagnostic of any kind. Example: `Error(d).diagnostic() -> &d`.
    pub fn diagnostic(&self) -> &Diagnostic {
        match self {
            MathError::Incomplete(d) | MathError::Error(d) | MathError::Fatal(d) => d,
        }
    }
}

impl fmt::Display for MathError {
    /// `kind: message (at offset)`. Example: `error: Undefined control sequence (at 3)`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            MathError::Incomplete(_) => "incomplete",
            MathError::Error(_) => "error",
            MathError::Fatal(_) => "fatal",
        };
        let d = self.diagnostic();
        write!(f, "{kind}: {} (at {})", d.message, d.position)
    }
}

impl std::error::Error for MathError {}

/// A message family that, reported after the formula's file ended, means
/// the formula is unfinished, with the reason.
pub struct IncompleteRule {
    /// The message starts with this.
    pub prefix: &'static str,
    /// …and contains this (empty: anything).
    pub contains: &'static str,
    /// Why the error means "not finished yet".
    pub reason: &'static str,
}

/// The error messages that mean "unfinished" when TeX reports them after
/// the formula's file has ended.
pub const INCOMPLETE: &[IncompleteRule] = &[
    IncompleteRule {
        prefix: "File ended while scanning",
        contains: "",
        reason: "an argument, definition, preamble or text ran into the end of the input (tex.web §338-§339)",
    },
    IncompleteRule {
        prefix: "Forbidden control sequence found while scanning",
        contains: "",
        reason: "a macro at the end of the input wanted an argument and met the fence (§336, §339)",
    },
    IncompleteRule {
        prefix: "Incomplete \\if",
        contains: "",
        reason: "a conditional was still being skipped at the end of the input (§336)",
    },
    IncompleteRule {
        prefix: "Missing ",
        contains: "",
        reason: "TeX had to supply something required that had not come yet: a closing brace, $, \\right., \\endcsname, a number, a delimiter, ... (§1064-§1069, §1132, §1166, §1192, §373, §415)",
    },
    IncompleteRule {
        prefix: "Illegal unit of measure",
        contains: "",
        reason: "a dimension's unit had not come yet (§459)",
    },
    IncompleteRule {
        prefix: "Extra }, or forgotten ",
        contains: "",
        reason: "the placement's closing brace met a group the formula had not closed (§1069)",
    },
    IncompleteRule {
        prefix: "Argument of ",
        contains: "has an extra }",
        reason: "the placement's closing brace came while an argument was still being read (§395)",
    },
    IncompleteRule {
        prefix: "Paragraph ended before ",
        contains: "",
        reason: "an argument was still being read at the end of the input (§396)",
    },
    IncompleteRule {
        prefix: "Display math should end with $$",
        contains: "",
        reason: "the display ended while the formula had math still open (§1197)",
    },
    IncompleteRule {
        prefix: "LaTeX Error: \\begin{",
        contains: "ended by \\end{",
        reason: "an environment was still open when the placement ended the display (latex.ltx \\@checkend)",
    },
];

/// The reason an `Undefined control sequence` at the very end is unfinished.
pub const OPEN_CONTROL_WORD: &str = "the source ends inside a control word that can still grow into a defined command (\\mat before \\mathbf)";

/// The reason a group left for `\texmathclose` makes a formula unfinished.
pub const OPEN_GROUP: &str = "a group or environment was still open at the end of the input";

/// The reason a source that ends with a lone `\` is unfinished.
pub const LONE_ESCAPE: &str = "the source ends with an escape character that starts nothing yet";

/// Where an error was reported, relative to the formula's file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    /// While reading the file, at this byte offset, before its last
    /// non-blank character.
    Inside(usize),
    /// While reading the file, at its last non-blank character (byte offset).
    AtEnd(usize),
    /// After the file had ended.
    After,
    /// Before the file was opened.
    Before,
}

/// What happened to one formula, besides its error records.
pub(crate) struct Run<'a> {
    /// The formula's source.
    pub(crate) src: &'a Source<'a>,
    /// Offset in the placement line after the formula's file name.
    pub(crate) input_end: usize,
    /// `\texmathclose` closed at least one group.
    pub(crate) groups_left: bool,
}

/// Classifies the errors of one formula; `None` when it typeset cleanly.
/// `can_grow(name)` says whether a defined control sequence's name
/// starts with `name` and is longer.
/// Example: errors `[Undefined control sequence]` at the end of `"\fra"`
/// with `can_grow("fra")` -> `Some(Incomplete(..))`.
pub(crate) fn classify(
    records: &[ErrorRecord],
    run: &Run,
    can_grow: &mut dyn FnMut(&str) -> bool,
) -> Option<MathError> {
    let src = run.src;
    let Some(first) = records.first() else {
        let reason = if run.groups_left {
            OPEN_GROUP
        } else if src.ends_with_lone_escape() {
            LONE_ESCAPE
        } else {
            return None;
        };
        return Some(MathError::Incomplete(Diagnostic {
            message: reason.to_string(),
            help: Vec::new(),
            position: src.char_offset(src.len()),
        }));
    };
    let place = locate(first, src, run.input_end);
    let offset = match place {
        Place::Inside(o) | Place::AtEnd(o) => o,
        Place::After => src.len(),
        Place::Before => 0,
    };
    let diag = Diagnostic {
        message: first.message.clone(),
        help: first.help.clone(),
        position: src.char_offset(offset),
    };
    let incomplete = match place {
        Place::Inside(_) | Place::Before => false,
        Place::AtEnd(_) => {
            first.message.starts_with("Undefined control sequence")
                && src.trailing_control_word().is_some_and(&mut *can_grow)
        }
        Place::After => incomplete_reason(&first.message).is_some(),
    };
    Some(if incomplete {
        MathError::Incomplete(diag)
    } else {
        MathError::Error(diag)
    })
}

/// Where error `r` happened relative to the formula's file. Without the
/// file on the input stack it has been read completely — or, if the
/// terminal had not yet reached the file name, not opened at all.
/// Example: `"a}b"`, error at line 1 column 2 -> `Inside(2)`.
fn locate(r: &ErrorRecord, src: &Source, input_end: usize) -> Place {
    // §537 names the level `texmathsrc.tex`, or `texmathsrc` when it gave
    // the full name's string back to the pool
    let formula = r.levels.iter().rev().find(
        |l| matches!(&l.source, LineSource::File(n) if n == FORMULA_FILE || n == FORMULA_NAME),
    );
    if let Some(l) = formula {
        let offset = src.byte_offset(l.line, l.column);
        return if src.is_at_end(offset) {
            Place::AtEnd(offset)
        } else {
            Place::Inside(offset)
        };
    }
    let terminal = r.levels.first().map_or(0, |l| l.column.max(0) as usize);
    if terminal < input_end {
        Place::Before
    } else {
        Place::After
    }
}

/// The character offset of error `r` in the formula (its length when the
/// formula had been read completely, 0 before it was opened).
/// Example: an error after the file ended in `"ab"` -> `2`.
pub(crate) fn position(r: &ErrorRecord, src: &Source, input_end: usize) -> usize {
    match locate(r, src, input_end) {
        Place::Inside(o) | Place::AtEnd(o) => src.char_offset(o),
        Place::After => src.char_offset(src.len()),
        Place::Before => 0,
    }
}

/// The reason `message`, reported after the formula's file ended, means
/// "unfinished", if it does. Example: `"Missing } inserted"` -> `Some(..)`.
pub fn incomplete_reason(message: &str) -> Option<&'static str> {
    INCOMPLETE
        .iter()
        .find(|r| message.starts_with(r.prefix) && message.contains(r.contains))
        .map(|r| r.reason)
}
