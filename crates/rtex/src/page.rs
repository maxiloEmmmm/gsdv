//! [45] The page builder (tex.web §980–§1028).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §980 `box_there`: `page_contents` when a box or rule has been contributed
pub const BOX_THERE: i32 = 2;
/// §980 `inserts_only`.
pub const INSERTS_ONLY: i32 = 1;
/// §981 `inserting`: an insertion class that has not yet overflowed
pub const INSERTING: i32 = 0;
/// §981 `page_ins_node_size`: number of words for a page insertion node
pub const PAGE_INS_NODE_SIZE: i32 = 4;
/// §981 `split_up`: an overflowed insertion class
pub const SPLIT_UP: i32 = 1;

impl Globals {
    /// §985 `print_totals` — `procedure print_totals;`
    pub fn print_totals(&mut self) {
        self.unported(985)
    }

    /// §987 `freeze_page_specs` — `procedure freeze_page_specs(s:small_number);`
    pub fn freeze_page_specs(&mut self, s: i32) {
        let _ = (s,);
        self.unported(987)
    }

    /// §992 `box_error` — `procedure box_error(n:eight_bits);`
    pub fn box_error(&mut self, n: i32) {
        let _ = (n,);
        self.unported(992)
    }

    /// §993 `ensure_vbox` — `procedure ensure_vbox(n:eight_bits);`
    pub fn ensure_vbox(&mut self, n: i32) {
        let _ = (n,);
        self.unported(993)
    }

    /// §994 `build_page` — `procedure build_page;`
    pub fn build_page(&mut self) {
        self.unported(994)
    }

    /// §1012 `fire_up` — `procedure fire_up(c:pointer);`
    pub fn fire_up(&mut self, c: i32) {
        let _ = (c,);
        self.unported(1012)
    }
}
