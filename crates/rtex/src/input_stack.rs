//! [22] Input stacks and states (tex.web §300–§320).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §303 `mid_line`: `state` code when scanning a line of characters
pub const MID_LINE: i32 = 1;
/// §303 `new_line`: `state` code at start of line
pub const NEW_LINE: i32 = 3 + MAX_CHAR_CODE + MAX_CHAR_CODE;
/// §303 `skip_blanks`: `state` code when ignoring blanks
pub const SKIP_BLANKS: i32 = 2 + MAX_CHAR_CODE;
/// §305 `absorbing`: `scanner_status` when reading a balanced text
pub const ABSORBING: i32 = 5;
/// §305 `aligning`: `scanner_status` when reading an alignment preamble
pub const ALIGNING: i32 = 4;
/// §305 `defining`: `scanner_status` when reading a macro definition
pub const DEFINING: i32 = 2;
/// §305 `matching`: `scanner_status` when reading macro arguments
pub const MATCHING: i32 = 3;
/// §305 `skipping`: `scanner_status` when passing conditional text
pub const SKIPPING: i32 = 1;
/// §307 `backed_up`: `token_type` code for text to be reread
pub const BACKED_UP: i32 = 3;
/// §307 `every_cr_text`: `token_type` code for .{everycr}
pub const EVERY_CR_TEXT: i32 = 13;
/// §307 `every_display_text`: `token_type` code for .{everydisplay}
pub const EVERY_DISPLAY_TEXT: i32 = 9;
/// §307 `every_hbox_text`: `token_type` code for .{everyhbox}
pub const EVERY_HBOX_TEXT: i32 = 10;
/// §307 `every_job_text`: `token_type` code for .{everyjob}
pub const EVERY_JOB_TEXT: i32 = 12;
/// §307 `every_math_text`: `token_type` code for .{everymath}
pub const EVERY_MATH_TEXT: i32 = 8;
/// §307 `every_par_text`: `token_type` code for .{everypar}
pub const EVERY_PAR_TEXT: i32 = 7;
/// §307 `every_vbox_text`: `token_type` code for .{everyvbox}
pub const EVERY_VBOX_TEXT: i32 = 11;
/// §307 `inserted`: `token_type` code for inserted texts
pub const INSERTED: i32 = 4;
/// §307 `macro`: `token_type` code for defined control sequences
pub const MACRO: i32 = 5;
/// §307 `mark_text`: `token_type` code for .{topmark}, etc.
pub const MARK_TEXT: i32 = 14;
/// §307 `output_text`: `token_type` code for output routines
pub const OUTPUT_TEXT: i32 = 6;
/// §307 `parameter`: `token_type` code for parameter
pub const PARAMETER: i32 = 0;
/// §307 `token_list`: `state` code when scanning a token list
pub const TOKEN_LIST: i32 = 0;
/// §307 `u_template`: `token_type` code for <u_j> template
pub const U_TEMPLATE: i32 = 1;
/// §307 `v_template`: `token_type` code for <v_j> template
pub const V_TEMPLATE: i32 = 2;
/// §307 `write_text`: `token_type` code for .{write}
pub const WRITE_TEXT: i32 = 15;

impl Globals {
    /// §306 `runaway` — `procedure runaway;`
    pub fn runaway(&mut self) {
        self.unported(306)
    }

    /// §311 `show_context` — `procedure show_context;`
    pub fn show_context(&mut self) {
        self.unported(311)
    }
}
