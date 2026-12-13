//! [11] Memory layout (tex.web §162–§172).

#[cfg(feature = "debug")]
use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §162 `active`: head of active list in `line_break`, needs two words
pub const ACTIVE: i32 = MEM_TOP - 7;
/// §162 `adjust_head`: head of adjustment list returned by `hpack`
pub const ADJUST_HEAD: i32 = MEM_TOP - 5;
/// §162 `align_head`: head of preamble list for alignments
pub const ALIGN_HEAD: i32 = MEM_TOP - 8;
/// §162 `backup_head`: head of token list built by `scan_keyword`
pub const BACKUP_HEAD: i32 = MEM_TOP - 13;
/// §162 `contrib_head`: vlist of items not yet on current page
pub const CONTRIB_HEAD: i32 = MEM_TOP - 1;
/// §162 `end_span`: tail of spanned-width lists
pub const END_SPAN: i32 = MEM_TOP - 9;
/// §162 `fil_glue`: .{0pt plus 1fil minus 0pt}
pub const FIL_GLUE: i32 = ZERO_GLUE + GLUE_SPEC_SIZE;
/// §162 `fil_neg_glue`: .{0pt plus -1fil minus 0pt}
pub const FIL_NEG_GLUE: i32 = SS_GLUE + GLUE_SPEC_SIZE;
/// §162 `fill_glue`: .{0pt plus 1fill minus 0pt}
pub const FILL_GLUE: i32 = FIL_GLUE + GLUE_SPEC_SIZE;
/// §162 `garbage`: used for scrap information
pub const GARBAGE: i32 = MEM_TOP - 12;
/// §162 `hi_mem_stat_min`: smallest statically allocated word in
pub const HI_MEM_STAT_MIN: i32 = MEM_TOP - 13;
/// §162 `hi_mem_stat_usage`: the number of one-word nodes always present
pub const HI_MEM_STAT_USAGE: i32 = 14;
/// §162 `hold_head`: head of a temporary list of another kind
pub const HOLD_HEAD: i32 = MEM_TOP - 4;
/// §162 `lig_trick`: a ligature masquerading as a `char_node`
pub const LIG_TRICK: i32 = MEM_TOP - 12;
/// §162 `lo_mem_stat_max`: largest statically
pub const LO_MEM_STAT_MAX: i32 = FIL_NEG_GLUE + GLUE_SPEC_SIZE - 1;
/// §162 `null_list`: permanently empty list
pub const NULL_LIST: i32 = MEM_TOP - 11;
/// §162 `omit_template`: a constant token list
pub const OMIT_TEMPLATE: i32 = MEM_TOP - 10;
/// §162 `page_head`: vlist for current page
pub const PAGE_HEAD: i32 = MEM_TOP - 2;
/// §162 `page_ins_head`: list of insertion data for current page
pub const PAGE_INS_HEAD: i32 = MEM_TOP;
/// §162 `ss_glue`: .{0pt plus 1fil minus 1fil}
pub const SS_GLUE: i32 = FILL_GLUE + GLUE_SPEC_SIZE;
/// §162 `temp_head`: head of a temporary list of some kind
pub const TEMP_HEAD: i32 = MEM_TOP - 3;
/// §162 `zero_glue`: specification for .{0pt plus 0pt minus 0pt}
pub const ZERO_GLUE: i32 = MEM_BOT;

