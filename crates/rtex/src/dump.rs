//! [50] Dumping and undumping the tables (tex.web §1299–§1329).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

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
