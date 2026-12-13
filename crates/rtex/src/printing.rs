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

/// §69 the "mysterious" string `"m2d5c2l5x2v5i"` of `print_roman_int`.
const ROMAN: &[u8] = b"m2d5c2l5x2v5i";

impl Globals {
    /// §56 `wterm(#)`: write raw bytes to the terminal.
    #[inline]
    pub fn wterm(&mut self, s: &[u8]) {
        self.term_out.write(s);
    }
    /// §56 `wterm_ln(#)`: write bytes and end the terminal line.
    #[inline]
    pub fn wterm_ln(&mut self, s: &[u8]) {
        self.term_out.write(s);
        self.term_out.write_ln();
    }
    /// §56 `wterm_cr`: end the terminal line.
    #[inline]
    pub fn wterm_cr(&mut self) {
        self.term_out.write_ln();
    }
    /// §56 `wlog(#)`: write raw bytes to the log file.
    #[inline]
    pub fn wlog(&mut self, s: &[u8]) {
        self.log_file.write(s);
    }
    /// §56 `wlog_ln(#)`: write bytes and end the log line.
    #[inline]
    pub fn wlog_ln(&mut self, s: &[u8]) {
        self.log_file.write(s);
        self.log_file.write_ln();
    }
    /// §56 `wlog_cr`: end the log line.
    #[inline]
    pub fn wlog_cr(&mut self) {
        self.log_file.write_ln();
    }
    /// §34 `update_terminal`: empty the terminal output buffer.
    #[inline]
    pub fn update_terminal(&mut self) {
        self.term_out.flush();
    }

    /// §57 `print_ln`: prints an end-of-line (`tally` is not affected).
    /// Example: `selector=term_and_log` -> newline on both, offsets 0.
    pub fn print_ln(&mut self) {
        match self.selector {
            TERM_AND_LOG => {
                self.wterm_cr();
                self.wlog_cr();
                self.term_offset = 0;
                self.file_offset = 0;
            }
            LOG_ONLY => {
                self.wlog_cr();
                self.file_offset = 0;
            }
            TERM_ONLY => {
                self.wterm_cr();
                self.term_offset = 0;
            }
            NO_PRINT | PSEUDO | NEW_STRING => {}
            s => self.write_file[s].write_ln(),
        }
    }

    /// §58 `print_char`: prints a single character.
    /// Example: `print_char(65)` -> `A`, wrapping at `max_print_line`.
    pub fn print_char(&mut self, s: i32) {
        // §244 Character s is the current new-line character
        if s == self.new_line_char() && self.selector < PSEUDO {
            self.capture_error_char(b'\n'); // host error record
            self.print_ln();
            return;
        }
        self.capture_error_char(s as u8); // host error record
        let ch = [self.xchr[s]];
        match self.selector {
            TERM_AND_LOG => {
                self.wterm(&ch);
                self.wlog(&ch);
                self.term_offset += 1;
                self.file_offset += 1;
                if self.term_offset == MAX_PRINT_LINE {
                    self.wterm_cr();
                    self.term_offset = 0;
                }
                if self.file_offset == MAX_PRINT_LINE {
                    self.wlog_cr();
                    self.file_offset = 0;
                }
            }
            LOG_ONLY => {
                self.wlog(&ch);
                self.file_offset += 1;
                if self.file_offset == MAX_PRINT_LINE {
                    self.print_ln();
                }
            }
            TERM_ONLY => {
                self.wterm(&ch);
                self.term_offset += 1;
                if self.term_offset == MAX_PRINT_LINE {
                    self.print_ln();
                }
            }
            NO_PRINT => {}
            PSEUDO => {
                if self.tally < self.trick_count {
                    self.trick_buf[self.tally % ERROR_LINE] = s;
                }
            }
            NEW_STRING => {
                if self.pool_ptr < POOL_SIZE {
                    self.append_char(s);
                }
            }
            sel => self.write_file[sel].write(&ch),
        }
        self.tally += 1;
    }

    /// §59 `print`: prints string `s` (a pool number or a WEB constant).
    /// Example: `print(13)` -> `^^M`; `print("abc")` -> `abc`.
    pub fn print(&mut self, s: impl Into<PStr>) {
        let s = match s.into() {
            PStr::Lit(t) => {
                for b in t.bytes() {
                    self.print_char(b as i32);
                }
                return;
            }
            PStr::Num(n) => n,
        };
        if s >= self.str_ptr || s < 0 {
            // "???": this can't happen
            self.print("???");
            return;
        } else if s < 256 {
            if self.selector > PSEUDO {
                self.print_char(s); // internal strings are not expanded
                return;
            }
            if s == self.new_line_char() && self.selector < PSEUDO {
                self.capture_error_char(b'\n'); // host error record
                self.print_ln();
                return;
            }
            // host error record: the character itself, not its ^^ form
            self.capture_error_char(s as u8);
            let capture = self.error_capture.take();
            let nl = self.new_line_char();
            self.set_new_line_char(-1); // temporarily disable new-line character
            let mut j = self.str_start[s];
            while j < self.str_start[s + 1] {
                self.print_char(self.str_pool[j] as i32);
                j += 1;
            }
            self.set_new_line_char(nl);
            self.error_capture = capture;
            return;
        }
        let mut j = self.str_start[s];
        while j < self.str_start[s + 1] {
            self.print_char(self.str_pool[j] as i32);
            j += 1;
        }
    }

