//! [33] Packaging (tex.web §644–§679).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §644 `additional`: a box dimension is increased from the natural one
pub const ADDITIONAL: i32 = 1;
/// §644 `exactly`: a box dimension is pre-specified
pub const EXACTLY: i32 = 0;

impl Globals {
    /// §645 `scan_spec` — `procedure scan_spec(c:group_code;three_codes:boolean);`
    pub fn scan_spec(&mut self, c: i32, three_codes: bool) {
        let _ = (c, three_codes);
        self.unported(645)
    }

    /// §649 `hpack` — `function hpack(p:pointer;w:scaled;m:small_number):pointer;`
    pub fn hpack(&mut self, p: i32, w: i32, m: i32) -> i32 {
        let _ = (p, w, m);
        self.unported(649)
    }

    /// §668 `vpackage` — `function vpackage(p:pointer;h:scaled;m:small_number;l:scaled):pointer;`
    pub fn vpackage(&mut self, p: i32, h: i32, m: i32, l: i32) -> i32 {
        let _ = (p, h, m, l);
        self.unported(668)
    }

    /// §679 `append_to_vlist` — `procedure append_to_vlist(b:pointer);`
    pub fn append_to_vlist(&mut self, b: i32) {
        let _ = (b,);
        self.unported(679)
    }
}
