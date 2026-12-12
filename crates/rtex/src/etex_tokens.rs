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
        let s = self.scanner_status; // to save scanner_status
        let w = self.warning_index; // to save warning_index
        let d = self.def_ref; // to save def_ref
        self.scanner_status = ABSORBING;
        self.warning_index = self.cur_cs;
        self.def_ref = self.get_avail();
        self.set_token_ref_count(self.def_ref, NULL);
        let mut p = self.def_ref; // tail of the token list being built
        self.scan_left_brace(); // remove the compulsory left brace
        let mut unbalance = 1; // number of unmatched left braces
        loop {
            self.get_token();
            if self.cur_tok < RIGHT_BRACE_LIMIT {
                if self.cur_cmd < RIGHT_BRACE {
                    unbalance += 1;
                } else {
                    unbalance -= 1;
                    if unbalance == 0 {
                        break; // goto found
                    }
                }
            }
            p = self.store_new_token(p, self.cur_tok);
        }
        // found:
        let q = self.link(self.def_ref);
        self.free_avail(self.def_ref); // discard reference count
        if q == NULL {
            self.cur_val = TEMP_HEAD;
        } else {
            self.cur_val = p;
        }
        self.set_link(TEMP_HEAD, q);
        self.scanner_status = s;
        self.warning_index = w;
        self.def_ref = d;
    }
}
