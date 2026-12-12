//! [9] Dynamic memory allocation (tex.web §115–§132).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §115 `null`: the null pointer
pub const NULL: i32 = MIN_HALFWORD;
/// §124 `empty_flag`: the `link` of an empty variable-size node
pub const EMPTY_FLAG: i32 = MAX_HALFWORD;

impl Globals {
    /// §120 `get_avail` — `function get_avail : pointer;`
    pub fn get_avail(&mut self) -> i32 {
        self.unported(120)
    }

    /// §123 `flush_list` — `procedure flush_list(p:pointer);`
    pub fn flush_list(&mut self, p: i32) {
        let _ = (p,);
        self.unported(123)
    }

    /// §125 `get_node` — `function get_node(s:integer):pointer;`
    pub fn get_node(&mut self, s: i32) -> i32 {
        let _ = (s,);
        self.unported(125)
    }

    /// §130 `free_node` — `procedure free_node(p:pointer; s:halfword);`
    pub fn free_node(&mut self, p: i32, s: i32) {
        let _ = (p, s);
        self.unported(130)
    }

    /// §131 `sort_avail` — `procedure sort_avail; {sorts the available variable-size nodes`
    pub fn sort_avail(&mut self) {
        self.unported(131)
    }
}

/// Declares a getter/setter pair for a parameterized WEB field macro over
/// `mem`, such as `@d link(#) == mem[#].hh.rh`. `$view` is the
/// `memory_word` view (`rh`, `lh`, `b0`, `b1`, `int`, `sc`) and `$off` the
/// word offset from the node pointer.
///
/// Example: `mem_field!(/// §118 link, link, set_link, rh, set_rh, 0);`
/// gives `self.link(p)` and `self.set_link(p, q)`.
#[macro_export]
macro_rules! mem_field {
    ($(#[$m:meta])* $get:ident, $set:ident, $view:ident, $setview:ident, $off:expr) => {
        $(#[$m])*
        #[inline]
        pub fn $get(&self, p: i32) -> i32 {
            self.mem[p + $off].$view()
        }
        $(#[$m])*
        #[inline]
        pub fn $set(&mut self, p: i32, v: i32) {
            self.mem[p + $off].$setview(v)
        }
    };
}

impl Globals {
    crate::mem_field!(
        /// §118 `link(#) == mem[#].hh.rh`: the `link` field of a memory word.
        link, set_link, rh, set_rh, 0
    );
    crate::mem_field!(
        /// §118 `info(#) == mem[#].hh.lh`: the `info` field of a memory word.
        info, set_info, lh, set_lh, 0
    );
    crate::mem_field!(
        /// §124 `node_size == info`: the size field in empty variable-size nodes.
        node_size, set_node_size, lh, set_lh, 0
    );
    crate::mem_field!(
        /// §124 `llink(#) == info(#+1)`: left link in doubly-linked list of empty nodes.
        llink, set_llink, lh, set_lh, 1
    );
    crate::mem_field!(
        /// §124 `rlink(#) == link(#+1)`: right link in doubly-linked list of empty nodes.
        rlink, set_rlink, rh, set_rh, 1
    );

    /// §124 `is_empty(#) == (link(#)=empty_flag)`: tests for empty node.
    /// Example: a node freed by `free_node` -> `true`.
    #[inline]
    pub fn is_empty(&self, p: i32) -> bool {
        self.link(p) == EMPTY_FLAG
    }

    /// §121 `free_avail(#)`: single-word node liberation.
    /// Example: `free_avail(p)` pushes `p` on the `avail` stack.
    #[inline]
    pub fn free_avail(&mut self, p: i32) {
        self.set_link(p, self.avail);
        self.avail = p;
        self.dyn_used -= 1;
    }

    /// §122 `fast_get_avail(#)`: like `get_avail`, inlined in tex.web to
    /// save the procedure call. Example: `p = fast_get_avail()`.
    #[inline]
    pub fn fast_get_avail(&mut self) -> i32 {
        let p = self.avail;
        if p == NULL {
            self.get_avail()
        } else {
            self.avail = self.link(p);
            self.set_link(p, NULL);
            self.dyn_used += 1;
            p
        }
    }
}
