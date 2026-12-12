//! [53a] e-TeX `\middle` and TeX--XeT, mixed-direction typesetting
//! (etex.web §1428–§1481).
//!
//! The many fragments of this range that tex.web procedures expand
//! (`hpack`, `hlist_out`, `ship_out`, `post_line_break`, `init_math`,
//! `after_math`, `mlist_to_hlist`, `math_left_right`, …) live in the
//! modules of those procedures; this module holds the constants, macros
//! and procedures that etex.ch declares in its own sections.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1450 `edge_node=style_node`: a `style_node` does not occur in hlists.
pub const EDGE_NODE: i32 = STYLE_NODE;
/// §1450 `edge_node_size=style_node_size`: number of words in an edge node.
pub const EDGE_NODE_SIZE: i32 = STYLE_NODE_SIZE;

impl Globals {
    /// §1431 `TeXXeT_state==eTeX_state(TeXXeT_code)`.
    /// Example: `\TeXXeTstate=1` -> `1`.
    #[inline]
    pub fn texxet_state(&self) -> i32 {
        self.etex_state(TEXXET_CODE)
    }

    /// §1431 `TeXXeT_en==(TeXXeT_state>0)`: is TeX--XeT enabled?
    /// Example: compatibility mode -> `false`.
    #[inline]
    pub fn texxet_en(&self) -> bool {
        self.texxet_state() > 0
    }

    /// §1436 `put_LR(#)`: pushes LR code `x` on the `LR_ptr` stack.
    /// Example: `put_LR(before)` -> `info(LR_ptr)=before`.
    #[inline]
    pub fn put_lr(&mut self, x: i32) {
        self.temp_ptr = self.get_avail();
        self.set_info(self.temp_ptr, x);
        self.set_link(self.temp_ptr, self.lr_ptr);
        self.lr_ptr = self.temp_ptr;
    }

    /// §1436 `push_LR(#)==put_LR(end_LR_type(#))`: pushes the end code
    /// matching math node `p`.
    /// Example: `\beginL` node -> pushes `end_L_code`.
    #[inline]
    pub fn push_lr(&mut self, p: i32) {
        let t = self.end_lr_type(p);
        self.put_lr(t);
    }

    /// §1436 `pop_LR`: pops the `LR_ptr` stack.
    /// Example: after `put_LR(x)` -> `LR_ptr` as before.
    #[inline]
    pub fn pop_lr(&mut self) {
        self.temp_ptr = self.lr_ptr;
        self.lr_ptr = self.link(self.temp_ptr);
        self.free_avail(self.temp_ptr);
    }

    /// §1448 `LR_dir(#)==(subtype(#) div R_code)`: text direction of a
    /// math node. Example: `\beginR` node -> `right_to_left`.
    #[inline]
    pub fn lr_dir(&self, p: i32) -> i32 {
        self.subtype(p) / R_CODE
    }

    /// §1450 `edge_dist(#)==depth(#)`: new `left_edge` position relative
    /// to `cur_h` (after `width` has been taken into account).
    #[inline]
    pub fn edge_dist(&self, p: i32) -> i32 {
        self.depth(p)
    }

    /// §1450 set `edge_dist(#)`.
    #[inline]
    pub fn set_edge_dist(&mut self, p: i32, v: i32) {
        self.set_depth(p, v)
    }

    /// §1450 `new_edge`: creates an edge node of subtype `s` and width `w`.
    /// Example: `new_edge(right_to_left, 0)` -> fresh edge node.
    pub fn new_edge(&mut self, s: i32, w: i32) -> i32 {
        let p = self.get_node(EDGE_NODE_SIZE); // the new node
        self.set_type(p, EDGE_NODE);
        self.set_subtype(p, s);
        self.set_width(p, w);
        self.set_edge_dist(p, 0); // the `edge_dist` field will be set later
        p
    }

