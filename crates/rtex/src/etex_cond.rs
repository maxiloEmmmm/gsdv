//! [53a] e-TeX conditionals and protected macros: `\unless`,
//! `\ifdefined`, `\ifcsname`, `\iffontchar`, `\protected`
//! (etex.web §1497–§1507).
//!
//! The `Cases for conditional` (§1501–§1504) are spliced into
//! `conditional` (conditional.rs), `Negate a boolean conditional` (§1500)
//! into `expand` (expand.rs).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1497 `if_def_code=17`: `\ifdefined`.
pub const IF_DEF_CODE: i32 = 17;
/// §1497 `if_cs_code=18`: `\ifcsname`.
pub const IF_CS_CODE: i32 = 18;
/// §1497 `if_font_char_code=19`: `\iffontchar`.
pub const IF_FONT_CHAR_CODE: i32 = 19;

impl Globals {
    /// §1507 `get_x_or_protected`: like `get_x_token`, but protected
    /// macros are not expanded (used by `align_peek` and `fin_col`).
    /// Example: `\protected\def\p{}` then `\p` -> `cur_cmd=call`.
    pub fn get_x_or_protected(&mut self) {
        loop {
            self.get_token();
            if self.cur_cmd <= MAX_COMMAND {
                return;
            }
            if self.cur_cmd >= CALL
                && self.cur_cmd < END_TEMPLATE
                && self.info(self.link(self.cur_chr)) == PROTECTED_TOKEN
            {
                return;
            }
            self.expand();
        }
    }
}