    /// §60 `slow_print`: prints string `s`, expanding unprintable characters
    /// of control sequence names, file names and `\string`-made strings.
    /// Example: a file name containing `^^I` prints as `^^I`.
    pub fn slow_print(&mut self, s: impl Into<PStr>) {
        match s.into() {
            PStr::Lit(t) => self.print(PStr::Lit(t)),
            PStr::Num(s) => {
                if s >= self.str_ptr || s < 256 {
                    self.print(s);
                } else {
                    let mut j = self.str_start[s];
                    while j < self.str_start[s + 1] {
                        self.print(self.str_pool[j] as i32);
                        j += 1;
                    }
                }
            }
        }
    }

    /// §62 `print_nl`: prints string `s` at beginning of line.
    /// Example: after `abc` on the terminal, `print_nl("x")` -> `\nx`.
    pub fn print_nl(&mut self, s: impl Into<PStr>) {
        if (self.term_offset > 0 && self.selector % 2 == 1)
            || (self.file_offset > 0 && self.selector >= LOG_ONLY)
        {
            self.print_ln();
        }
        self.print(s);
    }

    /// §63 `print_esc`: prints escape character, then `s`.
    /// Example: `print_esc("par")` -> `\par` with `\escapechar=92`.
    pub fn print_esc(&mut self, s: impl Into<PStr>) {
        // §243 Set variable c to the current escape character
        let c = self.escape_char();
        if c >= 0 && c < 256 {
            self.print(c);
        }
        self.slow_print(s);
    }

    /// §64 `print_the_digs`: prints `dig[k-1]`…`dig[0]`.
    /// Example: `dig=[3,2,1]`, `k=3` -> `123`.
    pub fn print_the_digs(&mut self, mut k: i32) {
        while k > 0 {
            k -= 1;
            let d = self.dig[k as usize];
            if d < 10 {
                self.print_char(b'0' as i32 + d);
            } else {
                self.print_char(b'A' as i32 - 10 + d);
            }
        }
    }

    /// §65 `print_int`: prints an integer in decimal form.
    /// Example: `print_int(-2147483648)` -> `-2147483648`.
    pub fn print_int(&mut self, mut n: i32) {
        let mut k: i32 = 0;
        if n < 0 {
            self.print_char(b'-' as i32);
            if n > -100000000 {
                n = -n;
            } else {
                let mut m = -1 - n;
                n = m / 10;
                m = (m % 10) + 1;
                k = 1;
                if m < 10 {
                    self.dig[0] = m;
                } else {
                    self.dig[0] = 0;
                    n += 1;
                }
            }
        }
        loop {
            self.dig[k as usize] = n % 10;
            n /= 10;
            k += 1;
            if n == 0 {
                break;
            }
        }
        self.print_the_digs(k);
    }

    /// §66 `print_two`: prints two least significant digits.
    /// Example: `print_two(2024)` -> `24`.
    pub fn print_two(&mut self, n: i32) {
        let n = n.abs() % 100;
        self.print_char(b'0' as i32 + n / 10);
        self.print_char(b'0' as i32 + n % 10);
    }

    /// §67 `print_hex`: prints a nonnegative integer in hexadecimal form.
    /// Example: `print_hex(255)` -> `"FF`.
    pub fn print_hex(&mut self, mut n: i32) {
        let mut k = 0;
        self.print_char(b'"' as i32);
        loop {
            self.dig[k as usize] = n % 16;
            n /= 16;
            k += 1;
            if n == 0 {
                break;
            }
        }
        self.print_the_digs(k);
    }

    /// §69 `print_roman_int`: prints roman numerals (lowercase).
    /// Example: `print_roman_int(1984)` -> `mcmlxxxiv`.
    pub fn print_roman_int(&mut self, mut n: i32) {
        let digit = |j: usize| (ROMAN[j] - b'0') as i32;
        let mut j: usize = 0;
        let mut v: i32 = 1000;
        loop {
            while n >= v {
                self.print_char(ROMAN[j] as i32);
                n -= v;
            }
            if n <= 0 {
                return; // nonpositive input produces no output
            }
            let mut k = j + 2;
            let mut u = v / digit(k - 1);
            if ROMAN[k - 1] == b'2' {
                k += 2;
                u /= digit(k - 1);
            }
            if n + u >= v {
                self.print_char(ROMAN[k] as i32);
                n += u;
            } else {
                j += 2;
                v /= digit(j - 1);
            }
        }
    }

    /// §70 `print_current_string`: prints a yet-unmade string.
    /// Example: pool holds `"ab"` after `str_start[str_ptr]` -> `ab`.
    pub fn print_current_string(&mut self) {
        let mut j = self.str_start[self.str_ptr];
        while j < self.pool_ptr {
            self.print_char(self.str_pool[j] as i32);
            j += 1;
        }
    }

    /// §71 `prompt_input(#)`: prints a string and gets a line of input.
    /// Example: `prompt_input("? ")`.
    pub fn prompt_input(&mut self, s: impl Into<PStr>) {
        self.print(s);
        self.term_input();
    }

    /// §71 `term_input`: gets a line from the terminal and echoes it.
    /// Example: user types `x` -> `buffer[first..last]="x"`, echo `x`.
    pub fn term_input(&mut self) {
        self.update_terminal(); // now the user sees the prompt for sure
        if !self.input_ln(InFile::TermIn, true) {
            self.fatal_error("End of file on the terminal!");
        }
        self.term_offset = 0; // the user's line ended with <return>
        self.selector -= 1; // prepare to echo the input
        if self.last != self.first {
            for k in self.first..self.last {
                self.print(self.buffer[k]);
            }
        }
        self.print_ln();
        self.selector += 1; // restore previous status
    }
}
