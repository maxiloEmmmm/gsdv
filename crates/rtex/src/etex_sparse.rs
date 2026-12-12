//! [53a] e-TeX sparse arrays: registers 256..32767 and mark classes
//! (etex.web §1544–§1576).
//!
//! The first 256 registers of each kind stay in `eqtb`; the others are
//! nodes of seven trees rooted at `sa_root`. Procedures that tex.web
//! modules call for them (`scan_register_num` §1546 is spliced into the
//! scanning routines, scan.rs) and the `sa_define`/`sa_word_define`
//! macros are expanded where they are used.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1550 `box_val==4`: the additional box registers.
pub const BOX_VAL: i32 = 4;
/// §1550 `mark_val=6`: the additional mark classes.
pub const MARK_VAL: i32 = 6;
/// §1550 `dimen_val_limit=@"20`: `2^4*(dimen_val+1)`.
pub const DIMEN_VAL_LIMIT: i32 = 0x20;
/// §1550 `mu_val_limit=@"40`: `2^4*(mu_val+1)`.
pub const MU_VAL_LIMIT: i32 = 0x40;
/// §1550 `box_val_limit=@"50`: `2^4*(box_val+1)`.
pub const BOX_VAL_LIMIT: i32 = 0x50;
/// §1550 `tok_val_limit=@"60`: `2^4*(tok_val+1)`.
pub const TOK_VAL_LIMIT: i32 = 0x60;
/// §1550 `index_node_size=9`: size of an index node.
pub const INDEX_NODE_SIZE: i32 = 9;
/// §1555 `pointer_node_size=2`: size of an element with a pointer value.
pub const POINTER_NODE_SIZE: i32 = 2;
/// §1555 `word_node_size=3`: size of an element with a word value.
pub const WORD_NODE_SIZE: i32 = 3;
/// §1555 `mark_class_node_size=4`: size of an element for a mark class.
pub const MARK_CLASS_NODE_SIZE: i32 = 4;
/// §1560 `vsplit_init==0`: action code for `vsplit` initialization.
pub const VSPLIT_INIT: i32 = 0;
/// §1560 `fire_up_init==1`: action code for `fire_up` initialization.
pub const FIRE_UP_INIT: i32 = 1;
/// §1560 `fire_up_done==2`: action code for `fire_up` completion.
pub const FIRE_UP_DONE: i32 = 2;
/// §1560 `destroy_marks==3`: action code for `final_cleanup`.
pub const DESTROY_MARKS: i32 = 3;

impl Globals {
    crate::mem_field!(
        /// §1550 `sa_index==type`: a four-bit address or a type or both.
        sa_index, set_sa_index, b0, set_b0, 0
    );
    crate::mem_field!(
        /// §1550 `sa_used==subtype`: count of non-null pointers.
        sa_used, set_sa_used, b1, set_b1, 0
    );
    crate::mem_field!(
        /// §1555 `sa_lev==sa_used`: grouping level for the current value.
        sa_lev, set_sa_lev, b1, set_b1, 0
    );
    crate::mem_field!(
        /// §1555 `sa_ref(#)==info(#+1)`: reference count of a sparse array
        /// element.
        sa_ref, set_sa_ref, lh, set_lh, 1
    );
    crate::mem_field!(
        /// §1555 `sa_ptr(#)==link(#+1)`: a pointer value.
        sa_ptr, set_sa_ptr, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §1555 `sa_num==sa_ptr`: the register number.
        sa_num, set_sa_num, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §1555 `sa_int(#)==mem[#+2].int`: an integer.
        sa_int, set_sa_int, int, set_int, 2
    );
    crate::mem_field!(
        /// §1555 `sa_dim(#)==mem[#+2].sc`: a dimension.
        sa_dim, set_sa_dim, sc, set_sc, 2
    );
    crate::mem_field!(
        /// §1560 `sa_top_mark(#)==info(#+1)`: `\topmarks n`.
        sa_top_mark, set_sa_top_mark, lh, set_lh, 1
    );
    crate::mem_field!(
        /// §1560 `sa_first_mark(#)==link(#+1)`: `\firstmarks n`.
        sa_first_mark, set_sa_first_mark, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §1560 `sa_bot_mark(#)==info(#+2)`: `\botmarks n`.
        sa_bot_mark, set_sa_bot_mark, lh, set_lh, 2
    );
    crate::mem_field!(
        /// §1560 `sa_split_first_mark(#)==link(#+2)`: `\splitfirstmarks n`.
        sa_split_first_mark, set_sa_split_first_mark, rh, set_rh, 2
    );
    crate::mem_field!(
        /// §1560 `sa_split_bot_mark(#)==info(#+3)`: `\splitbotmarks n`.
        sa_split_bot_mark, set_sa_split_bot_mark, lh, set_lh, 3
    );
    crate::mem_field!(
        /// §1572 `sa_loc==sa_ref`: location of saved item.
        sa_loc, set_sa_loc, lh, set_lh, 1
    );

