//! [18] The hash table (tex.web §256–§267).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §259 `id_lookup` — `function id_lookup(j,l:integer):pointer;`
    pub fn id_lookup(&mut self, j: i32, l: i32) -> i32 {
        let _ = (j, l);
        self.unported(259)
    }

    /// §262 `print_cs` — `procedure print_cs(p:integer);`
    pub fn print_cs(&mut self, p: i32) {
        let _ = (p,);
        self.unported(262)
    }

    /// §263 `sprint_cs` — `procedure sprint_cs(p:pointer);`
    pub fn sprint_cs(&mut self, p: i32) {
        let _ = (p,);
        self.unported(263)
    }

    /// §264 `primitive` — `procedure primitive(s:str_number;c:quarterword;o:halfword);`
    pub fn primitive(&mut self, s: &'static str, c: i32, o: i32) {
        let _ = (s, c, o);
        self.unported(264)
    }
}

impl Globals {
    /// §256 `next(#) == hash[#].lh`: link for coalesced lists.
    #[inline]
    pub fn next(&self, p: i32) -> i32 {
        self.hash[p].lh()
    }
    /// §256 set `next(#)`.
    #[inline]
    pub fn set_next(&mut self, p: i32, v: i32) {
        self.hash[p].set_lh(v)
    }
    /// §256 `text(#) == hash[#].rh`: string number for control sequence name.
    #[inline]
    pub fn text(&self, p: i32) -> i32 {
        self.hash[p].rh()
    }
    /// §256 set `text(#)`.
    #[inline]
    pub fn set_text(&mut self, p: i32, v: i32) {
        self.hash[p].set_rh(v)
    }
    /// §256 `font_id_text(#) == text(font_id_base+#)`: a frozen font identifier's name.
    #[inline]
    pub fn font_id_text(&self, f: i32) -> i32 {
        self.text(FONT_ID_BASE + f)
    }
    /// §256 set `font_id_text(#)`.
    #[inline]
    pub fn set_font_id_text(&mut self, f: i32, v: i32) {
        self.set_text(FONT_ID_BASE + f, v)
    }
}
