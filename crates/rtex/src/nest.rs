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
    /// §211 `print_mode`: prints the mode represented by `m`.
    /// Example: `print_mode(vmode)` -> `vertical mode`.
    pub fn print_mode(&mut self, m: i32) {
        if m > 0 {
            match m / (MAX_COMMAND + 1) {
                0 => self.print("vertical"),
                1 => self.print("horizontal"),
                2 => self.print("display math"),
                _ => {}
            }
        } else if m == 0 {
            self.print("no");
        } else {
            match (-m) / (MAX_COMMAND + 1) {
                0 => self.print("internal vertical"),
                1 => self.print("restricted horizontal"),
                2 => self.print("math"),
                _ => {}
            }
        }
        self.print(" mode");
    }

    /// §216 `push_nest`: enter a new semantic level, save the old.
    /// Example: `\hbox{` -> `nest_ptr+1`, fresh `head`.
    pub fn push_nest(&mut self) {
        if self.nest_ptr > self.max_nest_stack {
            self.max_nest_stack = self.nest_ptr;
            if self.nest_ptr == NEST_SIZE {
                self.overflow("semantic nest size", NEST_SIZE);
            }
        }
        self.nest[self.nest_ptr] = self.cur_list; // stack the record
        self.nest_ptr += 1;
        self.cur_list.head_field = self.get_avail();
        self.cur_list.tail_field = self.cur_list.head_field;
        self.cur_list.pg_field = 0;
        self.cur_list.ml_field = self.line;
        self.cur_list.etex_aux_field = NULL; // etex.ch: eTeX_aux:=null
    }

    /// §217 `pop_nest`: leave a semantic level, re-enter the old.
    /// Example: after `push_nest` -> previous `cur_list` restored.
    pub fn pop_nest(&mut self) {
        self.free_avail(self.cur_list.head_field);
        self.nest_ptr -= 1;
        self.cur_list = self.nest[self.nest_ptr];
    }

    /// §218 `show_activities`: displays what TeX is working on, at all levels.
    /// Example: `\showlists` -> `### vertical mode entered at line 0` …
    pub fn show_activities(&mut self) {
        self.nest[self.nest_ptr] = self.cur_list; // put the top level into the array
        self.print_nl("");
        self.print_ln();
        let mut p = self.nest_ptr;
        loop {
            let m = self.nest[p].mode_field;
            let a = self.nest[p].aux_field;
            self.print_nl("### ");
            self.print_mode(m);
            self.print(" entered at line ");
            self.print_int(self.nest[p].ml_field.abs());
            if m == HMODE && self.nest[p].pg_field != 0o40600000 {
                self.print(" (language");
                self.print_int(self.nest[p].pg_field % 0o200000);
                self.print(":hyphenmin");
                self.print_int(self.nest[p].pg_field / 0o20000000);
                self.print_char(b',' as i32);
                self.print_int((self.nest[p].pg_field / 0o200000) % 0o100);
                self.print_char(b')' as i32);
            }
            if self.nest[p].ml_field < 0 {
                self.print(" (\\output routine)");
            }
            if p == 0 {
                // §986 Show the status of the current page
                if PAGE_HEAD != self.page_tail {
                    self.print_nl("### current page:");
                    if self.output_active {
                        self.print(" (held over for next output)");
                    }
                    self.show_box(self.link(PAGE_HEAD));
                    if self.page_contents > EMPTY {
                        self.print_nl("total height ");
                        self.print_totals();
                        self.print_nl(" goal height ");
                        self.print_scaled(self.page_so_far[0]); // page_goal
                        let mut r = self.link(PAGE_INS_HEAD);
                        while r != PAGE_INS_HEAD {
                            self.print_ln();
                            self.print_esc("insert");
                            let mut t = qo(self.subtype(r));
                            self.print_int(t);
                            self.print(" adds ");
                            if self.count(t) == 1000 {
                                t = self.height(r);
                            } else {
                                t = self.x_over_n(self.height(r), 1000) * self.count(t);
                            }
                            self.print_scaled(t);
                            if self.type_(r) == SPLIT_UP {
                                let mut q = PAGE_HEAD;
                                t = 0;
                                loop {
                                    q = self.link(q);
                                    if self.type_(q) == INS_NODE
                                        && self.subtype(q) == self.subtype(r)
                                    {
                                        t += 1;
                                    }
                                    if q == self.broken_ins(r) {
                                        break;
                                    }
                                }
                                self.print(", #");
                                self.print_int(t);
                                self.print(" might split");
                            }
                            r = self.link(r);
                        }
                    }
                }
                if self.link(CONTRIB_HEAD) != NULL {
                    self.print_nl("### recent contributions:");
                }
            }
            self.show_box(self.link(self.nest[p].head_field));
            // §219 Show the auxiliary field, a
            match m.abs() / (MAX_COMMAND + 1) {
                0 => {
                    self.print_nl("prevdepth ");
                    if a.sc() <= IGNORE_DEPTH {
                        self.print("ignored");
                    } else {
                        self.print_scaled(a.sc());
                    }
                    if self.nest[p].pg_field != 0 {
                        self.print(", prevgraf ");
                        self.print_int(self.nest[p].pg_field);
                        self.print(" line");
                        if self.nest[p].pg_field != 1 {
                            self.print_char(b's' as i32);
                        }
                    }
                }
                1 => {
                    self.print_nl("spacefactor ");
                    self.print_int(a.lh());
                    if m > 0 && a.rh() > 0 {
                        self.print(", current language ");
                        self.print_int(a.rh());
                    }
                }
                2 => {
                    if a.int() != NULL {
                        self.print("this will begin denominator of:");
                        self.show_box(a.int());
                    }
                }
                _ => {} // there are no other cases
            }
            if p == 0 {
                break;
            }
            p -= 1;
        }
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
