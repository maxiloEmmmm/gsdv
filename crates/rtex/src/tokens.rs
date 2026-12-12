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
    /// §292 `show_token_list` — `procedure show_token_list(p,q:integer;l:integer);`
    pub fn show_token_list(&mut self, p: i32, q: i32, l: i32) {
        let _ = (p, q, l);
        self.unported(292)
    }

    /// §295 `token_show` — `procedure token_show(p:pointer);`
    pub fn token_show(&mut self, p: i32) {
        let _ = (p,);
        self.unported(295)
    }

    /// §296 `print_meaning` — `procedure print_meaning;`
    pub fn print_meaning(&mut self) {
        self.unported(296)
    }
}
