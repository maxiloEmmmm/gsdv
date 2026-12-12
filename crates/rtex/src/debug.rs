//! [52] Debugging (tex.web §1338–§1339).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §1338 `debug_help` — `procedure debug_help;`
    pub fn debug_help(&mut self) {
        self.unported(1338)
    }
}
