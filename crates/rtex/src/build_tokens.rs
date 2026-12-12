//! [27] Building token lists (tex.web §464–§486).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §468 `font_name_code`: command code for .{fontname}
pub const FONT_NAME_CODE: i32 = 4;
/// §468 `job_name_code`: command code for .{jobname}
pub const JOB_NAME_CODE: i32 = 5;
/// §468 `meaning_code`: command code for .{meaning}
pub const MEANING_CODE: i32 = 3;
/// §468 `number_code`: command code for .{number}
pub const NUMBER_CODE: i32 = 0;
/// §468 `roman_numeral_code`: command code for .{romannumeral}
pub const ROMAN_NUMERAL_CODE: i32 = 1;
/// §468 `string_code`: command code for .{string}
pub const STRING_CODE: i32 = 2;
/// §480 `closed`: not open, or at end of file
pub const CLOSED: i32 = 2;
/// §480 `just_open`: newly opened, first line not yet read
pub const JUST_OPEN: i32 = 1;

impl Globals {
    /// §464 `str_toks` — `function str_toks(b:pool_pointer):pointer;`
    pub fn str_toks(&mut self, b: i32) -> i32 {
        let _ = (b,);
        self.unported(464)
    }

    /// §465 `the_toks` — `function the_toks:pointer;`
    pub fn the_toks(&mut self) -> i32 {
        self.unported(465)
    }

    /// §467 `ins_the_toks` — `procedure ins_the_toks;`
    pub fn ins_the_toks(&mut self) {
        self.unported(467)
    }

    /// §470 `conv_toks` — `procedure conv_toks;`
    pub fn conv_toks(&mut self) {
        self.unported(470)
    }

    /// §473 `scan_toks` — `function scan_toks(macro_def,xpand:boolean):pointer;`
    pub fn scan_toks(&mut self, macro_def: bool, xpand: bool) -> i32 {
        let _ = (macro_def, xpand);
        self.unported(473)
    }

    /// §482 `read_toks` — `procedure read_toks(n:integer;r:pointer);`
    pub fn read_toks(&mut self, n: i32, r: i32) {
        let _ = (n, r);
        self.unported(482)
    }
}
