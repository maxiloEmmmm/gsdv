//! [41] Post-hyphenation (tex.web §900–§918).
//!
//! The fragments §902–§903 and §913–§918 are expanded inside `hyphenate`
//! (`prehyph.rs`); this module holds `reconstitute` (§906) with its
//! fragments §908–§911.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §906 `reconstitute`: translates `hu[j..n]` (font `hf`) by
    /// ligatures and kerns up to the smallest cut prefix `hu[j..m]`,
    /// puts the nodes at `link(hold_head)` and returns `m`. `bchar` is a
    /// right boundary after `hu[n]` (or `non_char`); `hchar` is the
    /// hyphen character to test after positions with odd `hyf`; sets
    /// `hyphen_passed`.
    /// Example: `hu="fly"`, `j=1,n=3` with an `fl` ligature -> returns 2,
    /// `link(hold_head)` = ligature `fl` (+ kern).
    pub fn reconstitute(&mut self, j: i32, n: i32, bchar: i32, hchar: i32) -> i32 {
        let mut j = j;
        let mut bchar = bchar;
        let mut hchar = hchar;
        let mut p: i32; // temporary register for list manipulation
        let mut t: i32; // a node being appended to
        let mut q: FourQuarters; // character information or a lig/kern instruction
        let mut cur_rh: i32; // hyphen character for ligature testing
        let mut test_char: i32; // hyphen or other character for ligature testing
        let mut w: i32; // amount of kerning
        let mut k: i32; // position of current lig/kern instruction

        // §907 append_charnode_to_t(#)
        macro_rules! append_charnode_to_t {
            ($c:expr) => {{
                let c = $c;
                let a = self.get_avail();
                self.set_link(t, a);
                t = self.link(t);
                self.set_font(t, self.hf);
                self.set_character(t, c);
            }};
        }
        // §907 set_cur_r
        macro_rules! set_cur_r {
            () => {{
                if j < n {
                    self.cur_r = qi(self.hu[(j + 1) as usize]);
                } else {
                    self.cur_r = bchar;
                }
                if odd(self.hyf[j as usize]) {
                    cur_rh = hchar;
                } else {
                    cur_rh = NON_CHAR;
                }
            }};
        }
        // §910 wrap_lig(#)
        macro_rules! wrap_lig {
            ($b:expr) => {{
                if self.ligature_present {
                    p = self.new_ligature(self.hf, self.cur_l, self.link(self.cur_q));
                    if self.lft_hit {
                        self.set_subtype(p, 2);
                        self.lft_hit = false;
                    }
                    if $b && self.lig_stack == NULL {
                        let st = self.subtype(p);
                        self.set_subtype(p, st + 1);
                        self.rt_hit = false;
                    }
                    self.set_link(self.cur_q, p);
                    t = p;
                    self.ligature_present = false;
                }
            }};
        }
        // §910 pop_lig_stack
        macro_rules! pop_lig_stack {
            () => {{
                if self.lig_ptr(self.lig_stack) > NULL {
                    self.set_link(t, self.lig_ptr(self.lig_stack)); // this is a charnode for hu[j+1]
                    t = self.link(t);
                    j += 1;
                }
                p = self.lig_stack;
                self.lig_stack = self.link(p);
                self.free_node(p, SMALL_NODE_SIZE);
                if self.lig_stack == NULL {
                    set_cur_r!();
                } else {
                    self.cur_r = self.character(self.lig_stack);
                }
            }}; // if lig_stack isn't null we have cur_rh=non_char
        }

        self.hyphen_passed = 0;
        t = HOLD_HEAD;
        w = 0;
        self.set_link(HOLD_HEAD, NULL);
        // at this point ligature_present=lft_hit=rt_hit=false

        // §908 Set up data structures with the cursor following position j
        self.cur_l = qi(self.hu[j as usize]);
        self.cur_q = t;
        if j == 0 {
            self.ligature_present = self.init_lig;
            p = self.init_list;
            if self.ligature_present {
                self.lft_hit = self.init_lft;
            }
            while p > NULL {
                append_charnode_to_t!(self.character(p));
                p = self.link(p);
            }
        } else if self.cur_l < NON_CHAR {
            append_charnode_to_t!(self.cur_l);
        }
        self.lig_stack = NULL;
        set_cur_r!();

        'continue_: loop {
            // §909 If there's a ligature or kern at the cursor position,
            // update the data structures, possibly advancing j; continue
            // until the cursor moves
            'done: {
                if self.cur_l == NON_CHAR {
                    k = self.bchar_label[self.hf];
                    if k == NON_ADDRESS {
                        break 'done;
                    } else {
                        q = self.font_info[k];
                    }
                } else {
                    q = self.char_info(self.hf, self.cur_l);
                    if char_tag(q) != LIG_TAG {
                        break 'done;
                    }
                    k = self.lig_kern_start(self.hf, q);
                    q = self.font_info[k];
                    if skip_byte(q) > STOP_FLAG {
                        k = self.lig_kern_restart(self.hf, q);
                        q = self.font_info[k];
                    }
                } // now k is the starting address of the lig/kern program
                if cur_rh < NON_CHAR {
                    test_char = cur_rh;
                } else {
                    test_char = self.cur_r;
                }
                loop {
                    if next_char(q) == test_char && skip_byte(q) <= STOP_FLAG {
                        if cur_rh < NON_CHAR {
                            self.hyphen_passed = j;
                            hchar = NON_CHAR;
                            cur_rh = NON_CHAR;
                            continue 'continue_;
                        } else {
                            if hchar < NON_CHAR && odd(self.hyf[j as usize]) {
                                self.hyphen_passed = j;
                                hchar = NON_CHAR;
                            }
                            if op_byte(q) < KERN_FLAG {
                                // §911 Carry out a ligature replacement,
                                // updating the cursor structure and possibly
                                // advancing j; goto continue if the cursor
                                // doesn't advance, otherwise goto done
                                if self.cur_l == NON_CHAR {
                                    self.lft_hit = true;
                                }
                                if j == n && self.lig_stack == NULL {
                                    self.rt_hit = true;
                                }
                                self.check_interrupt(); // allow a way out in case there's an infinite ligature loop
                                let ob = op_byte(q);
                                if ob == qi(1) || ob == qi(5) {
                                    // =:|, =:|>
                                    self.cur_l = rem_byte(q);
                                    self.ligature_present = true;
                                } else if ob == qi(2) || ob == qi(6) {
                                    // |=:, |=:>
                                    self.cur_r = rem_byte(q);
                                    if self.lig_stack > NULL {
                                        self.set_character(self.lig_stack, self.cur_r);
                                    } else {
                                        self.lig_stack = self.new_lig_item(self.cur_r);
                                        if j == n {
                                            bchar = NON_CHAR;
                                        } else {
                                            p = self.get_avail();
                                            self.set_lig_ptr(self.lig_stack, p);
                                            self.set_character(p, qi(self.hu[(j + 1) as usize]));
                                            self.set_font(p, self.hf);
                                        }
                                    }
                                } else if ob == qi(3) {
                                    // |=:|
                                    self.cur_r = rem_byte(q);
                                    p = self.lig_stack;
                                    self.lig_stack = self.new_lig_item(self.cur_r);
                                    self.set_link(self.lig_stack, p);
                                } else if ob == qi(7) || ob == qi(11) {
                                    // |=:|>, |=:|>>
                                    wrap_lig!(false);
                                    self.cur_q = t;
                                    self.cur_l = rem_byte(q);
                                    self.ligature_present = true;
                                } else {
                                    // =:
                                    self.cur_l = rem_byte(q);
                                    self.ligature_present = true;
                                    if self.lig_stack > NULL {
                                        pop_lig_stack!();
                                    } else if j == n {
                                        break 'done;
                                    } else {
                                        append_charnode_to_t!(self.cur_r);
                                        j += 1;
                                        set_cur_r!();
                                    }
                                }
                                if op_byte(q) > qi(4) && op_byte(q) != qi(7) {
                                    break 'done;
                                }
                                continue 'continue_;
                            }
                            w = self.char_kern(self.hf, q);
                            break 'done; // this kern will be inserted below
                        }
                    }
                    if skip_byte(q) >= STOP_FLAG {
                        if cur_rh == NON_CHAR {
                            break 'done;
                        } else {
                            cur_rh = NON_CHAR;
                            continue 'continue_;
                        }
                    }
                    k = k + qo(skip_byte(q)) + 1;
                    q = self.font_info[k];
                }
            }
            // done:

            // §910 Append a ligature and/or kern to the translation; goto
            // continue if the stack of inserted ligatures is nonempty
            wrap_lig!(self.rt_hit);
            if w != 0 {
                let x = self.new_kern(w);
                self.set_link(t, x);
                t = self.link(t);
                w = 0;
            }
            if self.lig_stack > NULL {
                self.cur_q = t;
                self.cur_l = self.character(self.lig_stack);
                self.ligature_present = true;
                pop_lig_stack!();
                continue 'continue_;
            }
            break;
        }
        j
    }
}