    /// §1555 `sa_type(#)==(sa_index(#) div 16)`: type part of combined
    /// type/index. Example: an element of `\count300` -> `int_val`.
    #[inline]
    pub fn sa_type(&self, p: i32) -> i32 {
        self.sa_index(p) / 16
    }

    /// §1556 `add_sa_ref(#)==incr(sa_ref(#))`: increase reference count.
    /// Example: `\countdef\c=300` adds a reference to the element.
    #[inline]
    pub fn add_sa_ref(&mut self, p: i32) {
        self.set_sa_ref(p, self.sa_ref(p) + 1);
    }

    /// §1551 `sa_mark==sa_root[mark_val]`: root for mark classes.
    #[inline]
    pub fn sa_mark(&self) -> i32 {
        self.sa_root[MARK_VAL as usize]
    }

    /// §1551 set `sa_mark`.
    #[inline]
    pub fn set_sa_mark(&mut self, v: i32) {
        self.sa_root[MARK_VAL as usize] = v;
    }

    /// §1547 `Initialize variables for \eTeX\ compatibility mode`:
    /// registers 0..255 only.
    /// Example: compatibility mode `\count256` -> `Bad register code`.
    pub fn init_etex_compat_vars(&mut self) {
        self.max_reg_num = 255;
        self.max_reg_help_line = "A register number must be between 0 and 255.";
    }

    /// §1548 `Initialize variables for \eTeX\ extended mode`: registers
    /// 0..32767.
    /// Example: extended mode `\count32767=1` is legal.
    pub fn init_etex_extended_vars(&mut self) {
        self.max_reg_num = 32767;
        self.max_reg_help_line = "A register number must be between 0 and 32767.";
    }

    /// §1555 `fetch_box(#)`: fetches `box(cur_val)` from `eqtb` or from
    /// the sparse array.
    /// Example: `cur_val=0` -> `box(0)`; `cur_val=300` -> `sa_ptr` or null.
    pub fn fetch_box(&mut self) -> i32 {
        if self.cur_val < 256 {
            self.box_(self.cur_val)
        } else {
            self.find_sa_element(BOX_VAL, self.cur_val, false);
            if self.cur_ptr == NULL {
                NULL
            } else {
                self.sa_ptr(self.cur_ptr)
            }
        }
    }

    /// §1556 `change_box(#)`: changes `box(cur_val)`, the `eq_level` stays
    /// the same.
    /// Example: `\box0` used -> `change_box(null)` voids register 0.
    pub fn change_box(&mut self, v: i32) {
        if self.cur_val < 256 {
            self.set_box(self.cur_val, v);
        } else {
            self.set_sa_box(v);
        }
    }

    /// §1556 `set_sa_box(#)`: stores `v` in an existing sparse box
    /// register `cur_val`.
    /// Example: `\box300` used -> its element now holds null.
    pub fn set_sa_box(&mut self, v: i32) {
        self.find_sa_element(BOX_VAL, self.cur_val, false);
        if self.cur_ptr != NULL {
            self.set_sa_ptr(self.cur_ptr, v);
            self.add_sa_ref(self.cur_ptr);
            self.delete_sa_ref(self.cur_ptr);
        }
    }

    /// §1574 `sa_define(#)`: with prefix `a`, assigns pointer value `v` to
    /// the sparse array element `p` if `e`, else `define(p,t,v)`.
    /// Example: `\toks300={x}` -> `sa_def(p, def_ref)`.
    pub fn sa_define(&mut self, a: i32, e: bool, p: i32, t: i32, v: i32) {
        if e {
            if a >= 4 {
                self.gsa_def(p, v);
            } else {
                self.sa_def(p, v);
            }
        } else {
            self.define(a, p, t, v);
        }
    }

