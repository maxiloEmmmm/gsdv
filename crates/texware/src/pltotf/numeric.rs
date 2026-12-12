//! [6] Scanning numeric data, pltotf.web §50–§66: one-byte values
//! (`get_byte`), four-byte values (`get_four_bytes`) and reals as
//! `fix_word`s (`get_fix`).

use super::globals::Globals;
use super::scanning::ch;

/// §61 `unity`: 2^20, the `fix_word` 1.0.
pub const UNITY: i32 = 0o4000000;

/// §57 `four_bytes`: a record of four bytes `b0..b3` (each `0..255`).
/// Example: `FourBytes { b0: 1, b1: 0, b2: 0, b3: 0 }` is the word 2^24.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FourBytes {
    /// First (most significant) byte.
    pub b0: i32,
    /// Second byte.
    pub b1: i32,
    /// Third byte.
    pub b2: i32,
    /// Fourth (least significant) byte.
    pub b3: i32,
}

impl Globals {
    /// §51 `get_byte`: scans a one-byte value given as `C`, `D`, `O`, `H`
    /// or `F` notation.
    /// Example: `D 18` -> 18; `C A` -> 65; `F MIE` -> 13; `O 377` -> 255.
    pub fn get_byte(&mut self) -> i32 {
        loop {
            self.get_next();
            if self.cur_char != ch(b' ') {
                break; // skip the blanks before the type code
            }
        }
        let t = self.cur_char; // the type of value to be scanned
        let mut acc: i32 = 0; // an accumulator
        loop {
            self.get_next();
            if self.cur_char != ch(b' ') {
                break; // skip the blanks after the type code
            }
        }
        if t == ch(b'C') {
            // §52 Scan an ASCII character code
            if self.cur_char >= 0o41
                && self.cur_char <= 0o176
                && (self.cur_char < ch(b'(') || self.cur_char > ch(b')'))
            {
                acc = self.xord[self.buffer[self.loc] as i32];
            } else {
                self.skip_error("\"C\" value must be standard ASCII and not a paren");
            }
        } else if t == ch(b'D') {
            // §53 Scan a small decimal number
            while self.cur_char >= ch(b'0') && self.cur_char <= ch(b'9') {
                acc = acc * 10 + self.cur_char - ch(b'0');
                if acc > 255 {
                    self.skip_error("This value shouldn't exceed 255");
                    acc = 0;
                    self.cur_char = ch(b' ');
                } else {
                    self.get_next();
                }
            }
            self.backup();
        } else if t == ch(b'O') {
            // §54 Scan a small octal number
            while self.cur_char >= ch(b'0') && self.cur_char <= ch(b'7') {
                acc = acc * 8 + self.cur_char - ch(b'0');
                if acc > 255 {
                    self.skip_error("This value shouldn't exceed '377");
                    acc = 0;
                    self.cur_char = ch(b' ');
                } else {
                    self.get_next();
                }
            }
            self.backup();
        } else if t == ch(b'H') {
            // §55 Scan a small hexadecimal number
            while (self.cur_char >= ch(b'0') && self.cur_char <= ch(b'9'))
                || (self.cur_char >= ch(b'A') && self.cur_char <= ch(b'F'))
            {
                if self.cur_char >= ch(b'A') {
                    self.cur_char = self.cur_char + ch(b'0') + 10 - ch(b'A');
                }
                acc = acc * 16 + self.cur_char - ch(b'0');
                if acc > 255 {
                    self.skip_error("This value shouldn't exceed \"FF");
                    acc = 0;
                    self.cur_char = ch(b' ');
                } else {
                    self.get_next();
                }
            }
            self.backup();
        } else if t == ch(b'F') {
            // §56 Scan a face code
            if self.cur_char == ch(b'B') {
                acc = 2;
            } else if self.cur_char == ch(b'L') {
                acc = 4;
            } else if self.cur_char != ch(b'M') {
                acc = 18;
            }
            self.get_next();
            if self.cur_char == ch(b'I') {
                acc += 1;
            } else if self.cur_char != ch(b'R') {
                acc = 18;
            }
            self.get_next();
            if self.cur_char == ch(b'C') {
                acc += 6;
            } else if self.cur_char == ch(b'E') {
                acc += 12;
            } else if self.cur_char != ch(b'R') {
                acc = 18;
            }
            if acc >= 18 {
                self.skip_error("Illegal face code, I changed it to MRR");
                acc = 0;
            }
        } else {
            self.skip_error("You need \"C\" or \"D\" or \"O\" or \"H\" or \"F\" here");
        }
        self.cur_char = ch(b' ');
        acc
    }

