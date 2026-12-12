//! [28] Conditional processing (tex.web §487–§510).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §487 `if_case_code`: `.{ifcase}'
pub const IF_CASE_CODE: i32 = 16;
/// §487 `if_cat_code`: `.{ifcat}'
pub const IF_CAT_CODE: i32 = 1;
/// §487 `if_char_code`: `.{if}'
pub const IF_CHAR_CODE: i32 = 0;
/// §487 `if_dim_code`: `.{ifdim}'
pub const IF_DIM_CODE: i32 = 3;
/// §487 `if_eof_code`: `.{ifeof}'
pub const IF_EOF_CODE: i32 = 13;
/// §487 `if_false_code`: `.{iffalse}'
pub const IF_FALSE_CODE: i32 = 15;
/// §487 `if_hbox_code`: `.{ifhbox}'
pub const IF_HBOX_CODE: i32 = 10;
/// §487 `if_hmode_code`: `.{ifhmode}'
pub const IF_HMODE_CODE: i32 = 6;
/// §487 `if_inner_code`: `.{ifinner}'
pub const IF_INNER_CODE: i32 = 8;
/// §487 `if_int_code`: `.{ifnum}'
pub const IF_INT_CODE: i32 = 2;
/// §487 `if_mmode_code`: `.{ifmmode}'
pub const IF_MMODE_CODE: i32 = 7;
/// §487 `if_odd_code`: `.{ifodd}'
pub const IF_ODD_CODE: i32 = 4;
/// §487 `if_true_code`: `.{iftrue}'
pub const IF_TRUE_CODE: i32 = 14;
/// §487 `if_vbox_code`: `.{ifvbox}'
pub const IF_VBOX_CODE: i32 = 11;
/// §487 `if_vmode_code`: `.{ifvmode}'
pub const IF_VMODE_CODE: i32 = 5;
/// §487 `if_void_code`: `.{ifvoid}'
pub const IF_VOID_CODE: i32 = 9;
/// §487 `ifx_code`: `.{ifx}'
pub const IFX_CODE: i32 = 12;
/// §489 `else_code`: code for .{else}
pub const ELSE_CODE: i32 = 3;
/// §489 `fi_code`: code for .{fi}
pub const FI_CODE: i32 = 2;
/// §489 `if_code`: code for .{if...} being evaluated
pub const IF_CODE: i32 = 1;
/// §489 `if_node_size`: number of words in stack entry for conditionals
pub const IF_NODE_SIZE: i32 = 2;
/// §489 `or_code`: code for .{or}
pub const OR_CODE: i32 = 4;

impl Globals {
    /// §494 `pass_text` — `procedure pass_text;`
    pub fn pass_text(&mut self) {
        self.unported(494)
    }

    /// §497 `change_if_limit` — `procedure change_if_limit(l:small_number;p:pointer);`
    pub fn change_if_limit(&mut self, l: i32, p: i32) {
        let _ = (l, p);
        self.unported(497)
    }

    /// §498 `conditional` — `procedure conditional;`
    pub fn conditional(&mut self) {
        self.unported(498)
    }
}

impl Globals {
    crate::mem_field!(
        /// §489 `if_line_field(#)==mem[#+1].int`: line where a conditional began.
        if_line_field, set_if_line_field, int, set_int, 1
    );
}
