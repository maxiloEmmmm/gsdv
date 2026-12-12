//! [40] Pre-hyphenation (tex.web §891–§899).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

impl Globals {
    /// §895 `hyphenate` — `procedure hyphenate;`
    pub fn hyphenate(&mut self) {
        self.unported(895)
    }
}
