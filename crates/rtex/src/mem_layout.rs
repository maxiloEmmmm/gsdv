//! [11] Memory layout (tex.web §162–§172).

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

impl Globals {
    /// §167 `check_mem` — `procedure check_mem(print_locs : boolean);`
    pub fn check_mem(&mut self, print_locs: bool) {
        let _ = (print_locs,);
        self.unported(167)
    }

    /// §172 `search_mem` — `procedure search_mem(p:pointer);`
    pub fn search_mem(&mut self, p: i32) {
        let _ = (p,);
        self.unported(172)
    }
}
