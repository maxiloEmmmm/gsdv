//! [53a] e-TeX general token lists: `scan_general_text`, `\showtokens`,
//! `\unexpanded`, `\detokenize` (etex.web §1413–§1419).
//!
//! `Handle \unexpanded or \detokenize and return` (§1419) is spliced into
//! `the_toks` (build_tokens), `Cases for show_whatever` into
//! `show_whatever` (mode_indep).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1415 `show_tokens=5`: `\showtokens`, must be odd (also the modifier
/// of `\detokenize`, §1417).
pub const SHOW_TOKENS: i32 = 5;

impl Globals {
    /// §1414 `scan_general_text`: like `scan_toks(false,false)` but
    /// callable from `expand`; the list starts at `link(temp_head)` and
    /// ends at `cur_val` (`cur_val=temp_head` for an empty list).
    /// Example: `{a{b}c}` -> tokens `a{b}c`, `cur_val` at `c`.
    pub fn scan_general_text(&mut self) {
        self.unported(1414)
    }
}
