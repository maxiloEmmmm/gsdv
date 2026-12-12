//! [50] Dumping and undumping the tables (tex.web §1299–§1329).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §1302 `store_fmt_file` — `procedure store_fmt_file;`
    pub fn store_fmt_file(&mut self) {
        self.unported(1302)
    }

    /// §1303 `load_fmt_file` — `function load_fmt_file:boolean;`
    pub fn load_fmt_file(&mut self) -> bool {
        self.unported(1303)
    }
}
