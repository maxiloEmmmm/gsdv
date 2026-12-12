//! [42] Hyphenation (tex.web §919–§941).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §934 `new_hyph_exceptions` — `procedure new_hyph_exceptions;`
    pub fn new_hyph_exceptions(&mut self) {
        self.unported(934)
    }
}
