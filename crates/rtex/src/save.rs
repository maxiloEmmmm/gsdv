//! [19] Saving and restoring equivalents (tex.web §268–§288).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §268 `insert_token`: `save_type` when a token is being saved for later use
pub const INSERT_TOKEN: i32 = 2;
/// §268 `level_boundary`: `save_type` corresponding to beginning of group
pub const LEVEL_BOUNDARY: i32 = 3;
/// §268 (etex.ch) `restore_sa=4`: `save_type` when sparse array entries
/// should be restored
pub const RESTORE_SA: i32 = 4;
/// §268 `restore_old_value`: `save_type` when a value should be restored later
pub const RESTORE_OLD_VALUE: i32 = 0;
/// §268 `restore_zero`: `save_type` when an undefined entry should be restored
pub const RESTORE_ZERO: i32 = 1;
/// §269 `adjusted_hbox_group`: code for `.{hbox}grp' in vertical mode
pub const ADJUSTED_HBOX_GROUP: i32 = 3;
/// §269 `align_group`: code for `.{halign}grp', `.{valign}grp'
pub const ALIGN_GROUP: i32 = 6;
/// §269 `bottom_level`: group code for the outside world
pub const BOTTOM_LEVEL: i32 = 0;
/// §269 `disc_group`: code for `.{discretionary}grpgrpgrp'
pub const DISC_GROUP: i32 = 10;
/// §269 `hbox_group`: code for `.{hbox}grp'
pub const HBOX_GROUP: i32 = 2;
/// §269 `insert_group`: code for `.{insert}grp', `.{vadjust}grp'
pub const INSERT_GROUP: i32 = 11;
/// §269 `math_choice_group`: code for `.{mathchoice}grpgrpgrpgrp'
pub const MATH_CHOICE_GROUP: i32 = 13;
/// §269 `math_group`: code for, e.g., `.{char'136}grp'
pub const MATH_GROUP: i32 = 9;
/// §269 `math_left_group`: code for `.{left...right}'
pub const MATH_LEFT_GROUP: i32 = 16;
/// §269 `math_shift_group`: code for `.{...}'
pub const MATH_SHIFT_GROUP: i32 = 15;
/// §269 `max_group_code`.
pub const MAX_GROUP_CODE: i32 = 16;
/// §269 `no_align_group`: code for `.{noalign}grp'
pub const NO_ALIGN_GROUP: i32 = 7;
/// §269 `output_group`: code for output routine
pub const OUTPUT_GROUP: i32 = 8;
/// §269 `semi_simple_group`: code for `.{begingroup...endgroup}'
pub const SEMI_SIMPLE_GROUP: i32 = 14;
/// §269 `simple_group`: group code for local structure only
pub const SIMPLE_GROUP: i32 = 1;
/// §269 `vbox_group`: code for `.{vbox}grp'
pub const VBOX_GROUP: i32 = 4;
/// §269 `vcenter_group`: code for `.{vcenter}grp'
pub const VCENTER_GROUP: i32 = 12;
/// §269 `vtop_group`: code for `.{vtop}grp'
pub const VTOP_GROUP: i32 = 5;

impl Globals {
    /// §274 `new_save_level`: begin a new level of grouping with group code `c`.
    /// Example: `{` -> `new_save_level(simple_group)`, `cur_level+1`.
    /// (etex.ch) In extended mode the word below the boundary holds the
    /// line number where the group began (`saved(-1)` of §1392).
    pub fn new_save_level(&mut self, c: i32) {
        self.check_full_save_stack();
        if self.etex_ex() {
            self.set_saved(0, self.line);
            self.save_ptr += 1;
        }
        self.set_save_type(self.save_ptr, LEVEL_BOUNDARY);
        self.set_save_level(self.save_ptr, self.cur_group);
        self.set_save_index(self.save_ptr, self.cur_boundary);
        if self.cur_level == MAX_QUARTERWORD {
            self.overflow("grouping levels", MAX_QUARTERWORD - MIN_QUARTERWORD);
        } // quit if (cur_level+1) is too big to be stored in eqtb
        self.cur_boundary = self.save_ptr;
        self.cur_group = c;
        if self.tracing_groups() > 0 {
            self.group_trace(false); // etex.ch
        }
        self.cur_level += 1;
        self.save_ptr += 1;
    }

