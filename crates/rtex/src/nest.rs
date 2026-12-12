//! [16] The semantic nest (tex.web §211–§219).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §211 `hmode`: horizontal mode
pub const HMODE: i32 = VMODE + MAX_COMMAND + 1;
/// §211 `mmode`: math mode
pub const MMODE: i32 = HMODE + MAX_COMMAND + 1;
/// §211 `vmode`: vertical mode
pub const VMODE: i32 = 1;
/// §212 `ignore_depth`: `prev_depth` value that is ignored
pub const IGNORE_DEPTH: i32 = -65536000;

impl Globals {
    /// §211 `print_mode` — `procedure print_mode(m:integer);`
    pub fn print_mode(&mut self, m: i32) {
        let _ = (m,);
        self.unported(211)
    }

    /// §216 `push_nest` — `procedure push_nest;`
    pub fn push_nest(&mut self) {
        self.unported(216)
    }

    /// §217 `pop_nest` — `procedure pop_nest;`
    pub fn pop_nest(&mut self) {
        self.unported(217)
    }

    /// §218 `show_activities` — `procedure show_activities;`
    pub fn show_activities(&mut self) {
        self.unported(218)
    }
}

impl Globals {
    /// §214 `tail_append(#)==begin link(tail):=#; tail:=link(tail); end`.
    /// Example: `tail_append(new_penalty(0))` grows the current list.
    #[inline]
    pub fn tail_append(&mut self, p: i32) {
        let t = self.cur_list.tail_field;
        self.set_link(t, p);
        self.cur_list.tail_field = self.link(t);
    }
}