    /// §1574 `sa_def_box`: assigns `cur_box` to `box(cur_val)` for a
    /// sparse box register (prefix `a`).
    /// Example: `\setbox300=\hbox{}`.
    pub fn sa_def_box(&mut self, a: i32) {
        self.find_sa_element(BOX_VAL, self.cur_val, true);
        if a >= 4 {
            self.gsa_def(self.cur_ptr, self.cur_box);
        } else {
            self.sa_def(self.cur_ptr, self.cur_box);
        }
    }

    /// §1574 `sa_word_define(#)`: with prefix `a`, assigns word value `w`
    /// to the sparse array element `l` if `e`, else `word_define(l,w)`.
    /// Example: `\count300=5` -> `sa_w_def(l, 5)`.
    pub fn sa_word_define(&mut self, a: i32, e: bool, l: i32, w: i32) {
        if e {
            if a >= 4 {
                self.gsa_w_def(l, w);
            } else {
                self.sa_w_def(l, w);
            }
        } else {
            self.word_define(a, l, w);
        }
    }

    /// §1554 `get_sa_ptr`: sets `cur_ptr` to the pointer indexed by `i`
    /// from index node `q`.
    /// Example: `i=3` -> `cur_ptr:=link(q+2)`; `i=2` -> `info(q+2)`.
    #[inline]
    fn get_sa_ptr(&mut self, q: i32, i: i32) {
        self.cur_ptr = if i % 2 == 1 {
            self.link(q + (i / 2) + 1)
        } else {
            self.info(q + (i / 2) + 1)
        };
    }

    /// §1554 `put_sa_ptr(#)`: stores `v` as the pointer indexed by `i` in
    /// index node `q`.
    /// Example: `put_sa_ptr(q, 3, null)` -> `link(q+2):=null`.
    #[inline]
    fn put_sa_ptr(&mut self, q: i32, i: i32, v: i32) {
        if i % 2 == 1 {
            self.set_link(q + (i / 2) + 1, v);
        } else {
            self.set_info(q + (i / 2) + 1, v);
        }
    }

    /// §1554 `add_sa_ptr`: adds `cur_ptr` as the pointer indexed by `i` in
    /// index node `q`.
    /// Example: a new subtree -> `sa_used(q)` grows by one.
    #[inline]
    fn add_sa_ptr(&mut self, q: i32, i: i32) {
        self.put_sa_ptr(q, i, self.cur_ptr);
        self.set_sa_used(q, self.sa_used(q) + 1);
    }

    /// §1554 `delete_sa_ptr`: deletes the pointer indexed by `i` in index
    /// node `q`.
    /// Example: an emptied subtree -> `sa_used(q)` drops by one.
    #[inline]
    fn delete_sa_ptr(&mut self, q: i32, i: i32) {
        self.put_sa_ptr(q, i, NULL);
        self.set_sa_used(q, self.sa_used(q) - 1);
    }

    /// §1550 `new_index`: creates an index node (returned in `cur_ptr`)
    /// with `sa_index=i` and `link=q`, all 16 pointers null.
    /// Example: `new_index(int_val, null)` -> a new root.
    pub fn new_index(&mut self, i: i32, q: i32) {
        self.cur_ptr = self.get_node(INDEX_NODE_SIZE);
        self.set_sa_index(self.cur_ptr, i);
        self.set_sa_used(self.cur_ptr, 0);
        self.set_link(self.cur_ptr, q);
        for k in 1..INDEX_NODE_SIZE {
            // clear all 16 pointers
            self.mem[self.cur_ptr + k] = self.sa_null;
        }
    }