    /// §275 (etex.ch) `eq_destroy`: gets ready to forget `w`.
    /// Example: a macro's old meaning loses one token-list reference;
    /// an old `\countdef` to `\count300` releases its sparse element.
    pub fn eq_destroy(&mut self, w: MemoryWord) {
        match eq_type_field(w) {
            CALL | LONG_CALL | OUTER_CALL | LONG_OUTER_CALL => {
                self.delete_token_ref(equiv_field(w))
            }
            GLUE_REF => self.delete_glue_ref(equiv_field(w)),
            SHAPE_REF => {
                let q = equiv_field(w); // we need to free a \parshape block
                if q != NULL {
                    self.free_node(q, self.info(q) + self.info(q) + 1);
                }
            } // such a block is 2n+1 words long, where n=info(q)
            BOX_REF => self.flush_node_list(equiv_field(w)),
            // §1569 Cases for eq_destroy
            TOKS_REGISTER | REGISTER => {
                if (equiv_field(w) < MEM_BOT) || (equiv_field(w) > LO_MEM_STAT_MAX) {
                    self.delete_sa_ref(equiv_field(w));
                }
            }
            _ => {}
        }
    }

    /// §276 `eq_save`: saves `eqtb[p]`, established at level `l`.
    /// Example: local `\count0=1` inside a group saves the old value.
    pub fn eq_save(&mut self, p: i32, l: i32) {
        self.check_full_save_stack();
        if l == LEVEL_ZERO {
            self.set_save_type(self.save_ptr, RESTORE_ZERO);
        } else {
            self.save_stack[self.save_ptr] = self.eqtb[p];
            self.save_ptr += 1;
            self.set_save_type(self.save_ptr, RESTORE_OLD_VALUE);
        }
        self.set_save_level(self.save_ptr, l);
        self.set_save_index(self.save_ptr, p);
        self.save_ptr += 1;
    }

    /// §277 `eq_define`: new data for `eqtb` (regions 1–4).
    /// Example: `\let\a=\relax` -> `eq_define(a, relax, 256)`.
    /// (etex.ch) In extended mode an unchanged value is only traced
    /// (`{reassigning …}`), not saved again.
    pub fn eq_define(&mut self, p: i32, t: i32, e: i32) {
        if self.etex_ex() && self.eq_type(p) == t && self.equiv(p) == e {
            self.assign_trace(p, "reassigning");
            self.eq_destroy(self.eqtb[p]);
            return;
        }
        self.assign_trace(p, "changing");
        if self.eq_level(p) == self.cur_level {
            self.eq_destroy(self.eqtb[p]);
        } else if self.cur_level > LEVEL_ONE {
            self.eq_save(p, self.eq_level(p));
        }
        self.set_eq_level(p, self.cur_level);
        self.set_eq_type(p, t);
        self.set_equiv(p, e);
        self.assign_trace(p, "into");
    }

    /// §278 `eq_word_define`: the counterpart of `eq_define` for regions 5–6.
    /// Example: `\count0=5` -> `eq_word_define(count_base, 5)`.
    pub fn eq_word_define(&mut self, p: i32, w: i32) {
        if self.etex_ex() && self.eqtb[p].int() == w {
            self.assign_trace(p, "reassigning");
            return;
        }
        self.assign_trace(p, "changing");
        if self.xeq_level[p] != self.cur_level {
            self.eq_save(p, self.xeq_level[p]);
            self.xeq_level[p] = self.cur_level;
        }
        self.eqtb[p].set_int(w);
        self.assign_trace(p, "into");
    }

    /// §279 `geq_define`: global `eq_define`.
    /// Example: `\global\let\a=\relax`.
    pub fn geq_define(&mut self, p: i32, t: i32, e: i32) {
        self.assign_trace(p, "globally changing");
        self.eq_destroy(self.eqtb[p]);
        self.set_eq_level(p, LEVEL_ONE);
        self.set_eq_type(p, t);
        self.set_equiv(p, e);
        self.assign_trace(p, "into");
    }

    /// §279 `geq_word_define`: global `eq_word_define`.
    /// Example: `\global\count0=5`.
    pub fn geq_word_define(&mut self, p: i32, w: i32) {
        self.assign_trace(p, "globally changing");
        self.eqtb[p].set_int(w);
        self.xeq_level[p] = LEVEL_ONE;
        self.assign_trace(p, "into");
    }