// §165–§172 are debug…gubed code (cargo feature `debug`).
#[cfg(feature = "debug")]
impl Globals {
    /// §167 `check_mem` (debug): makes sure that the available space lists
    /// of `mem` are well formed; with `print_locs`, prints newly busy cells.
    /// Example: consistent memory -> prints nothing.
    pub fn check_mem(&mut self, print_locs: bool) {
        for p in MEM_MIN..=self.lo_mem_max {
            self.free[p] = false;
        }
        for p in self.hi_mem_min..=self.mem_end {
            self.free[p] = false;
        }
        // §168 Check single-word avail list
        let mut p = self.avail;
        let mut q = NULL;
        let mut clobbered = false;
        while p != NULL {
            if p > self.mem_end || p < self.hi_mem_min || self.free[p] {
                clobbered = true;
            }
            if clobbered {
                self.print_nl("AVAIL list clobbered at ");
                self.print_int(q);
                break;
            }
            self.free[p] = true;
            q = p;
            p = self.link(q);
        }
        // §169 Check variable-size avail list
        p = self.rover;
        q = NULL;
        clobbered = false;
        'done2: loop {
            if p >= self.lo_mem_max || p < MEM_MIN {
                clobbered = true;
            } else if self.rlink(p) >= self.lo_mem_max || self.rlink(p) < MEM_MIN {
                clobbered = true;
            } else if !self.is_empty(p)
                || self.node_size(p) < 2
                || p + self.node_size(p) > self.lo_mem_max
                || self.llink(self.rlink(p)) != p
            {
                clobbered = true;
            }
            if clobbered {
                self.print_nl("Double-AVAIL list clobbered at ");
                self.print_int(q);
                break 'done2;
            }
            for q in p..p + self.node_size(p) {
                // mark all locations free
                if self.free[q] {
                    self.print_nl("Doubly free location at ");
                    self.print_int(q);
                    break 'done2;
                }
                self.free[q] = true;
            }
            q = p;
            p = self.rlink(p);
            if p == self.rover {
                break;
            }
        }
        // §170 Check flags of unavailable nodes
        p = MEM_MIN;
        while p <= self.lo_mem_max {
            // node p should not be empty
            if self.is_empty(p) {
                self.print_nl("Bad flag at ");
                self.print_int(p);
            }
            while p <= self.lo_mem_max && !self.free[p] {
                p += 1;
            }
            while p <= self.lo_mem_max && self.free[p] {
                p += 1;
            }
        }
        if print_locs {
            // §171 Print newly busy locations
            self.print_nl("New busy locs:");
            for p in MEM_MIN..=self.lo_mem_max {
                if !self.free[p] && (p > self.was_lo_max || self.was_free[p]) {
                    self.print_char(b' ' as i32);
                    self.print_int(p);
                }
            }
            for p in self.hi_mem_min..=self.mem_end {
                if !self.free[p]
                    && (p < self.was_hi_min || p > self.was_mem_end || self.was_free[p])
                {
                    self.print_char(b' ' as i32);
                    self.print_int(p);
                }
            }
        }
        for p in MEM_MIN..=self.lo_mem_max {
            self.was_free[p] = self.free[p];
        }
        for p in self.hi_mem_min..=self.mem_end {
            self.was_free[p] = self.free[p];
        }
        self.was_mem_end = self.mem_end;
        self.was_lo_max = self.lo_mem_max;
        self.was_hi_min = self.hi_mem_min;
    }

    /// §172 `search_mem` (debug): look for pointers to `p`.
    /// Example: prints `LINK(123)` for every word whose link is `p`.
    pub fn search_mem(&mut self, p: i32) {
        for q in MEM_MIN..=self.lo_mem_max {
            if self.link(q) == p {
                self.print_nl("LINK(");
                self.print_int(q);
                self.print_char(b')' as i32);
            }
            if self.info(q) == p {
                self.print_nl("INFO(");
                self.print_int(q);
                self.print_char(b')' as i32);
            }
        }
        for q in self.hi_mem_min..=self.mem_end {
            if self.link(q) == p {
                self.print_nl("LINK(");
                self.print_int(q);
                self.print_char(b')' as i32);
            }
            if self.info(q) == p {
                self.print_nl("INFO(");
                self.print_int(q);
                self.print_char(b')' as i32);
            }
        }
        // §255 Search eqtb for equivalents equal to p
        for q in ACTIVE_BASE..=BOX_BASE + 255 {
            if self.equiv(q) == p {
                self.print_nl("EQUIV(");
                self.print_int(q);
                self.print_char(b')' as i32);
            }
        }
        // §285 Search save_stack for equivalents that point to p
        if self.save_ptr > 0 {
            for q in 0..self.save_ptr {
                if equiv_field(self.save_stack[q]) == p {
                    self.print_nl("SAVE(");
                    self.print_int(q);
                    self.print_char(b')' as i32);
                }
            }
        }
        // §933 Search hyph_list for pointers to p
        for q in 0..=HYPH_SIZE {
            if self.hyph_list[q] == p {
                self.print_nl("HYPH(");
                self.print_int(q);
                self.print_char(b')' as i32);
            }
        }
    }
}
