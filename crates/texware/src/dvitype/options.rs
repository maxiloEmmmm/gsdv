//! [6] Optional modes of output, dvitype.web §41–§56: `out_mode`, the
//! starting page, the terminal dialog that sets the options, and the
//! printout of the selected options.
//!
//! System-dependent (§45–§47): `term_in` is standard input, read a line at
//! a time; `term_out` is standard error, so that the prompts stay out of
//! `output` (standard output, the `.typ` listing). The answers for the trip
//! test (tripman.tex step 6) are the lines `2`, `*.*.*.*.*.*.*.*.*.*`, an
//! empty line, `7227/100` and an empty line.

use super::globals::Globals;
use super::intro::{BANNER, RANDOM_READING, TERMINAL_LINE_LENGTH};
use crate::pascal_io::{int, real};

/// §41 `errors_only`: minimal printing.
pub const ERRORS_ONLY: i32 = 0;
/// §41 `terse`: abbreviated output.
pub const TERSE: i32 = 1;
/// §41 `mnemonics_only`: medium-quantity output.
pub const MNEMONICS_ONLY: i32 = 2;
/// §41 `verbose`: detailed tracing.
pub const VERBOSE: i32 = 3;
/// §41 `the_works`: `verbose`, plus check of postamble.
pub const THE_WORKS: i32 = 4;

/// The ASCII code of a WEB one-character constant like `"*"`.
/// Example: `ch(b'*') -> 42`.
const fn ch(c: u8) -> i32 {
    c as i32
}

impl Globals {
    /// §44 `start_match`: does `count` match the starting page spec?
    /// Example: spec `1.*.-5`, counts `1 7 -5 …` -> `true`.
    pub fn start_match(&self) -> bool {
        let mut matched = true; // does everything match so far?
        for k in 0..=self.start_vals {
            if self.start_there[k] && self.start_count[k] != self.count[k] {
                matched = false;
            }
        }
        matched
    }

    /// §46 `update_terminal`: empties the terminal output buffer.
    /// Example: before waiting for an answer.
    pub fn update_terminal(&mut self) {
        self.term_out.flush();
    }

    /// §47 `input_ln`: one line from the terminal into `buffer` (ASCII via
    /// `xord`), always followed by a blank.
    /// Example: typing `7227/100` -> `buffer = "7227/100 "`.
    pub fn input_ln(&mut self) {
        self.update_terminal();
        // reset(term_in): the terminal is already open
        if self.term_in.eoln() {
            self.term_in.read_ln();
        }
        let mut k = 0;
        while k < TERMINAL_LINE_LENGTH && !self.term_in.eoln() {
            let c = self.term_in.get();
            self.buffer[k] = self.xord[c as i32];
            k += 1;
        }
        self.buffer[k] = ch(b' ');
    }

    /// §49 `get_integer`: a possibly signed decimal integer at `buf_ptr`
    /// (0 if none).
    /// Example: buffer `-5.` -> -5, `buf_ptr` at `.`.
    pub fn get_integer(&mut self) -> i32 {
        let negative = if self.buffer[self.buf_ptr] == ch(b'-') {
            self.buf_ptr += 1;
            true
        } else {
            false
        };
        let mut x: i32 = 0; // accumulates the value
        while self.buffer[self.buf_ptr] >= ch(b'0') && self.buffer[self.buf_ptr] <= ch(b'9') {
            x = 10 * x + self.buffer[self.buf_ptr] - ch(b'0');
            self.buf_ptr += 1;
        }
        if negative { -x } else { x }
    }

    /// `write(term_out, s)`.
    /// Example: a prompt.
    fn term_print(&mut self, s: &str) {
        self.term_out.print(s);
    }

    /// `write_ln(term_out, s)`.
    /// Example: a help line.
    fn term_print_ln(&mut self, s: &str) {
        self.term_out.print_ln(s);
    }

