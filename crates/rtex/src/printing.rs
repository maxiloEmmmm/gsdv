//! [5] On-line and off-line printing (tex.web §54–§71).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §54 `log_only`: printing is destined for the transcript file only
pub const LOG_ONLY: i32 = 18;
/// §54 `max_selector`: highest selector setting
pub const MAX_SELECTOR: i32 = 21;
/// §54 `new_string`: printing is deflected to the string pool
pub const NEW_STRING: i32 = 21;
/// §54 `no_print`: `selector` setting that makes data disappear
pub const NO_PRINT: i32 = 16;
/// §54 `pseudo`: special `selector` setting for `show_context`
pub const PSEUDO: i32 = 20;
/// §54 `term_and_log`: normal `selector` setting
pub const TERM_AND_LOG: i32 = 19;
/// §54 `term_only`: printing is destined for the terminal only
pub const TERM_ONLY: i32 = 17;

impl Globals {
    /// §57 `print_ln` — `procedure print_ln;`
    pub fn print_ln(&mut self) {
        self.unported(57)
    }

    /// §58 `print_char` — `procedure print_char(s:ASCII_code);`
    pub fn print_char(&mut self, s: i32) {
        let _ = (s,);
        self.unported(58)
    }

    /// §59 `print` — `procedure print(s:integer);`
    pub fn print(&mut self, s: impl Into<PStr>) {
        let _ = (s,);
        self.unported(59)
    }

    /// §60 `slow_print` — `procedure slow_print(s:integer);`
    pub fn slow_print(&mut self, s: impl Into<PStr>) {
        let _ = (s,);
        self.unported(60)
    }

    /// §62 `print_nl` — `procedure print_nl(s:str_number);`
    pub fn print_nl(&mut self, s: impl Into<PStr>) {
        let _ = (s,);
        self.unported(62)
    }

    /// §63 `print_esc` — `procedure print_esc(s:str_number);`
    pub fn print_esc(&mut self, s: impl Into<PStr>) {
        let _ = (s,);
        self.unported(63)
    }

    /// §64 `print_the_digs` — `procedure print_the_digs(k:eight_bits);`
    pub fn print_the_digs(&mut self, k: i32) {
        let _ = (k,);
        self.unported(64)
    }

    /// §65 `print_int` — `procedure print_int(n:integer);`
    pub fn print_int(&mut self, n: i32) {
        let _ = (n,);
        self.unported(65)
    }

    /// §66 `print_two` — `procedure print_two(n:integer);`
    pub fn print_two(&mut self, n: i32) {
        let _ = (n,);
        self.unported(66)
    }

    /// §67 `print_hex` — `procedure print_hex(n:integer);`
    pub fn print_hex(&mut self, n: i32) {
        let _ = (n,);
        self.unported(67)
    }

    /// §69 `print_roman_int` — `procedure print_roman_int(n:integer);`
    pub fn print_roman_int(&mut self, n: i32) {
        let _ = (n,);
        self.unported(69)
    }

    /// §70 `print_current_string` — `procedure print_current_string;`
    pub fn print_current_string(&mut self) {
        self.unported(70)
    }

    /// §71 `term_input` — `procedure term_input;`
    pub fn term_input(&mut self) {
        self.unported(71)
    }
}
