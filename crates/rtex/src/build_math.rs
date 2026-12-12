//! [48] Building math lists (tex.web §1136–§1207).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1178 `above_code`: `.{above}'
pub const ABOVE_CODE: i32 = 0;
/// §1178 `atop_code`: `.{atop}'
pub const ATOP_CODE: i32 = 2;
/// §1178 `delimited_code`: `.{abovewithdelims}', etc.
pub const DELIMITED_CODE: i32 = 3;
/// §1178 `over_code`: `.{over}'
pub const OVER_CODE: i32 = 1;

impl Globals {
    /// §1136 `push_math` — `procedure push_math(c:group_code);`
    pub fn push_math(&mut self, c: i32) {
        let _ = (c,);
        self.unported(1136)
    }

    /// §1138 `init_math` — `procedure init_math;`
    pub fn init_math(&mut self) {
        self.unported(1138)
    }

    /// §1142 `start_eq_no` — `procedure start_eq_no;`
    pub fn start_eq_no(&mut self) {
        self.unported(1142)
    }

    /// §1151 `scan_math` — `procedure scan_math(p:pointer);`
    pub fn scan_math(&mut self, p: i32) {
        let _ = (p,);
        self.unported(1151)
    }

    /// §1155 `set_math_char` — `procedure set_math_char(c:integer);`
    pub fn set_math_char(&mut self, c: i32) {
        let _ = (c,);
        self.unported(1155)
    }

    /// §1159 `math_limit_switch` — `procedure math_limit_switch;`
    pub fn math_limit_switch(&mut self) {
        self.unported(1159)
    }

    /// §1160 `scan_delimiter` — `procedure scan_delimiter(p:pointer;r:boolean);`
    pub fn scan_delimiter(&mut self, p: i32, r: bool) {
        let _ = (p, r);
        self.unported(1160)
    }

    /// §1163 `math_radical` — `procedure math_radical;`
    pub fn math_radical(&mut self) {
        self.unported(1163)
    }

    /// §1165 `math_ac` — `procedure math_ac;`
    pub fn math_ac(&mut self) {
        self.unported(1165)
    }

    /// §1172 `append_choices` — `procedure append_choices;`
    pub fn append_choices(&mut self) {
        self.unported(1172)
    }

    /// §1174 `build_choices` — `procedure build_choices;`
    pub fn build_choices(&mut self) {
        self.unported(1174)
    }

    /// §1176 `sub_sup` — `procedure sub_sup;`
    pub fn sub_sup(&mut self) {
        self.unported(1176)
    }

    /// §1181 `math_fraction` — `procedure math_fraction;`
    pub fn math_fraction(&mut self) {
        self.unported(1181)
    }

    /// §1184 `fin_mlist` — `function fin_mlist(p:pointer):pointer;`
    pub fn fin_mlist(&mut self, p: i32) -> i32 {
        let _ = (p,);
        self.unported(1184)
    }

    /// §1191 `math_left_right` — `procedure math_left_right;`
    pub fn math_left_right(&mut self) {
        self.unported(1191)
    }

    /// §1194 `after_math` — `procedure after_math;`
    pub fn after_math(&mut self) {
        self.unported(1194)
    }

    /// §1200 `resume_after_display` — `procedure resume_after_display;`
    pub fn resume_after_display(&mut self) {
        self.unported(1200)
    }
}