    /// §50 `dialog`: asks for the options (§51–§55), then prints them
    /// (§56). The labels 1..5 are the `loop`s that ask again.
    /// Example: answers `2`, `*.*`, ``, `7227/100`, `` -> mnemonics, one
    /// point per pixel.
    pub fn dialog(&mut self) {
        // rewrite(term_out): the terminal is already open
        self.term_print_ln(BANNER);
        // §51 Determine the desired out_mode
        loop {
            self.term_print("Output level (default=4, ? for help): ");
            self.out_mode = THE_WORKS;
            self.input_ln();
            if self.buffer[0] != ch(b' ') {
                if self.buffer[0] >= ch(b'0') && self.buffer[0] <= ch(b'4') {
                    self.out_mode = self.buffer[0] - ch(b'0');
                } else {
                    self.term_print("Type 4 for complete listing,");
                    self.term_print(" 0 for errors and fonts only,");
                    self.term_print_ln(" 1 or 2 or 3 for something in between.");
                    continue;
                }
            }
            break;
        }
        // §52 Determine the desired start_count values
        'ask_start: loop {
            self.term_print("Starting page (default=*): ");
            self.start_vals = 0;
            self.start_there[0] = false;
            self.input_ln();
            self.buf_ptr = 0;
            let mut k = 0;
            if self.buffer[0] != ch(b' ') {
                loop {
                    if self.buffer[self.buf_ptr] == ch(b'*') {
                        self.start_there[k] = false;
                        self.buf_ptr += 1;
                    } else {
                        self.start_there[k] = true;
                        self.start_count[k] = self.get_integer();
                    }
                    if k < 9 && self.buffer[self.buf_ptr] == ch(b'.') {
                        k += 1;
                        self.buf_ptr += 1;
                    } else if self.buffer[self.buf_ptr] == ch(b' ') {
                        self.start_vals = k;
                    } else {
                        self.term_print("Type, e.g., 1.*.-5 to specify the ");
                        self.term_print_ln("first page with \\count0=1, \\count2=-5.");
                        continue 'ask_start;
                    }
                    if self.start_vals == k {
                        break;
                    }
                }
            }
            break;
        }
        // §53 Determine the desired max_pages
        loop {
            self.term_print("Maximum number of pages (default=1000000): ");
            self.max_pages = 1000000;
            self.input_ln();
            self.buf_ptr = 0;
            if self.buffer[0] != ch(b' ') {
                self.max_pages = self.get_integer();
                if self.max_pages <= 0 {
                    self.term_print_ln("Please type a positive number.");
                    continue;
                }
            }
            break;
        }
        // §54 Determine the desired resolution
        loop {
            self.term_print("Assumed device resolution");
            self.term_print(" in pixels per inch (default=300/1): ");
            self.resolution = 300.0;
            self.input_ln();
            self.buf_ptr = 0;
            if self.buffer[0] != ch(b' ') {
                let k = self.get_integer();
                if k > 0
                    && self.buffer[self.buf_ptr] == ch(b'/')
                    && self.buffer[self.buf_ptr + 1] > ch(b'0')
                    && self.buffer[self.buf_ptr + 1] <= ch(b'9')
                {
                    self.buf_ptr += 1;
                    self.resolution = k as f64 / self.get_integer() as f64;
                } else {
                    self.term_print("Type a ratio of positive integers;");
                    self.term_print_ln(" (1 pixel per mm would be 254/10).");
                    continue;
                }
            }
            break;
        }
        // §55 Determine the desired new_mag
        loop {
            self.term_print("New magnification (default=0 to keep the old one): ");
            self.new_mag = 0;
            self.input_ln();
            self.buf_ptr = 0;
            if self.buffer[0] != ch(b' ') {
                if self.buffer[0] >= ch(b'0') && self.buffer[0] <= ch(b'9') {
                    self.new_mag = self.get_integer();
                } else {
                    self.term_print("Type a positive integer to override ");
                    self.term_print_ln("the magnification in the DVI file.");
                    continue;
                }
            }
            break;
        }
        self.print_all_the_selected_options();
    }

    /// §56 `Print all the selected options`.
    /// Example: `Output level = 2 (mnemonics)`.
    fn print_all_the_selected_options(&mut self) {
        self.print_ln("Options selected:");
        self.print("  Starting page = ");
        for k in 0..=self.start_vals {
            if self.start_there[k] {
                let s = int(self.start_count[k] as i64, 1);
                self.print(&s);
            } else {
                self.print("*");
            }
            if k < self.start_vals {
                self.print(".");
            } else {
                self.print_ln(" ");
            }
        }
        let s = int(self.max_pages as i64, 1);
        self.print_ln(&format!("  Maximum number of pages = {s}"));
        let s = int(self.out_mode as i64, 1);
        self.print(&format!("  Output level = {s}"));
        match self.out_mode {
            ERRORS_ONLY => self.print_ln(" (showing bops, fonts, and error messages only)"),
            TERSE => self.print_ln(" (terse)"),
            MNEMONICS_ONLY => self.print_ln(" (mnemonics)"),
            VERBOSE => self.print_ln(" (verbose)"),
            THE_WORKS => {
                if RANDOM_READING {
                    self.print_ln(" (the works)");
                } else {
                    self.out_mode = VERBOSE;
                    self.print_ln(" (the works: same as level 3 in this DVItype)");
                }
            }
            _ => {}
        }
        let r = real(self.resolution, 12, 8);
        self.print_ln(&format!("  Resolution = {r} pixels per inch"));
        if self.new_mag > 0 {
            let m = real(self.new_mag as f64 / 1000.0, 8, 3);
            self.print_ln(&format!("  New magnification factor = {m}"));
        }
    }
}