    /// §1430 `Handle a glue node for mixed direction typesetting`: after
    /// `round_glue` has computed the effective width `rule_wd` of glue
    /// node `p` (spec `g`), a stretched or shrunk glue becomes a kern node,
    /// or for leaders gets an equivalent rigid spec, so that the glue
    /// rounding does not depend on a later reversal. Used by `hlist_out`
    /// and `reverse`.
    /// Example: `\hfil` in a stretched box -> kern node of width `rule_wd`.
    pub fn handle_glue_mixed(&mut self, p: i32, g_order: i32, g_sign: i32) {
        if ((g_sign == STRETCHING) && (self.stretch_order(self.g) == g_order))
            || ((g_sign == SHRINKING) && (self.shrink_order(self.g) == g_order))
        {
            self.fast_delete_glue_ref(self.g);
            if self.subtype(p) < A_LEADERS {
                self.set_type(p, KERN_NODE);
                self.set_width(p, self.rule_wd);
            } else {
                self.g = self.get_node(GLUE_SPEC_SIZE);
                self.set_stretch_order(self.g, FILLL + 1);
                self.set_shrink_order(self.g, FILLL + 1); // will never match
                self.set_width(self.g, self.rule_wd);
                self.set_stretch(self.g, 0);
                self.set_shrink(self.g, 0);
                self.set_glue_ptr(p, self.g);
            }
        }
    }

    /// §1444 `Report LR problems`: prints the counts of missing
    /// (`LR_problems div 10000`) and extra (`mod 10000`) `\endL`/`\endR`
    /// and resets `LR_problems`. Used by `hpack` and `ship_out`.
    /// Example: `LR_problems=10001` -> `\endL or \endR problem (1 missing, 1 extra`.
    pub fn report_lr_problems(&mut self) {
        self.print_ln();
        self.print_nl("\\endL or \\endR problem (");
        self.print_int(self.lr_problems / 10000);
        self.print(" missing, ");
        self.print_int(self.lr_problems % 10000);
        self.print(" extra");
        self.lr_problems = 0;
    }

