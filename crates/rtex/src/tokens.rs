//! [20] Token lists (tex.web §289–§296).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §289 `cs_token_flag`: amount added to the `eqtb` location in a
pub const CS_TOKEN_FLAG: i32 = 0o7777;
/// §289 `end_match_token`: 2^8cdot`end_match`
pub const END_MATCH_TOKEN: i32 = 0o7000;
/// §289 (etex.ch) `protected_token=@'7001`: `2^8*end_match+1`, the first
/// token of a `\protected` macro's parameter part
pub const PROTECTED_TOKEN: i32 = 0o7001;
/// §289 `left_brace_limit`: 2^8cdot(`left_brace`+1)
pub const LEFT_BRACE_LIMIT: i32 = 0o1000;
/// §289 `left_brace_token`: 2^8cdot`left_brace`
pub const LEFT_BRACE_TOKEN: i32 = 0o0400;
/// §289 `letter_token`: 2^8cdot`letter`
pub const LETTER_TOKEN: i32 = 0o5400;
/// §289 `match_token`: 2^8cdot`match`
pub const MATCH_TOKEN: i32 = 0o6400;
/// §289 `math_shift_token`: 2^8cdot`math_shift`
pub const MATH_SHIFT_TOKEN: i32 = 0o1400;
/// §289 `other_token`: 2^8cdot`other_char`
pub const OTHER_TOKEN: i32 = 0o6000;
/// §289 `out_param_token`: 2^8cdot`out_param`
pub const OUT_PARAM_TOKEN: i32 = 0o2400;
/// §289 `right_brace_limit`: 2^8cdot(`right_brace`+1)
pub const RIGHT_BRACE_LIMIT: i32 = 0o1400;
/// §289 `right_brace_token`: 2^8cdot`right_brace`
pub const RIGHT_BRACE_TOKEN: i32 = 0o1000;
/// §289 `space_token`: 2^8cdot`spacer`+`" "`
pub const SPACE_TOKEN: i32 = 0o5040;
/// §289 `tab_token`: 2^8cdot`tab_mark`
pub const TAB_TOKEN: i32 = 0o2000;

impl Globals {
    /// §292 `show_token_list`: prints a symbolic form of the token list
    /// that starts at `p`, at most about `l` characters; `q` marks the
    /// place for `show_context`'s "magic computation".
    /// Example: list `a#1` -> `a#1`, with `#` learned from `match` tokens.
    pub fn show_token_list(&mut self, mut p: i32, q: i32, l: i32) {
        let mut match_chr = b'#' as i32; // character used in a `match'
        let mut n = b'0' as i32; // the highest parameter number, as an ASCII digit
        self.tally = 0;
        while p != NULL && self.tally < l {
            if p == q {
                // §320 Do magic computation
                self.set_trick_count();
            }
            // §293 Display token p, and return if there are problems
            if p < self.hi_mem_min || p > self.mem_end {
                self.print_esc("CLOBBERED.");
                return;
            }
            if self.info(p) >= CS_TOKEN_FLAG {
                self.print_cs(self.info(p) - CS_TOKEN_FLAG);
            } else {
                let m = self.info(p) / 0o400;
                let c = self.info(p) % 0o400;
                if self.info(p) < 0 {
                    self.print_esc("BAD.");
                } else {
                    // §294 Display the token (m,c)
                    match m {
                        LEFT_BRACE | RIGHT_BRACE | MATH_SHIFT | TAB_MARK | SUP_MARK | SUB_MARK
                        | SPACER | LETTER | OTHER_CHAR => self.print(c),
                        MAC_PARAM => {
                            self.print(c);
                            self.print(c);
                        }
                        OUT_PARAM => {
                            self.print(match_chr);
                            if c <= 9 {
                                self.print_char(c + b'0' as i32);
                            } else {
                                self.print_char(b'!' as i32);
                                return;
                            }
                        }
                        MATCH => {
                            match_chr = c;
                            self.print(c);
                            n += 1;
                            self.print_char(n);
                            if n > b'9' as i32 {
                                return;
                            }
                        }
                        END_MATCH => {
                            if c == 0 {
                                // etex.ch: protected_token prints nothing
                                self.print("->");
                            }
                        }
                        _ => self.print_esc("BAD."),
                    }
                }
            }
            p = self.link(p);
        }
        if p != NULL {
            self.print_esc("ETC.");
        }
    }

    /// §295 `token_show`: displays a token list given a pointer to its
    /// reference count. Example: a macro body -> `#1->x#1`.
    pub fn token_show(&mut self, p: i32) {
        if p != NULL {
            self.show_token_list(self.link(p), NULL, 10000000);
        }
    }

    /// §296 `print_meaning`: displays `cur_cmd` and `cur_chr` symbolically,
    /// with the token list of a macro or mark.
    /// Example: `\def\a#1{x#1}` -> `macro:#1->x#1`.
    pub fn print_meaning(&mut self) {
        self.print_cmd_chr(self.cur_cmd, self.cur_chr);
        if self.cur_cmd >= CALL {
            self.print_char(b':' as i32);
            self.print_ln();
            self.token_show(self.cur_chr);
        } else if (self.cur_cmd == TOP_BOT_MARK) && (self.cur_chr < MARKS_CODE) {
            // etex.ch
            self.print_char(b':' as i32);
            self.print_ln();
            self.token_show(self.cur_mark[self.cur_chr as usize]);
        }
    }
}
