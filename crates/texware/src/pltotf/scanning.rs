//! [4] Basic scanning routines, pltotf.web §30–§35: `cur_char`, keyword
//! characters, parenthesis-aware `get_next`, and error recovery skips.

use super::globals::Globals;
use super::input::INVALID_CODE;

/// The ASCII code of a WEB one-character constant like `"A"`.
/// Example: `ch(b'(') -> 40`.
pub const fn ch(c: u8) -> i32 {
    c as i32
}

impl Globals {
    /// §31 `get_keyword_char`: sets `cur_char` to the next letter, digit,
    /// `/` or `>` (upper-cased), or to `" "` without consuming anything else.
    /// Example: buffer `lig/>` -> `L`, `I`, `G`, `/`, `>`, then `" "`.
    pub fn get_keyword_char(&mut self) {
        while self.loc == self.limit && !self.right_ln {
            self.fill_buffer();
        }
        if self.loc == self.limit {
            self.cur_char = ch(b' '); // end-of-line counts as a delimiter
        } else {
            self.cur_char = self.xord[self.buffer[self.loc + 1] as i32];
            if self.cur_char >= ch(b'a') {
                self.cur_char -= 0o40;
            }
            if self.cur_char >= ch(b'0') && self.cur_char <= ch(b'9') {
                self.loc += 1;
            } else if self.cur_char >= ch(b'A') && self.cur_char <= ch(b'Z') {
                self.loc += 1;
            } else if self.cur_char == ch(b'/') {
                self.loc += 1;
            } else if self.cur_char == ch(b'>') {
                self.loc += 1;
            } else {
                self.cur_char = ch(b' ');
            }
        }
    }

    /// §32 `backup`: undoes the effect of `get_next` unless `cur_char` is a
    /// parenthesis (which `get_next` never digests).
    /// Example: after reading `7` in `D 7)` -> `loc` points before `7`.
    pub fn backup(&mut self) {
        if self.cur_char > ch(b')') || self.cur_char < ch(b'(') {
            self.loc -= 1;
        }
    }

    /// §32 `get_next`: sets `cur_char` to the next character, upper-cased;
    /// parentheses are left in the buffer to be read again.
    /// Example: buffer `x(` -> `X`, then `(` repeatedly.
    pub fn get_next(&mut self) {
        while self.loc == self.limit {
            self.fill_buffer();
        }
        self.loc += 1;
        self.cur_char = self.xord[self.buffer[self.loc] as i32];
        if self.cur_char >= ch(b'a') {
            if self.cur_char <= ch(b'z') {
                self.cur_char -= 0o40; // uppercasify
            } else if self.cur_char == INVALID_CODE {
                self.err_print("Illegal character in the file");
                self.cur_char = ch(b'?');
            }
        } else if self.cur_char <= ch(b')') && self.cur_char >= ch(b'(') {
            self.loc -= 1;
        }
    }

    /// §33 `skip_to_end_of_item`: passes everything (parentheses included)
    /// up to the `)` that drops `level` below its value on entry.
    /// Example: `A (B) C) D` at level 1 -> positioned after the second `)`.
    pub fn skip_to_end_of_item(&mut self) {
        let l = self.level; // initial value of level
        while self.level >= l {
            while self.loc == self.limit {
                self.fill_buffer();
            }
            self.loc += 1;
            if self.buffer[self.loc] == b')' {
                self.level -= 1;
            } else if self.buffer[self.loc] == b'(' {
                self.level += 1;
            }
        }
        if self.input_has_ended {
            self.err_print("File ended unexpectedly: No closing \")\"");
        }
        self.cur_char = ch(b' '); // now the right parenthesis has been digested
    }

    /// §34 `skip_to_paren`: `get_next` until a parenthesis is seen.
    /// Example: `12 X)` -> `cur_char=")"`.
    pub fn skip_to_paren(&mut self) {
        loop {
            self.get_next();
            if self.cur_char == ch(b'(') || self.cur_char == ch(b')') {
                break;
            }
        }
    }

    /// §34 `skip_error(#)`: error message, then `skip_to_paren`.
    /// Example: `skip_error("Illegal digit")` stops at the next `)`.
    pub fn skip_error(&mut self, msg: &str) {
        self.err_print(msg);
        self.skip_to_paren();
    }

    /// §34 `flush_error(#)`: error message, then `skip_to_end_of_item`.
    /// Example: an unknown property is skipped with its value.
    pub fn flush_error(&mut self, msg: &str) {
        self.err_print(msg);
        self.skip_to_end_of_item();
    }

    /// §35 `finish_the_property`: moves past the `)` that should follow a
    /// scanned value, complaining about anything else first.
    /// Example: `R 1.0 junk)` -> `Junk after property value will be ignored`.
    pub fn finish_the_property(&mut self) {
        while self.cur_char == ch(b' ') {
            self.get_next();
        }
        if self.cur_char != ch(b')') {
            self.err_print("Junk after property value will be ignored");
        }
        self.skip_to_end_of_item();
    }
}