    /// §1454 `reverse`: reverses the hlist segment starting at `temp_ptr`
    /// onto tail `t` inside box `this_box`, updating the glue rounding
    /// state `cur_g`/`cur_glue` (Pascal `var` parameters) and `cur_h`.
    /// This is the compiled "OLD VERSION" with §1459–§1464; the "NEW
    /// VERSION" (§1455–§1458) is inside a WEB meta-comment.
    /// Example: R-text `abc` -> list `cba` followed by `t`.
    pub fn reverse(&mut self, this_box: i32, t: i32, cur_g: &mut i32, cur_glue: &mut f64) -> i32 {
        let g_order = self.glue_order(this_box); // applicable order of infinity for glue
        let g_sign = self.glue_sign(this_box); // selects type of glue
        let mut l = t; // the new list
        let mut p = self.temp_ptr; // the current node
        let mut q: i32; // the next node
        let mut m = MIN_HALFWORD; // count of unmatched math nodes
        let mut n = MIN_HALFWORD; // count of unmatched math nodes
        'done: loop {
            while p != NULL {
                // §1459 Move node `p` to the new list and go to the next node;
                // or `goto done` if the end of the reflected segment has been reached
                'reswitch: loop {
                    if self.is_char_node(p) {
                        loop {
                            self.f = self.font(p);
                            self.c = self.character(p);
                            self.cur_h += self.char_width(self.f, self.char_info(self.f, self.c));
                            q = self.link(p);
                            self.set_link(p, l);
                            l = p;
                            p = q;
                            if !self.is_char_node(p) {
                                break;
                            }
                        }
                        break 'reswitch;
                    }
                    // §1460 Move the non-`char_node` `p` to the new list
                    q = self.link(p);
                    let mut goto_next_p = false;
                    match self.type_(p) {
                        HLIST_NODE | VLIST_NODE | RULE_NODE | KERN_NODE => {
                            self.rule_wd = self.width(p);
                        }
                        GLUE_NODE => {
                            // §1461 Cases of `reverse` that need special treatment
                            self.round_glue(p, this_box, g_order, g_sign, cur_g, cur_glue);
                            self.handle_glue_mixed(p, g_order, g_sign);
                        }
                        LIGATURE_NODE => {
                            // §1462 A ligature node is replaced by a char node
                            self.flush_node_list(self.lig_ptr(p));
                            self.temp_ptr = p;
                            p = self.get_avail();
                            self.mem[p] = self.mem[self.lig_char(self.temp_ptr)];
                            self.set_link(p, q);
                            self.free_node(self.temp_ptr, SMALL_NODE_SIZE);
                            continue 'reswitch;
                        }
                        MATH_NODE => {
                            // §1463 Math nodes in an inner reflected segment are
                            // modified, those at the outer level are changed into kern nodes
                            self.rule_wd = self.width(p);
                            if self.end_lr(p) {
                                if self.info(self.lr_ptr) != self.end_lr_type(p) {
                                    self.set_type(p, KERN_NODE);
                                    self.lr_problems += 1;
                                } else {
                                    self.pop_lr();
                                    if n > MIN_HALFWORD {
                                        n -= 1;
                                        self.set_subtype(p, self.subtype(p) - 1); // change `after` into `before`
                                    } else {
                                        self.set_type(p, KERN_NODE);
                                        if m > MIN_HALFWORD {
                                            m -= 1;
                                        } else {
                                            // §1464 Finish the reversed hlist segment and `goto done`
                                            self.free_node(p, SMALL_NODE_SIZE);
                                            self.set_link(t, q);
                                            self.set_width(t, self.rule_wd);
                                            self.set_edge_dist(t, -self.cur_h - self.rule_wd);
                                            break 'done;
                                        }
                                    }
                                }
                            } else {
                                self.push_lr(p);
                                if (n > MIN_HALFWORD) || (self.lr_dir(p) != self.cur_dir) {
                                    n += 1;
                                    self.set_subtype(p, self.subtype(p) + 1); // change `before` into `after`
                                } else {
                                    self.set_type(p, KERN_NODE);
                                    m += 1;
                                }
                            }
                        }
                        EDGE_NODE => self.confusion("LR2"),
                        _ => goto_next_p = true,
                    }
                    if !goto_next_p {
                        self.cur_h += self.rule_wd;
                    }
                    // next_p:
                    self.set_link(p, l);
                    if self.type_(p) == KERN_NODE {
                        if (self.rule_wd == 0) || (l == NULL) {
                            self.free_node(p, SMALL_NODE_SIZE);
                            p = l;
                        }
                    }
                    l = p;
                    p = q;
                    break 'reswitch;
                }
            }
            if (t == NULL) && (m == MIN_HALFWORD) && (n == MIN_HALFWORD) {
                break 'done;
            }
            p = self.new_math(0, self.info(self.lr_ptr));
            self.lr_problems += 10000; // manufacture one missing math node
        }
        // done:
        l
    }

    /// §1468 `just_copy`: copies those nodes of hlist `p` that are needed
    /// for `\predisplaysize` to the list `h..t`.
    /// Example: used by `init_math` for the last line before a display.
    pub fn just_copy(&mut self, mut p: i32, mut h: i32, t: i32) {
        let mut r: i32; // current node being fabricated for new list
        let mut words: i32; // number of words remaining to be copied
        while p != NULL {
            'not_found: {
                words = 1; // this setting occurs in more branches than any other
                'found: {
                    if self.is_char_node(p) {
                        r = self.get_avail();
                    } else {
                        match self.type_(p) {
                            HLIST_NODE | VLIST_NODE => {
                                r = self.get_node(BOX_NODE_SIZE);
                                self.mem[r + 6] = self.mem[p + 6];
                                self.mem[r + 5] = self.mem[p + 5]; // copy the last two words
                                words = 5;
                                self.set_list_ptr(r, NULL); // this affects `mem[r+5]`
                            }
                            RULE_NODE => {
                                r = self.get_node(RULE_NODE_SIZE);
                                words = RULE_NODE_SIZE;
                            }
                            LIGATURE_NODE => {
                                r = self.get_avail(); // only `font` and `character` are needed
                                self.mem[r] = self.mem[self.lig_char(p)];
                                break 'found;
                            }
                            KERN_NODE | MATH_NODE => {
                                r = self.get_node(SMALL_NODE_SIZE);
                                words = SMALL_NODE_SIZE;
                            }
                            GLUE_NODE => {
                                r = self.get_node(SMALL_NODE_SIZE);
                                self.add_glue_ref(self.glue_ptr(p));
                                self.set_glue_ptr(r, self.glue_ptr(p));
                                self.set_leader_ptr(r, NULL);
                            }
                            WHATSIT_NODE => {
                                // §1357 Make a partial copy of the whatsit node `p`
                                // and make `r` point to it; set `words` to the number
                                // of initial words not yet copied
                                match self.subtype(p) {
                                    OPEN_NODE => {
                                        r = self.get_node(OPEN_NODE_SIZE);
                                        words = OPEN_NODE_SIZE;
                                    }
                                    WRITE_NODE | SPECIAL_NODE => {
                                        r = self.get_node(WRITE_NODE_SIZE);
                                        self.add_token_ref(self.write_tokens(p));
                                        words = WRITE_NODE_SIZE;
                                    }
                                    CLOSE_NODE | LANGUAGE_NODE => {
                                        r = self.get_node(SMALL_NODE_SIZE);
                                        words = SMALL_NODE_SIZE;
                                    }
                                    _ => self.confusion("ext2"),
                                }
                            }
                            _ => break 'not_found,
                        }
                    }
                    while words > 0 {
                        words -= 1;
                        self.mem[r + words] = self.mem[p + words];
                    }
                }
                // found:
                self.set_link(h, r);
                h = r;
            }
            // not_found:
            p = self.link(p);
        }
        self.set_link(h, t);
    }

    /// §1473 `just_reverse`: reverses the list after math node `p` for the
    /// natural-width computation of R-text; the result starts at
    /// `link(temp_head)` (a copy when the original list is still in use).
    /// Example: used by `init_math` when the line ends with R-text.
    pub fn just_reverse(&mut self, mut p: i32) {
        let mut l: i32; // the new list
        let t: i32; // tail of reversed segment
        let mut q: i32; // the next node
        let mut m = MIN_HALFWORD; // count of unmatched math nodes
        let mut n = MIN_HALFWORD; // count of unmatched math nodes
        if self.link(TEMP_HEAD) == NULL {
            self.just_copy(self.link(p), TEMP_HEAD, NULL);
            q = self.link(TEMP_HEAD);
        } else {
            q = self.link(p);
            self.set_link(p, NULL);
            self.flush_node_list(self.link(TEMP_HEAD));
        }
        t = self.new_edge(self.cur_dir, 0);
        l = t;
        self.cur_dir = self.reflected();
        'done: {
            while q != NULL {
                if self.is_char_node(q) {
                    loop {
                        p = q;
                        q = self.link(p);
                        self.set_link(p, l);
                        l = p;
                        if !self.is_char_node(q) {
                            break;
                        }
                    }
                } else {
                    p = q;
                    q = self.link(p);
                    if self.type_(p) == MATH_NODE {
                        // §1474 Adjust the LR stack for the `just_reverse` routine
                        if self.end_lr(p) {
                            if self.info(self.lr_ptr) != self.end_lr_type(p) {
                                self.set_type(p, KERN_NODE);
                                self.lr_problems += 1;
                            } else {
                                self.pop_lr();
                                if n > MIN_HALFWORD {
                                    n -= 1;
                                    self.set_subtype(p, self.subtype(p) - 1); // change `after` into `before`
                                } else {
                                    if m > MIN_HALFWORD {
                                        m -= 1;
                                    } else {
                                        // found:
                                        self.set_width(t, self.width(p));
                                        self.set_link(t, q);
                                        self.free_node(p, SMALL_NODE_SIZE);
                                        break 'done;
                                    }
                                    self.set_type(p, KERN_NODE);
                                }
                            }
                        } else {
                            self.push_lr(p);
                            if (n > MIN_HALFWORD) || (self.lr_dir(p) != self.cur_dir) {
                                n += 1;
                                self.set_subtype(p, self.subtype(p) + 1); // change `before` into `after`
                            } else {
                                self.set_type(p, KERN_NODE);
                                m += 1;
                            }
                        }
                    }
                    self.set_link(p, l);
                    l = p;
                }
            }
        }
        // done:
        self.set_link(TEMP_HEAD, l);
    }

    /// §1479 `app_display`: appends the displayed equation and/or equation
    /// number `b` with prototype box `j` and displacement `d` to the
    /// vertical list; with `pre_display_direction<>0` the display line is
    /// rebuilt from the prototype box (§1480–§1481).
    /// Example: `after_math` -> `app_display(j,b,d)`.
    pub fn app_display(&mut self, mut j: i32, mut b: i32, mut d: i32) {
        let z: i32; // width of the line
        let mut s: i32; // move the line right this much
        let mut e: i32; // distance from right edge of box to end of line
        let x: i32; // `pre_display_direction`
        let mut p: i32; // for list manipulation
        let mut q: i32;
        let mut r: i32;
        let mut t: i32;
        let mut u: i32;
        s = self.display_indent();
        x = self.pre_display_direction();
        if x == 0 {
            self.set_shift_amount(b, s + d);
        } else {
            z = self.display_width();
            p = b;
            // §1480 Set up the hlist for the display line
            if x > 0 {
                e = z - d - self.width(p);
            } else {
                e = d;
                d = z - e - self.width(p);
            }
            if j != NULL {
                b = self.copy_node_list(j);
                self.set_height(b, self.height(p));
                self.set_depth(b, self.depth(p));
                s -= self.shift_amount(b);
                d += s;
                e = e + self.width(b) - z - s;
            }
            if self.box_lr(p) == DLIST {
                q = p; // display or equation number
            } else {
                // display and equation number
                r = self.list_ptr(p);
                self.free_node(p, BOX_NODE_SIZE);
                if r == NULL {
                    self.confusion("LR4");
                }
                if x > 0 {
                    p = r;
                    loop {
                        q = r;
                        r = self.link(r); // find tail of list
                        if r == NULL {
                            break;
                        }
                    }
                } else {
                    p = NULL;
                    q = r;
                    loop {
                        t = self.link(r);
                        self.set_link(r, p);
                        p = r;
                        r = t; // reverse list
                        if r == NULL {
                            break;
                        }
                    }
                }
            }
            // §1481 Package the display line
            if j == NULL {
                r = self.new_kern(0);
                t = self.new_kern(0); // the widths will be set later
            } else {
                r = self.list_ptr(b);
                t = self.link(r);
            }
            u = self.new_math(0, END_M_CODE);
            if self.type_(t) == GLUE_NODE {
                // `t` is \rightskip glue: cancel_glue(right_skip_code)(q)(u)(t)(e)
                j = self.cancel_glue(RIGHT_SKIP_CODE, q, u, t, e);
                self.set_link(u, t);
            } else {
                self.set_width(t, e);
                self.set_link(t, u);
                self.set_link(q, t);
            }
            u = self.new_math(0, BEGIN_M_CODE);
            if self.type_(r) == GLUE_NODE {
                // `r` is \leftskip glue: cancel_glue(left_skip_code)(u)(p)(r)(d)
                // (`j:=glue_ptr(r)` is not read afterwards)
                self.cancel_glue(LEFT_SKIP_CODE, u, p, r, d);
                self.set_link(r, u);
            } else {
                self.set_width(r, d);
                self.set_link(r, p);
                self.set_link(u, r);
                if j == NULL {
                    b = self.hpack(u, 0, ADDITIONAL); // natural
                    self.set_shift_amount(b, s);
                } else {
                    self.set_list_ptr(b, u);
                }
            }
        }
        self.append_to_vlist(b);
    }

    /// §1481 `cancel_glue(#1)(#2)(#3)(#4)(#5)`: creates a glue node for
    /// parameter `n` linked between `a` and `c` whose spec, together with
    /// glue node `g`, is equivalent to a kern of `w`; returns the new value
    /// of `app_display`'s `j` (`glue_ptr(g)`, non-null).
    /// Example: `cancel_glue(right_skip_code, q, u, t, e)` -> `q`, glue, `u`.
    fn cancel_glue(&mut self, n: i32, a: i32, c: i32, g: i32, w: i32) -> i32 {
        let mut j = self.new_skip_param(n);
        self.set_link(a, j);
        self.set_link(j, c);
        j = self.glue_ptr(g);
        self.set_stretch_order(self.temp_ptr, self.stretch_order(j));
        self.set_shrink_order(self.temp_ptr, self.shrink_order(j));
        self.set_width(self.temp_ptr, w - self.width(j));
        self.set_stretch(self.temp_ptr, -self.stretch(j));
        self.set_shrink(self.temp_ptr, -self.shrink(j));
        j
    }
}
