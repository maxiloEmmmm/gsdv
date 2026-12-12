//! [26] Basic scanning subroutines (tex.web §402–§463).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §410 `dimen_val`: dimension values
pub const DIMEN_VAL: i32 = 1;
/// §410 `glue_val`: glue specifications
pub const GLUE_VAL: i32 = 2;
/// §410 `ident_val`: font identifier
pub const IDENT_VAL: i32 = 4;
/// §410 `int_val`: integer values
pub const INT_VAL: i32 = 0;
/// §410 `mu_val`: math glue specifications
pub const MU_VAL: i32 = 3;
/// §410 `tok_val`: token lists
pub const TOK_VAL: i32 = 5;
/// §416 `badness_code`: code for .{badness}
pub const BADNESS_CODE: i32 = GLUE_VAL + 2;
/// §416 `input_line_no_code`: code for .{inputlineno}
pub const INPUT_LINE_NO_CODE: i32 = GLUE_VAL + 1;
/// §421 `max_dimen`: 2^{30}-1
pub const MAX_DIMEN: i32 = 0o7777777777;
/// §438 `alpha_token`: reverse apostrophe, precedes alpha constants
pub const ALPHA_TOKEN: i32 = OTHER_TOKEN + (b'`' as i32);
/// §438 `continental_point_token`: decimal point, Eurostyle
pub const CONTINENTAL_POINT_TOKEN: i32 = OTHER_TOKEN + (b',' as i32);
/// §438 `hex_token`: double quote, indicates a hex constant
pub const HEX_TOKEN: i32 = OTHER_TOKEN + b'"' as i32;
/// §438 `octal_token`: apostrophe, indicates an octal constant
pub const OCTAL_TOKEN: i32 = OTHER_TOKEN + (b'\'' as i32);
/// §438 `point_token`: decimal point
pub const POINT_TOKEN: i32 = OTHER_TOKEN + (b'.' as i32);
/// §445 `A_token`: the smallest special hex digit
pub const A_TOKEN: i32 = LETTER_TOKEN + (b'A' as i32);
/// §445 `infinity`: the largest positive value that TeX knows
pub const INFINITY: i32 = 0o17777777777;
/// §445 `other_A_token`: special hex digit of type `other_char`
pub const OTHER_A_TOKEN: i32 = OTHER_TOKEN + (b'A' as i32);
/// §445 `zero_token`: zero, the smallest digit
pub const ZERO_TOKEN: i32 = OTHER_TOKEN + (b'0' as i32);
/// §463 `default_rule`: 0.4thinspace pt
pub const DEFAULT_RULE: i32 = 26214;

impl Globals {
    /// §403 `scan_left_brace` — `procedure scan_left_brace;`
    pub fn scan_left_brace(&mut self) {
        self.unported(403)
    }

    /// §405 `scan_optional_equals` — `procedure scan_optional_equals;`
    pub fn scan_optional_equals(&mut self) {
        self.unported(405)
    }

    /// §407 `scan_keyword` — `function scan_keyword(s:str_number):boolean;`
    pub fn scan_keyword(&mut self, s: impl Into<PStr>) -> bool {
        let _ = (s,);
        self.unported(407)
    }

    /// §408 `mu_error` — `procedure mu_error;`
    pub fn mu_error(&mut self) {
        self.unported(408)
    }

    /// §413 `scan_something_internal` — `procedure scan_something_internal(level:small_number;negative:boolean);`
    pub fn scan_something_internal(&mut self, level: i32, negative: bool) {
        let _ = (level, negative);
        self.unported(413)
    }

    /// §433 `scan_eight_bit_int` — `procedure scan_eight_bit_int;`
    pub fn scan_eight_bit_int(&mut self) {
        self.unported(433)
    }

    /// §434 `scan_char_num` — `procedure scan_char_num;`
    pub fn scan_char_num(&mut self) {
        self.unported(434)
    }

    /// §435 `scan_four_bit_int` — `procedure scan_four_bit_int;`
    pub fn scan_four_bit_int(&mut self) {
        self.unported(435)
    }

    /// §436 `scan_fifteen_bit_int` — `procedure scan_fifteen_bit_int;`
    pub fn scan_fifteen_bit_int(&mut self) {
        self.unported(436)
    }

    /// §437 `scan_twenty_seven_bit_int` — `procedure scan_twenty_seven_bit_int;`
    pub fn scan_twenty_seven_bit_int(&mut self) {
        self.unported(437)
    }

    /// §440 `scan_int` — `procedure scan_int;`
    pub fn scan_int(&mut self) {
        self.unported(440)
    }

    /// §448 `scan_dimen` — `procedure scan_dimen(mu,inf,shortcut:boolean);`
    pub fn scan_dimen(&mut self, mu: bool, inf: bool, shortcut: bool) {
        let _ = (mu, inf, shortcut);
        self.unported(448)
    }

    /// §461 `scan_glue` — `procedure scan_glue(level:small_number);`
    pub fn scan_glue(&mut self, level: i32) {
        let _ = (level,);
        self.unported(461)
    }

    /// §463 `scan_rule_spec` — `function scan_rule_spec:pointer;`
    pub fn scan_rule_spec(&mut self) -> i32 {
        self.unported(463)
    }
}
