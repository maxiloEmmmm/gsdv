//! [53a] e-TeX pseudo files: `\scantokens` and `\readline`
//! (etex.web §1482–§1496).
//!
//! `Cases for input` (§1484) is spliced into `expand` §378,
//! `Handle \readline and goto done` (§1496) into `read_toks` §483.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §1488 `pseudo_start`: `\scantokens`: scans a general text, turns
    /// it into a pseudo file and starts reading it like `\input`.
    /// Example: `\scantokens{a}` reads the line `a ` from a pseudo file.
    pub fn pseudo_start(&mut self) {
        self.unported(1488)
    }

    /// §1491 `pseudo_input`: inputs the next line of the current pseudo
    /// file into `buffer[first..last)`, or returns `false` at its end.
    /// Example: pseudo file `a\nb` -> `a`, `b`, then `false`.
    pub fn pseudo_input(&mut self) -> bool {
        self.unported(1491)
    }

    /// §1492 `pseudo_close`: closes the top level pseudo file.
    /// Example: after `\scantokens{x}` ends -> `pseudo_files` popped.
    pub fn pseudo_close(&mut self) {
        self.unported(1492)
    }
}