    /// §277 (etex.ch) `assign_trace(#)`: `restore_trace(#)` when
    /// `\tracingassigns>0` (stat).
    /// Example: `\tracingassigns=1 \count1=2` -> `{changing \count1=0}` `{into \count1=2}`.
    #[inline]
    pub fn assign_trace(&mut self, p: i32, s: &'static str) {
        if self.tracing_assigns() > 0 {
            self.restore_trace(p, s);
        }
    }

    /// §280 `save_for_after`: puts token `t` on the stack for `\aftergroup`.
    /// Example: `{\aftergroup\x}` -> `\x` is inserted after `}`.
    pub fn save_for_after(&mut self, t: i32) {
        if self.cur_level > LEVEL_ONE {
            self.check_full_save_stack();
            self.set_save_type(self.save_ptr, INSERT_TOKEN);
            self.set_save_level(self.save_ptr, LEVEL_ZERO);
            self.set_save_index(self.save_ptr, t);
            self.save_ptr += 1;
        }
    }

    /// §281 `unsave`: pops the top level off the save stack.
    /// Example: `}` restores every value saved since the matching `{`.
    pub fn unsave(&mut self) {
        let mut l = 0;
        let mut a = false; // etex.ch: have we already processed an \aftergroup?
        if self.cur_level > LEVEL_ONE {
            self.cur_level -= 1;
            // §282 Clear off top level from save_stack
            loop {
                self.save_ptr -= 1;
                if self.save_type(self.save_ptr) == LEVEL_BOUNDARY {
                    break;
                }
                let p = self.save_index(self.save_ptr);
                if self.save_type(self.save_ptr) == INSERT_TOKEN {
                    // §326 (etex.ch) Insert token p into TeX's input; in
                    // extended mode later \aftergroup tokens join the first
                    // backed-up list instead of each getting an input level
                    let t = self.cur_tok;
                    self.cur_tok = p;
                    if a {
                        let p = self.get_avail();
                        self.set_info(p, self.cur_tok);
                        self.set_link(p, self.cur_input.loc_field);
                        self.cur_input.loc_field = p;
                        self.cur_input.start_field = p;
                        if self.cur_tok < RIGHT_BRACE_LIMIT {
                            if self.cur_tok < LEFT_BRACE_LIMIT {
                                self.align_state -= 1;
                            } else {
                                self.align_state += 1;
                            }
                        }
                    } else {
                        self.back_input();
                        a = self.etex_ex();
                    }
                    self.cur_tok = t;
                } else if self.save_type(self.save_ptr) == RESTORE_SA {
                    // etex.ch
                    self.sa_restore();
                    self.sa_chain = p;
                    self.sa_level = self.save_level(self.save_ptr);
                } else {
                    if self.save_type(self.save_ptr) == RESTORE_OLD_VALUE {
                        l = self.save_level(self.save_ptr);
                        self.save_ptr -= 1;
                    } else {
                        self.save_stack[self.save_ptr] = self.eqtb[UNDEFINED_CONTROL_SEQUENCE];
                    }
                    // §283 Store save_stack[save_ptr] in eqtb[p], unless eqtb[p]
                    // holds a global value
                    if p < INT_BASE {
                        if self.eq_level(p) == LEVEL_ONE {
                            self.eq_destroy(self.save_stack[self.save_ptr]); // destroy the saved value
                            if self.tracing_restores() > 0 {
                                self.restore_trace(p, "retaining");
                            }
                        } else {
                            self.eq_destroy(self.eqtb[p]); // destroy the current value
                            self.eqtb[p] = self.save_stack[self.save_ptr]; // restore the saved value
                            if self.tracing_restores() > 0 {
                                self.restore_trace(p, "restoring");
                            }
                        }
                    } else if self.xeq_level[p] != LEVEL_ONE {
                        self.eqtb[p] = self.save_stack[self.save_ptr];
                        self.xeq_level[p] = l;
                        if self.tracing_restores() > 0 {
                            self.restore_trace(p, "restoring");
                        }
                    } else if self.tracing_restores() > 0 {
                        self.restore_trace(p, "retaining");
                    }
                }
            }
            // done: (etex.ch)
            if self.tracing_groups() > 0 {
                self.group_trace(true);
            }
            if self.grp_stack[self.in_open] == self.cur_boundary {
                self.group_warning(); // groups possibly not properly nested with files
            }
            self.cur_group = self.save_level(self.save_ptr);
            self.cur_boundary = self.save_index(self.save_ptr);
            if self.etex_ex() {
                self.save_ptr -= 1;
            }
        } else {
            self.confusion("curlevel"); // unsave is not used when cur_group=bottom_level
        }
    }

