//! [3] Basic input routines, pltotf.web §17–§29: character conversion
//! (`xord`), the line buffer, indentation checking, and error display.

use super::globals::Globals;
use super::intro::BUF_SIZE;
use crate::pascal_io::int;

/// §18 `first_ord`: ordinal number of the smallest element of `char`.
pub const FIRST_ORD: i32 = 0;
/// §18 `last_ord`: ordinal number of the largest element of `char`.
pub const LAST_ORD: i32 = 127;
/// §20 `invalid_code`: code deserving an error message.
pub const INVALID_CODE: i32 = 0o177;

impl Globals {
    /// §20 `Set initial values` for `xord`: every `char` maps to
    /// `invalid_code` except the visible ASCII characters `' '..'~'`, which
    /// §20 lists one by one and map to themselves. System-dependent: bytes
    /// 128..255 (beyond `last_ord`) are invalid as well.
    /// Example: `xord[b'A'] -> 65`, `xord[9] -> 0o177`.
    pub fn init_xord(&mut self) {
        for k in FIRST_ORD..=255 {
            self.xord[k] = INVALID_CODE;
        }
        for k in b' '..=b'~' {
            self.xord[k as i32] = k as i32;
        }
    }

    /// §27 `err_print(#)`: an error message followed by the context.
    /// Example: `err_print("Extra right parenthesis")` -> the message,
    /// ` (line 3).` and two context lines.
    pub fn err_print(&mut self, msg: &str) {
        if self.chars_on_line > 0 {
            self.print_ln(" ");
        }
        self.print(msg);
        self.show_error_context();
    }

    /// §27 `show_error_context`: prints the current scanner location as two
    /// lines, split at `loc`.
    /// Example: buffer `(FOO BAR)` with `loc=4` -> `(FOO` / `     BAR)`.
    pub fn show_error_context(&mut self) {
        let line = self.line;
        self.print_ln(&format!(" (line {}).", int(line as i64, 1)));
        if !self.left_ln {
            self.print("...");
        }
        for k in 1..=self.loc {
            let b = self.buffer[k];
            self.output.print_bytes(&[b]); // the characters already scanned
        }
        self.print_ln(" ");
        if !self.left_ln {
            self.print("   ");
        }
        for _ in 1..=self.loc {
            self.print(" "); // space out the second line
        }
        for k in self.loc + 1..=self.limit {
            let b = self.buffer[k];
            self.output.print_bytes(&[b]); // the characters yet unseen
        }
        if self.right_ln {
            self.print_ln(" ");
        } else {
            self.print_ln("...");
        }
        self.chars_on_line = 0;
    }

    /// §28 `fill_buffer`: reads the next piece of a line into `buffer`; at
    /// the end of the file it supplies an endless series of `)`.
    /// Example: line `   (CHARWD R 1)` at level 1 -> `limit=15`, `loc=3`.
    pub fn fill_buffer(&mut self) {
        self.left_ln = self.right_ln;
        self.limit = 0;
        self.loc = 0;
        if self.left_ln {
            if self.line > 0 {
                self.pl_file.read_ln();
            }
            self.line += 1;
        }
        if self.pl_file.eof() {
            self.limit = 1;
            self.buffer[1] = b')';
            self.right_ln = false;
            self.input_has_ended = true;
        } else {
            while self.limit < BUF_SIZE - 2 && !self.pl_file.eoln() {
                self.limit += 1;
                let ch = self.pl_file.read_char();
                self.buffer[self.limit] = ch;
            }
            self.buffer[self.limit + 1] = b' ';
            self.right_ln = self.pl_file.eoln();
            if self.right_ln {
                self.limit += 1;
                self.buffer[self.limit + 1] = b' ';
            }
            if self.left_ln {
                self.set_loc_and_check_indentation();
            }
        }
    }

    /// §29 `bad_indent(#)`: reports an indentation error only after ten
    /// consistent lines, then forgets the indentation constant.
    /// Example: the first indented line at level 0 of a file -> no message.
    fn bad_indent(&mut self, msg: &str) {
        if self.good_indent >= 10 {
            self.err_print(msg);
        }
        self.good_indent = 0;
        self.indent = 0;
    }

    /// §29 `Set loc to the number of leading blanks in the buffer, and
    /// check the indentation`.
    /// Example: 6 blanks at level 2 with `indent=3` -> `good_indent+1`.
    fn set_loc_and_check_indentation(&mut self) {
        while self.loc < self.limit && self.buffer[self.loc + 1] == b' ' {
            self.loc += 1;
        }
        if self.loc < self.limit {
            if self.level == 0 {
                if self.loc == 0 {
                    self.good_indent += 1;
                } else {
                    self.bad_indent("Warning: Indented line occurred at level zero");
                }
            } else if self.indent == 0 {
                if self.loc % self.level == 0 {
                    self.indent = self.loc / self.level;
                    self.good_indent = 1;
                } else {
                    self.good_indent = 0;
                }
            } else if self.indent * self.level == self.loc {
                self.good_indent += 1;
            } else {
                let msg = format!(
                    "Warning: Inconsistent indentation; you are at parenthesis level {}",
                    int(self.level as i64, 1)
                );
                self.bad_indent(&msg);
            }
        }
    }
}
