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
    /// §274 `new_save_level` — `procedure new_save_level(c:group_code);`
    pub fn new_save_level(&mut self, c: i32) {
        let _ = (c,);
        self.unported(274)
    }

    /// §275 `eq_destroy` — `procedure eq_destroy(w:memory_word);`
    pub fn eq_destroy(&mut self, w: MemoryWord) {
        let _ = (w,);
        self.unported(275)
    }

    /// §276 `eq_save` — `procedure eq_save(p:pointer;l:quarterword);`
    pub fn eq_save(&mut self, p: i32, l: i32) {
        let _ = (p, l);
        self.unported(276)
    }

    /// §277 `eq_define` — `procedure eq_define(p:pointer;t:quarterword;e:halfword);`
    pub fn eq_define(&mut self, p: i32, t: i32, e: i32) {
        let _ = (p, t, e);
        self.unported(277)
    }

    /// §278 `eq_word_define` — `procedure eq_word_define(p:pointer;w:integer);`
    pub fn eq_word_define(&mut self, p: i32, w: i32) {
        let _ = (p, w);
        self.unported(278)
    }

    /// §279 `geq_define` — `procedure geq_define(p:pointer;t:quarterword;e:halfword);`
    pub fn geq_define(&mut self, p: i32, t: i32, e: i32) {
        let _ = (p, t, e);
        self.unported(279)
    }

    /// §279 `geq_word_define` — `procedure geq_word_define(p:pointer;w:integer);`
    pub fn geq_word_define(&mut self, p: i32, w: i32) {
        let _ = (p, w);
        self.unported(279)
    }

    /// §280 `save_for_after` — `procedure save_for_after(t:halfword);`
    pub fn save_for_after(&mut self, t: i32) {
        let _ = (t,);
        self.unported(280)
    }

    /// §281 `unsave` — `procedure unsave;`
    pub fn unsave(&mut self) {
        self.unported(281)
    }

    /// §284 `restore_trace` — `procedure restore_trace(p:pointer;s:str_number);`
    pub fn restore_trace(&mut self, p: i32, s: impl Into<PStr>) {
        let _ = (p, s);
        self.unported(284)
    }

    /// §288 `prepare_mag` — `procedure prepare_mag;`
    pub fn prepare_mag(&mut self) {
        self.unported(288)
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
