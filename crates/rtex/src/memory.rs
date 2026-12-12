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
    /// §120 `get_avail`: single-word node allocation.
    /// Example: fresh memory -> `mem_end+1`… or `hi_mem_min-1`, `link=null`.
    pub fn get_avail(&mut self) -> i32 {
        let mut p = self.avail; // get top location in the avail stack
        if p != NULL {
            self.avail = self.link(self.avail); // and pop it off
        } else if self.mem_end < MEM_MAX {
            // or go into virgin territory
            self.mem_end += 1;
            p = self.mem_end;
        } else {
            self.hi_mem_min -= 1;
            p = self.hi_mem_min;
            if self.hi_mem_min <= self.lo_mem_max {
                self.runaway(); // if memory is exhausted, display possible runaway text
                self.overflow("main memory size", MEM_MAX + 1 - MEM_MIN);
                // quit; all one-word nodes are busy
            }
        }
        self.set_link(p, NULL); // provide an oft-desired initialization of the new node
        self.dyn_used += 1; // maintain statistics
        p
    }

    /// §123 `flush_list`: makes list of single-word nodes available.
    /// Example: a token list `p` -> all its nodes back on `avail`.
    pub fn flush_list(&mut self, p: i32) {
        if p != NULL {
            let mut r = p;
            let mut q;
            loop {
                q = r;
                r = self.link(r);
                self.dyn_used -= 1;
                if r == NULL {
                    break;
                }
            }
            // now q is the last node on the list
            self.set_link(q, self.avail);
            self.avail = p;
        }
    }

    /// §125 `get_node`: variable-size node allocation of `s` words.
    /// Example: `get_node(box_node_size)` -> a 7-word node, `link=null`.
    pub fn get_node(&mut self, s: i32) -> i32 {
        'restart: loop {
            let mut p = self.rover; // start at some free node in the ring
            loop {
                // §127 Try to allocate within node p and its physical successors
                let mut q = p + self.node_size(p); // find the physical successor
                while self.is_empty(q) {
                    // merge node p with node q
                    let t = self.rlink(q);
                    if q == self.rover {
                        self.rover = t;
                    }
                    self.set_llink(t, self.llink(q));
                    self.set_rlink(self.llink(q), t);
                    q += self.node_size(q);
                }
                let r = q - s;
                if r > p + 1 {
                    // §128 Allocate from the top of node p and goto found
                    self.set_node_size(p, r - p); // store the remaining size
                    self.rover = p; // start searching here next time
                    return self.get_node_found(r, s);
                }
                if r == p && self.rlink(p) != p {
                    // §129 Allocate entire node p and goto found
                    self.rover = self.rlink(p);
                    let t = self.llink(p);
                    self.set_llink(self.rover, t);
                    self.set_rlink(t, self.rover);
                    return self.get_node_found(r, s);
                }
                self.set_node_size(p, q - p); // reset the size in case it grew
                p = self.rlink(p); // move to the next node in the ring
                if p == self.rover {
                    break; // repeat until the whole list has been traversed
                }
            }
            if s == 0o10000000000 {
                return MAX_HALFWORD;
            }
            if self.lo_mem_max + 2 < self.hi_mem_min
                && self.lo_mem_max + 2 <= MEM_BOT + MAX_HALFWORD
            {
                // §126 Grow more variable-size memory and goto restart
                let mut t = if self.hi_mem_min - self.lo_mem_max >= 1998 {
                    self.lo_mem_max + 1000
                } else {
                    self.lo_mem_max + 1 + (self.hi_mem_min - self.lo_mem_max) / 2
                    // lo_mem_max+2<=t<hi_mem_min
                };
                let p = self.llink(self.rover);
                let q = self.lo_mem_max;
                self.set_rlink(p, q);
                self.set_llink(self.rover, q);
                if t > MEM_BOT + MAX_HALFWORD {
                    t = MEM_BOT + MAX_HALFWORD;
                }
                self.set_rlink(q, self.rover);
                self.set_llink(q, p);
                self.set_link(q, EMPTY_FLAG);
                self.set_node_size(q, t - self.lo_mem_max);
                self.lo_mem_max = t;
                self.set_link(self.lo_mem_max, NULL);
                self.set_info(self.lo_mem_max, NULL);
                self.rover = q;
                continue 'restart;
            }
            self.overflow("main memory size", MEM_MAX + 1 - MEM_MIN);
            // sorry, nothing satisfactory is left
        }
    }

    /// §130 `free_node`: variable-size node liberation.
    /// Example: `free_node(p, small_node_size)` puts `p` into the ring.
    pub fn free_node(&mut self, p: i32, s: i32) {
        self.set_node_size(p, s);
        self.set_link(p, EMPTY_FLAG);
        let q = self.llink(self.rover);
        self.set_llink(p, q);
        self.set_rlink(p, self.rover); // set both links
        self.set_llink(self.rover, p);
        self.set_rlink(q, p); // insert p into the ring
        self.var_used -= s; // maintain statistics
    }

    /// §131 `sort_avail`: sorts the available variable-size nodes by
    /// location (INITEX, before dumping).
    /// Example: ring `[500, 100]` -> `[100, 500]`.
    pub fn sort_avail(&mut self) {
        let _ = self.get_node(0o10000000000); // merge adjacent free areas
        let mut p = self.rlink(self.rover);
        self.set_rlink(self.rover, MAX_HALFWORD);
        let old_rover = self.rover;
        while p != old_rover {
            // §132 Sort p into the list starting at rover and advance p to rlink(p)
            if p < self.rover {
                let q = p;
                p = self.rlink(q);
                self.set_rlink(q, self.rover);
                self.rover = q;
            } else {
                let mut q = self.rover;
                while self.rlink(q) < p {
                    q = self.rlink(q);
                }
                let r = self.rlink(p);
                self.set_rlink(p, self.rlink(q));
                self.set_rlink(q, p);
                p = r;
            }
        }
        p = self.rover;
        while self.rlink(p) != MAX_HALFWORD {
            self.set_llink(self.rlink(p), p);
            p = self.rlink(p);
        }
        self.set_rlink(p, self.rover);
        self.set_llink(self.rover, p);
    }

    /// §125 `found:` of `get_node`: node `r` of size `s` is now nonempty.
    fn get_node_found(&mut self, r: i32, s: i32) -> i32 {
        self.set_link(r, NULL); // this node is now nonempty
        self.var_used += s; // maintain usage statistics
        r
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
