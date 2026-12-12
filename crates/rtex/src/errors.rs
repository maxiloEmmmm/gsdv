//! [6] Reporting errors (tex.web §72–§98).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §73 `batch_mode`: omits all stops and omits terminal output
pub const BATCH_MODE: i32 = 0;
/// §73 `error_stop_mode`: stops at every opportunity to interact
pub const ERROR_STOP_MODE: i32 = 3;
/// §73 `nonstop_mode`: omits all stops
pub const NONSTOP_MODE: i32 = 1;
/// §73 `scroll_mode`: omits error stops
pub const SCROLL_MODE: i32 = 2;
/// §76 `error_message_issued`: `history` value when `error` has been called
pub const ERROR_MESSAGE_ISSUED: i32 = 2;
/// §76 `fatal_error_stop`: `history` value when termination was premature
pub const FATAL_ERROR_STOP: i32 = 3;
/// §76 `spotless`: `history` value when nothing has been amiss yet
pub const SPOTLESS: i32 = 0;
/// §76 `warning_issued`: `history` value when `begin_diagnostic` has been called
pub const WARNING_ISSUED: i32 = 1;

/// §6, §81 the non-local `goto end_of_TEX` / `goto final_end`.
///
/// tex.web leaves every active procedure with a Pascal `goto` to the outer
/// block. rtex unwinds with `std::panic::panic_any(JumpOut(label))`;
/// `main_program::tex_main` (§1332) catches it and continues at the label.
/// Example: `jump_out` -> `JumpOut(END_OF_TEX)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JumpOut(pub i32);

/// §6 `end_of_TEX`: go here to close files and terminate gracefully.
pub const END_OF_TEX: i32 = 9998;
/// §6 `final_end`: this label marks the ending of the program.
pub const FINAL_END: i32 = 9999;

impl Globals {
    /// rtex helper (not in tex.web): stops TeX with a fatal error naming
    /// the tex.web section `sec` whose code has not been ported yet.
    /// Example: `unported(1029)` -> `! Emergency stop` … `unported (§1029)`.
    pub fn unported(&mut self, sec: u32) -> ! {
        let _ = std::io::Write::flush(&mut std::io::stdout());
        eprintln!("! rtex: tex.web §{sec} has not been ported yet.");
        self.history = FATAL_ERROR_STOP;
        std::panic::panic_any(JumpOut(FINAL_END))
    }

    /// §81 `jump_out` — `procedure jump_out;`
    pub fn jump_out(&mut self) -> ! {
        self.unported(81)
    }

    /// §82 `error` — `procedure error;`
    pub fn error(&mut self) {
        self.unported(82)
    }

    /// §91 `int_error` — `procedure int_error(n:integer);`
    pub fn int_error(&mut self, n: i32) {
        let _ = (n,);
        self.unported(91)
    }

    /// §92 `normalize_selector` — `procedure normalize_selector;`
    pub fn normalize_selector(&mut self) {
        self.unported(92)
    }

    /// §93 `fatal_error` — `procedure fatal_error(s:str_number);`
    pub fn fatal_error(&mut self, s: &str) -> ! {
        let _ = (s,);
        self.unported(93)
    }

    /// §94 `overflow` — `procedure overflow(s:str_number;n:integer);`
    pub fn overflow(&mut self, s: &str, n: i32) -> ! {
        let _ = (s, n);
        self.unported(94)
    }

    /// §95 `confusion` — `procedure confusion(s:str_number);`
    pub fn confusion(&mut self, s: &str) -> ! {
        let _ = (s,);
        self.unported(95)
    }

    /// §98 `pause_for_instructions` — `procedure pause_for_instructions;`
    pub fn pause_for_instructions(&mut self) {
        self.unported(98)
    }
}
