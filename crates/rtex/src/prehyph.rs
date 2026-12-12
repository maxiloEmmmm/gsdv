//! [40] Pre-hyphenation (tex.web §891–§899).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §895 `hyphenate` — `procedure hyphenate;`
    pub fn hyphenate(&mut self) {
        self.unported(895)
    }
}