    /// §284 `restore_trace`: `eqtb[p]` has just been restored or retained.
    /// Example: `{restoring \count0=0}` in the log.
    pub fn restore_trace(&mut self, p: i32, s: impl Into<PStr>) {
        self.begin_diagnostic();
        self.print_char(b'{' as i32);
        self.print(s);
        self.print_char(b' ' as i32);
        self.show_eqtb(p);
        self.print_char(b'}' as i32);
        self.end_diagnostic(false);
    }

    /// §288 `prepare_mag`: checks `\mag` before it is used.
    /// Example: `\mag=0` -> `! Illegal magnification has been changed to 1000`.
    pub fn prepare_mag(&mut self) {
        if self.mag_set > 0 && self.mag() != self.mag_set {
            self.print_err("Incompatible magnification (");
            self.print_int(self.mag());
            self.print(");");
            self.print_nl(" the previous value will be retained");
            self.help(&[
                "I can handle only one magnification ratio per job. So I've",
                "reverted to the magnification you used earlier on this run.",
            ]);
            self.int_error(self.mag_set);
            self.geq_word_define(INT_BASE + MAG_CODE, self.mag_set); // mag:=mag_set
        }
        if self.mag() <= 0 || self.mag() > 32768 {
            self.print_err("Illegal magnification has been changed to 1000");
            self.help(&["The magnification ratio must be between 1 and 32768."]);
            self.int_error(self.mag());
            self.geq_word_define(INT_BASE + MAG_CODE, 1000);
        }
        self.mag_set = self.mag();
    }

    /// §273 `check_full_save_stack`: (etex.ch) room for up to seven more entries.
    #[inline]
    pub fn check_full_save_stack(&mut self) {
        if self.save_ptr > self.max_save_stack {
            self.max_save_stack = self.save_ptr;
            if self.max_save_stack > SAVE_SIZE - 7 {
                self.overflow("save size", SAVE_SIZE);
            }
        }
    }
}

impl Globals {
    /// §268 `save_type(#)==save_stack[#].hh.b0`: classifies a `save_stack` entry.
    #[inline]
    pub fn save_type(&self, p: i32) -> i32 {
        self.save_stack[p].b0()
    }
    /// §268 set `save_type(#)`.
    #[inline]
    pub fn set_save_type(&mut self, p: i32, v: i32) {
        self.save_stack[p].set_b0(v)
    }
    /// §268 `save_level(#)==save_stack[#].hh.b1`: saved level for regions 5 and 6,
    /// or group code.
    #[inline]
    pub fn save_level(&self, p: i32) -> i32 {
        self.save_stack[p].b1()
    }
    /// §268 set `save_level(#)`.
    #[inline]
    pub fn set_save_level(&mut self, p: i32, v: i32) {
        self.save_stack[p].set_b1(v)
    }
    /// §268 `save_index(#)==save_stack[#].hh.rh`: `eqtb` location or token or
    /// `save_stack` pointer.
    #[inline]
    pub fn save_index(&self, p: i32) -> i32 {
        self.save_stack[p].rh()
    }
    /// §268 set `save_index(#)`.
    #[inline]
    pub fn set_save_index(&mut self, p: i32, v: i32) {
        self.save_stack[p].set_rh(v)
    }
    /// §274 `saved(#)==save_stack[save_ptr+#].int`: info for the current group.
    #[inline]
    pub fn saved(&self, k: i32) -> i32 {
        self.save_stack[self.save_ptr + k].int()
    }
    /// §274 set `saved(#)`.
    #[inline]
    pub fn set_saved(&mut self, k: i32, v: i32) {
        let p = self.save_ptr + k;
        self.save_stack[p].set_int(v)
    }
}