    /// §59 `get_four_bytes`: scans an octal (`O`) or hex (`H`) constant
    /// less than 2^32 into `cur_bytes`.
    /// Example: `O 32107654321` -> `cur_bytes = 0xD1 0x1F 0x58 0xD1`.
    pub fn get_four_bytes(&mut self) {
        loop {
            self.get_next();
            if self.cur_char != ch(b' ') {
                break; // skip the blanks before the type code
            }
        }
        let mut r = 0; // radix
        self.cur_bytes = FourBytes::default(); // start with the accumulator zero
        if self.cur_char == ch(b'H') {
            r = 16;
        } else if self.cur_char == ch(b'O') {
            r = 8;
        } else {
            self.skip_error("An octal (\"O\") or hex (\"H\") value is needed here");
        }
        if r > 0 {
            let q = 256 / r;
            loop {
                self.get_next();
                if self.cur_char != ch(b' ') {
                    break; // skip the blanks after the type code
                }
            }
            while (self.cur_char >= ch(b'0') && self.cur_char <= ch(b'9'))
                || (self.cur_char >= ch(b'A') && self.cur_char <= ch(b'F'))
            {
                // §60 Multiply by r, add cur_char-"0", and get_next
                if self.cur_char >= ch(b'A') {
                    self.cur_char = self.cur_char + ch(b'0') + 10 - ch(b'A');
                }
                let c = (r * self.cur_bytes.b0) + (self.cur_bytes.b1 / q); // leading byte
                if c > 255 {
                    self.cur_bytes = FourBytes::default();
                    if r == 8 {
                        self.skip_error("Sorry, the maximum octal value is O 37777777777");
                    } else {
                        self.skip_error("Sorry, the maximum hex value is H FFFFFFFF");
                    }
                } else if self.cur_char >= ch(b'0') + r {
                    self.skip_error("Illegal digit");
                } else {
                    let cb = &mut self.cur_bytes;
                    cb.b0 = c;
                    cb.b1 = (r * (cb.b1 % q)) + (cb.b2 / q);
                    cb.b2 = (r * (cb.b2 % q)) + (cb.b3 / q);
                    cb.b3 = (r * (cb.b3 % q)) + self.cur_char - ch(b'0');
                    self.get_next();
                }
            }
        }
    }

    /// §62 `get_fix`: scans an `R` or `D` real value and returns the
    /// nearest `fix_word` (value times 2^20).
    /// Example: `R -.25` -> `-262144`; `D 10` -> `10485760`.
    pub fn get_fix(&mut self) -> i32 {
        loop {
            self.get_next();
            if self.cur_char != ch(b' ') {
                break; // skip the blanks before the type code
            }
        }
        let mut negative = false; // was there a minus sign?
        let mut acc: i32 = 0; // start with the accumulators zero
        if self.cur_char != ch(b'R') && self.cur_char != ch(b'D') {
            self.skip_error("An \"R\" or \"D\" value is needed here");
        } else {
            // §63 Scan the blanks and/or signs after the type code
            loop {
                self.get_next();
                if self.cur_char == ch(b'-') {
                    self.cur_char = ch(b' ');
                    negative = !negative;
                } else if self.cur_char == ch(b'+') {
                    self.cur_char = ch(b' ');
                }
                if self.cur_char != ch(b' ') {
                    break;
                }
            }
            while self.cur_char >= ch(b'0') && self.cur_char <= ch(b'9') {
                // §64 Multiply by 10, add cur_char-"0", and get_next
                acc = acc * 10 + self.cur_char - ch(b'0');
                if acc >= 2048 {
                    self.skip_error("Real constants must be less than 2048");
                    acc = 0;
                    self.cur_char = ch(b' ');
                } else {
                    self.get_next();
                }
            }
            let int_part = acc; // the integer part
            acc = 0;
            if self.cur_char == ch(b'.') {
                // §66 Scan the fraction part and put it in acc
                let mut j = 0; // the number of decimal places stored
                self.get_next();
                while self.cur_char >= ch(b'0') && self.cur_char <= ch(b'9') {
                    if j < 7 {
                        j += 1;
                        self.fraction_digits[j] = 0o10000000 * (self.cur_char - ch(b'0'));
                    }
                    self.get_next();
                }
                acc = 0;
                while j > 0 {
                    acc = self.fraction_digits[j] + (acc / 10);
                    j -= 1;
                }
                acc = (acc + 10) / 20;
            }
            if acc >= UNITY && int_part == 2047 {
                self.skip_error("Real constants must be less than 2048");
            } else {
                acc = int_part * UNITY + acc;
            }
        }
        if negative { -acc } else { acc }
    }
}