    /// §1554 `find_sa_element`: sets `cur_ptr` to the element of type `t`
    /// and number `n`; creates it (with index nodes) when `w` is true,
    /// otherwise `cur_ptr=null` if it does not exist.
    /// Example: `find_sa_element(int_val, 300, true)` -> new `\count300`.
    pub fn find_sa_element(&mut self, t: i32, n: i32, w: bool) {
        // The labels not_found..not_found4 become the level `lv` (0..4) at
        // which creation starts; `q` and `i` are those at the goto.
        let mut q = NULL;
        let mut i = 0;
        let lv;
        'search: {
            self.cur_ptr = self.sa_root[t as usize];
            if self.cur_ptr == NULL {
                if w {
                    lv = 0;
                    break 'search;
                }
                return;
            }
            q = self.cur_ptr;
            i = n / 4096; // hex_dig1
            self.get_sa_ptr(q, i);
            if self.cur_ptr == NULL {
                if w {
                    lv = 1;
                    break 'search;
                }
                return;
            }
            q = self.cur_ptr;
            i = (n / 256) % 16; // hex_dig2
            self.get_sa_ptr(q, i);
            if self.cur_ptr == NULL {
                if w {
                    lv = 2;
                    break 'search;
                }
                return;
            }
            q = self.cur_ptr;
            i = (n / 16) % 16; // hex_dig3
            self.get_sa_ptr(q, i);
            if self.cur_ptr == NULL {
                if w {
                    lv = 3;
                    break 'search;
                }
                return;
            }
            q = self.cur_ptr;
            i = n % 16; // hex_dig4
            self.get_sa_ptr(q, i);
            if self.cur_ptr == NULL && w {
                lv = 4;
                break 'search;
            }
            return;
        }
        if lv <= 0 {
            // not_found: create first level index node
            self.new_index(t, NULL);
            self.sa_root[t as usize] = self.cur_ptr;
            q = self.cur_ptr;
            i = n / 4096;
        }
        if lv <= 1 {
            // not_found1: create second level index node
            self.new_index(i, q);
            self.add_sa_ptr(q, i);
            q = self.cur_ptr;
            i = (n / 256) % 16;
        }
        if lv <= 2 {
            // not_found2: create third level index node
            self.new_index(i, q);
            self.add_sa_ptr(q, i);
            q = self.cur_ptr;
            i = (n / 16) % 16;
        }
        if lv <= 3 {
            // not_found3: create fourth level index node
            self.new_index(i, q);
            self.add_sa_ptr(q, i);
            q = self.cur_ptr;
            i = n % 16;
        }
        // not_found4: §1555 Create a new array element of type t with index i
        if t == MARK_VAL {
            // a mark class
            self.cur_ptr = self.get_node(MARK_CLASS_NODE_SIZE);
            self.mem[self.cur_ptr + 1] = self.sa_null;
            self.mem[self.cur_ptr + 2] = self.sa_null;
            self.mem[self.cur_ptr + 3] = self.sa_null;
        } else {
            if t <= DIMEN_VAL {
                // a count or dimen register
                self.cur_ptr = self.get_node(WORD_NODE_SIZE);
                self.set_sa_int(self.cur_ptr, 0);
                self.set_sa_num(self.cur_ptr, n);
            } else {
                self.cur_ptr = self.get_node(POINTER_NODE_SIZE);
                if t <= MU_VAL {
                    // a skip or muskip register
                    self.set_sa_ptr(self.cur_ptr, ZERO_GLUE);
                    self.add_glue_ref(ZERO_GLUE);
                } else {
                    self.set_sa_ptr(self.cur_ptr, NULL); // a box or token list register
                }
            }
            self.set_sa_ref(self.cur_ptr, NULL); // all registers have a reference count
        }
        self.set_sa_index(self.cur_ptr, 16 * t + i);
        self.set_sa_lev(self.cur_ptr, LEVEL_ONE);
        self.set_link(self.cur_ptr, q);
        self.add_sa_ptr(q, i);
    }

    /// §1556 `delete_sa_ref`: reduces the reference count of `q`; an
    /// element with default value and no references disappears.
    /// Example: after `\countdef` is redefined -> element freed.
    pub fn delete_sa_ref(&mut self, mut q: i32) {
        self.set_sa_ref(q, self.sa_ref(q) - 1);
        if self.sa_ref(q) != NULL {
            return;
        }
        let mut s; // size of a node
        if self.sa_index(q) < DIMEN_VAL_LIMIT {
            if self.sa_int(q) == 0 {
                s = WORD_NODE_SIZE;
            } else {
                return;
            }
        } else {
            if self.sa_index(q) < MU_VAL_LIMIT {
                if self.sa_ptr(q) == ZERO_GLUE {
                    self.delete_glue_ref(ZERO_GLUE);
                } else {
                    return;
                }
            } else if self.sa_ptr(q) != NULL {
                return;
            }
            s = POINTER_NODE_SIZE;
        }
        loop {
            let i = self.sa_index(q) % 16; // hex_dig4
            let p = q;
            q = self.link(p);
            self.free_node(p, s);
            if q == NULL {
                // the whole tree has been freed
                self.sa_root[i as usize] = NULL;
                return;
            }
            self.delete_sa_ptr(q, i);
            s = INDEX_NODE_SIZE; // node q is an index node
            if self.sa_used(q) > 0 {
                break;
            }
        }
    }

    /// §1557 `print_sa_num`: prints the register number of element `q`.
    /// Example: element of `\dimen1000` -> `1000`.
    pub fn print_sa_num(&mut self, mut q: i32) {
        let mut n; // the register number
        if self.sa_index(q) < DIMEN_VAL_LIMIT {
            n = self.sa_num(q); // the easy case
        } else {
            n = self.sa_index(q) % 16;
            q = self.link(q);
            n += 16 * self.sa_index(q);
            q = self.link(q);
            n += 256 * (self.sa_index(q) + 16 * self.sa_index(self.link(q)));
        }
        self.print_int(n);
    }

    /// §1558 `show_sa` (stat): displays element `p` symbolically for
    /// `\tracingassigns`/`\tracingrestores`, prefixed by `s`.
    /// Example: `{changing \count300=0}`.
    pub fn show_sa(&mut self, mut p: i32, s: &'static str) {
        self.begin_diagnostic();
        self.print_char(b'{' as i32);
        self.print(s);
        self.print_char(b' ' as i32);
        if p == NULL {
            self.print_char(b'?' as i32); // this can't happen
        } else {
            let t = self.sa_type(p);
            if t < BOX_VAL {
                self.print_cmd_chr(REGISTER, p);
            } else if t == BOX_VAL {
                self.print_esc("box");
                self.print_sa_num(p);
            } else if t == TOK_VAL {
                self.print_cmd_chr(TOKS_REGISTER, p);
            } else {
                self.print_char(b'?' as i32); // this can't happen either
            }
            self.print_char(b'=' as i32);
            if t == INT_VAL {
                self.print_int(self.sa_int(p));
            } else if t == DIMEN_VAL {
                self.print_scaled(self.sa_dim(p));
                self.print("pt");
            } else {
                p = self.sa_ptr(p);
                if t == GLUE_VAL {
                    self.print_spec(p, "pt");
                } else if t == MU_VAL {
                    self.print_spec(p, "mu");
                } else if t == BOX_VAL {
                    if p == NULL {
                        self.print("void");
                    } else {
                        self.depth_threshold = 0;
                        self.breadth_max = 1;
                        self.show_node_list(p);
                    }
                } else if t == TOK_VAL {
                    if p != NULL {
                        self.show_token_list(self.link(p), NULL, 32);
                    }
                } else {
                    self.print_char(b'?' as i32); // this can't happen either
                }
            }
        }
        self.print_char(b'}' as i32);
        self.end_diagnostic(false);
    }

    /// §1560 `do_marks`: performs action `a` (`vsplit_init`, `fire_up_init`,
    /// `fire_up_done`, `destroy_marks`) on the mark classes of the subtree
    /// `q` at level `l`; true if the subtree became empty.
    /// Example: `do_marks(fire_up_init, 0, sa_mark)` before a page break.
    pub fn do_marks(&mut self, a: i32, l: i32, mut q: i32) -> bool {
        if l < 4 {
            // q is an index node
            for i in 0..=15 {
                self.get_sa_ptr(q, i);
                if self.cur_ptr != NULL && self.do_marks(a, l + 1, self.cur_ptr) {
                    self.delete_sa_ptr(q, i);
                }
            }
            if self.sa_used(q) == 0 {
                self.free_node(q, INDEX_NODE_SIZE);
                q = NULL;
            }
        } else {
            // q is the node for a mark class: §1561/§1563/§1564/§1566
            // Cases for do_marks
            match a {
                VSPLIT_INIT => {
                    if self.sa_split_first_mark(q) != NULL {
                        self.delete_token_ref(self.sa_split_first_mark(q));
                        self.set_sa_split_first_mark(q, NULL);
                        self.delete_token_ref(self.sa_split_bot_mark(q));
                        self.set_sa_split_bot_mark(q, NULL);
                    }
                }
                FIRE_UP_INIT => {
                    if self.sa_bot_mark(q) != NULL {
                        if self.sa_top_mark(q) != NULL {
                            self.delete_token_ref(self.sa_top_mark(q));
                        }
                        self.delete_token_ref(self.sa_first_mark(q));
                        self.set_sa_first_mark(q, NULL);
                        if self.link(self.sa_bot_mark(q)) == NULL {
                            // an empty token list
                            self.delete_token_ref(self.sa_bot_mark(q));
                            self.set_sa_bot_mark(q, NULL);
                        } else {
                            self.add_token_ref(self.sa_bot_mark(q));
                        }
                        self.set_sa_top_mark(q, self.sa_bot_mark(q));
                    }
                }
                FIRE_UP_DONE => {
                    if self.sa_top_mark(q) != NULL && self.sa_first_mark(q) == NULL {
                        self.set_sa_first_mark(q, self.sa_top_mark(q));
                        self.add_token_ref(self.sa_top_mark(q));
                    }
                }
                DESTROY_MARKS => {
                    // the five current marks occupy the places of the
                    // first five pointers of an index node
                    for i in TOP_MARK_CODE..=SPLIT_BOT_MARK_CODE {
                        self.get_sa_ptr(q, i);
                        if self.cur_ptr != NULL {
                            self.delete_token_ref(self.cur_ptr);
                            self.put_sa_ptr(q, i, NULL);
                        }
                    }
                }
                _ => {} // there are no other cases
            }
            if self.sa_bot_mark(q) == NULL && self.sa_split_bot_mark(q) == NULL {
                self.free_node(q, MARK_CLASS_NODE_SIZE);
                q = NULL;
            }
        }
        q == NULL
    }

    /// §1572 `sa_save`: saves the value of element `p` at the current
    /// group level.
    /// Example: `{\count300=1}` saves the old value.
    pub fn sa_save(&mut self, p: i32) {
        if self.cur_level != self.sa_level {
            self.check_full_save_stack();
            self.set_save_type(self.save_ptr, RESTORE_SA);
            self.set_save_level(self.save_ptr, self.sa_level);
            self.set_save_index(self.save_ptr, self.sa_chain);
            self.save_ptr += 1;
            self.sa_chain = NULL;
            self.sa_level = self.cur_level;
        }
        let q; // the new save node
        let mut i = self.sa_index(p); // index field of node
        if i < DIMEN_VAL_LIMIT {
            if self.sa_int(p) == 0 {
                q = self.get_node(POINTER_NODE_SIZE);
                i = TOK_VAL_LIMIT;
            } else {
                q = self.get_node(WORD_NODE_SIZE);
                self.set_sa_int(q, self.sa_int(p));
            }
            self.set_sa_ptr(q, NULL);
        } else {
            q = self.get_node(POINTER_NODE_SIZE);
            self.set_sa_ptr(q, self.sa_ptr(p));
        }
        self.set_sa_loc(q, p);
        self.set_sa_index(q, i);
        self.set_sa_lev(q, self.sa_lev(p));
        self.set_link(q, self.sa_chain);
        self.sa_chain = q;
        self.add_sa_ref(p);
    }

    /// §1573 `sa_destroy`: destroys the (pointer) value of element `p`.
    /// Example: an old `\skip300` glue spec loses a reference.
    pub fn sa_destroy(&mut self, p: i32) {
        if self.sa_index(p) < MU_VAL_LIMIT {
            self.delete_glue_ref(self.sa_ptr(p));
        } else if self.sa_ptr(p) != NULL {
            if self.sa_index(p) < BOX_VAL_LIMIT {
                self.flush_node_list(self.sa_ptr(p));
            } else {
                self.delete_token_ref(self.sa_ptr(p));
            }
        }
    }

    /// §1574 `sa_def`: local assignment of pointer value `e` to `p`.
    /// Example: `\toks300={x}`.
    pub fn sa_def(&mut self, p: i32, e: i32) {
        self.add_sa_ref(p);
        if self.sa_ptr(p) == e {
            if self.tracing_assigns() > 0 {
                self.show_sa(p, "reassigning");
            }
            self.sa_destroy(p);
        } else {
            if self.tracing_assigns() > 0 {
                self.show_sa(p, "changing");
            }
            if self.sa_lev(p) == self.cur_level {
                self.sa_destroy(p);
            } else {
                self.sa_save(p);
            }
            self.set_sa_lev(p, self.cur_level);
            self.set_sa_ptr(p, e);
            if self.tracing_assigns() > 0 {
                self.show_sa(p, "into");
            }
        }
        self.delete_sa_ref(p);
    }

    /// §1574 `sa_w_def`: local assignment of word value `w` to `p`.
    /// Example: `\count300=5`.
    pub fn sa_w_def(&mut self, p: i32, w: i32) {
        self.add_sa_ref(p);
        if self.sa_int(p) == w {
            if self.tracing_assigns() > 0 {
                self.show_sa(p, "reassigning");
            }
        } else {
            if self.tracing_assigns() > 0 {
                self.show_sa(p, "changing");
            }
            if self.sa_lev(p) != self.cur_level {
                self.sa_save(p);
            }
            self.set_sa_lev(p, self.cur_level);
            self.set_sa_int(p, w);
            if self.tracing_assigns() > 0 {
                self.show_sa(p, "into");
            }
        }
        self.delete_sa_ref(p);
    }

    /// §1575 `gsa_def`: global `sa_def`.
    /// Example: `\global\toks300={x}`.
    pub fn gsa_def(&mut self, p: i32, e: i32) {
        self.add_sa_ref(p);
        if self.tracing_assigns() > 0 {
            self.show_sa(p, "globally changing");
        }
        self.sa_destroy(p);
        self.set_sa_lev(p, LEVEL_ONE);
        self.set_sa_ptr(p, e);
        if self.tracing_assigns() > 0 {
            self.show_sa(p, "into");
        }
        self.delete_sa_ref(p);
    }

    /// §1575 `gsa_w_def`: global `sa_w_def`.
    /// Example: `\global\count300=5`.
    pub fn gsa_w_def(&mut self, p: i32, w: i32) {
        self.add_sa_ref(p);
        if self.tracing_assigns() > 0 {
            self.show_sa(p, "globally changing");
        }
        self.set_sa_lev(p, LEVEL_ONE);
        self.set_sa_int(p, w);
        if self.tracing_assigns() > 0 {
            self.show_sa(p, "into");
        }
        self.delete_sa_ref(p);
    }

    /// §1576 `sa_restore`: restores the sparse array entries of
    /// `sa_chain` at the end of a group.
    /// Example: `{\count300=1}` -> old value back after `}`.
    pub fn sa_restore(&mut self) {
        loop {
            let p = self.sa_loc(self.sa_chain); // sparse array element
            if self.sa_lev(p) == LEVEL_ONE {
                if self.sa_index(p) >= DIMEN_VAL_LIMIT {
                    self.sa_destroy(self.sa_chain);
                }
                if self.tracing_restores() > 0 {
                    self.show_sa(p, "retaining");
                }
            } else {
                if self.sa_index(p) < DIMEN_VAL_LIMIT {
                    if self.sa_index(self.sa_chain) < DIMEN_VAL_LIMIT {
                        self.set_sa_int(p, self.sa_int(self.sa_chain));
                    } else {
                        self.set_sa_int(p, 0);
                    }
                } else {
                    self.sa_destroy(p);
                    self.set_sa_ptr(p, self.sa_ptr(self.sa_chain));
                }
                self.set_sa_lev(p, self.sa_lev(self.sa_chain));
                if self.tracing_restores() > 0 {
                    self.show_sa(p, "restoring");
                }
            }
            self.delete_sa_ref(p);
            let p = self.sa_chain;
            self.sa_chain = self.link(p);
            if self.sa_index(p) < DIMEN_VAL_LIMIT {
                self.free_node(p, WORD_NODE_SIZE);
            } else {
                self.free_node(p, POINTER_NODE_SIZE);
            }
            if self.sa_chain == NULL {
                break;
            }
        }
    }
}
