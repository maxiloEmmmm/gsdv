//! [41] Post-hyphenation (tex.web §900–§918).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §906 `reconstitute` — `function reconstitute(j,n:small_number;bchar,hchar:halfword):small_number;`
    pub fn reconstitute(&mut self, j: i32, n: i32, bchar: i32, hchar: i32) -> i32 {
        let _ = (j, n, bchar, hchar);
        self.unported(906)
    }
}
