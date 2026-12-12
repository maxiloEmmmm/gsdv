//! [49] Mode-independent processing (tex.web §1208–§1298).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1222 `char_def_code`: `shorthand_def` for .{chardef}
pub const CHAR_DEF_CODE: i32 = 0;
/// §1222 `count_def_code`: `shorthand_def` for .{countdef}
pub const COUNT_DEF_CODE: i32 = 2;
/// §1222 `dimen_def_code`: `shorthand_def` for .{dimendef}
pub const DIMEN_DEF_CODE: i32 = 3;
/// §1222 `math_char_def_code`: `shorthand_def` for .{mathchardef}
pub const MATH_CHAR_DEF_CODE: i32 = 1;
/// §1222 `mu_skip_def_code`: `shorthand_def` for .{muskipdef}
pub const MU_SKIP_DEF_CODE: i32 = 5;
/// §1222 `skip_def_code`: `shorthand_def` for .{skipdef}
pub const SKIP_DEF_CODE: i32 = 4;
/// §1222 `toks_def_code`: `shorthand_def` for .{toksdef}
pub const TOKS_DEF_CODE: i32 = 6;
/// §1291 `show_box_code`: .{showbox}
pub const SHOW_BOX_CODE: i32 = 1;
/// §1291 `show_code`: .{show}
pub const SHOW_CODE: i32 = 0;
/// §1291 `show_lists_code`: .{showlists}
pub const SHOW_LISTS_CODE: i32 = 3;
/// §1291 `show_the_code`: .{showthe}
pub const SHOW_THE_CODE: i32 = 2;

impl Globals {
    /// §1211 `prefixed_command` — `procedure prefixed_command;`
    pub fn prefixed_command(&mut self) {
        self.unported(1211)
    }

    /// §1215 `get_r_token` — `procedure get_r_token;`
    pub fn get_r_token(&mut self) {
        self.unported(1215)
    }

    /// §1229 `trap_zero_glue` — `procedure trap_zero_glue;`
    pub fn trap_zero_glue(&mut self) {
        self.unported(1229)
    }

    /// §1236 `do_register_command` — `procedure do_register_command(a:small_number);`
    pub fn do_register_command(&mut self, a: i32) {
        let _ = (a,);
        self.unported(1236)
    }

    /// §1243 `alter_aux` — `procedure alter_aux;`
    pub fn alter_aux(&mut self) {
        self.unported(1243)
    }

    /// §1244 `alter_prev_graf` — `procedure alter_prev_graf;`
    pub fn alter_prev_graf(&mut self) {
        self.unported(1244)
    }

    /// §1245 `alter_page_so_far` — `procedure alter_page_so_far;`
    pub fn alter_page_so_far(&mut self) {
        self.unported(1245)
    }

    /// §1246 `alter_integer` — `procedure alter_integer;`
    pub fn alter_integer(&mut self) {
        self.unported(1246)
    }

    /// §1247 `alter_box_dimen` — `procedure alter_box_dimen;`
    pub fn alter_box_dimen(&mut self) {
        self.unported(1247)
    }

    /// §1257 `new_font` — `procedure new_font(a:small_number);`
    pub fn new_font(&mut self, a: i32) {
        let _ = (a,);
        self.unported(1257)
    }

    /// §1265 `new_interaction` — `procedure new_interaction;`
    pub fn new_interaction(&mut self) {
        self.unported(1265)
    }

    /// §1270 `do_assignments` — `procedure do_assignments;`
    pub fn do_assignments(&mut self) {
        self.unported(1270)
    }

    /// §1275 `open_or_close_in` — `procedure open_or_close_in;`
    pub fn open_or_close_in(&mut self) {
        self.unported(1275)
    }

    /// §1279 `issue_message` — `procedure issue_message;`
    pub fn issue_message(&mut self) {
        self.unported(1279)
    }

    /// §1284 `give_err_help` — `procedure give_err_help;`
    pub fn give_err_help(&mut self) {
        self.unported(1284)
    }

    /// §1288 `shift_case` — `procedure shift_case;`
    pub fn shift_case(&mut self) {
        self.unported(1288)
    }

    /// §1293 `show_whatever` — `procedure show_whatever;`
    pub fn show_whatever(&mut self) {
        self.unported(1293)
    }
}
