//! [44] Breaking vertical lists into pages (tex.web §967–§979).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §974 `deplorable`: more than `inf_bad`, but less than `awful_bad`
pub const DEPLORABLE: i32 = 100000;

impl Globals {
    /// §968 `prune_page_top` — `function prune_page_top(p:pointer):pointer;`
    pub fn prune_page_top(&mut self, p: i32) -> i32 {
        let _ = (p,);
        self.unported(968)
    }

    /// §970 `vert_break` — `function vert_break(p:pointer; h,d:scaled):pointer;`
    pub fn vert_break(&mut self, p: i32, h: i32, d: i32) -> i32 {
        let _ = (p, h, d);
        self.unported(970)
    }

    /// §977 `vsplit` — `function vsplit(n:eight_bits; h:scaled):pointer;`
    pub fn vsplit(&mut self, n: i32, h: i32) -> i32 {
        let _ = (n, h);
        self.unported(977)
    }
}
