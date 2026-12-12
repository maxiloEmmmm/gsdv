//! [8] Low level output routines, dvitype.web §67–§70: the bracketed text
//! buffer.

use super::globals::Globals;
use super::intro::LINE_LENGTH;
use super::options::ERRORS_ONLY;

impl Globals {
    /// §69 `flush_text`: prints the saved characters in brackets (unless
    /// `out_mode=errors_only`) and empties the buffer.
    /// Example: saved `AB` -> `[AB]`.
    pub fn flush_text(&mut self) {
        if self.text_ptr > 0 {
            if self.out_mode > ERRORS_ONLY {
                self.print("[");
                for k in 1..=self.text_ptr {
                    let c = self.xchr[self.text_buf[k]];
                    self.output.print_bytes(&[c]);
                }
                self.print_ln("]");
            }
            self.text_ptr = 0;
        }
    }

    /// §70 `out_text(c)`: saves character `c`, flushing a full line first.
    /// Example: `out_text(65)` -> `A` saved.
    pub fn out_text(&mut self, c: i32) {
        if self.text_ptr == LINE_LENGTH - 2 {
            self.flush_text();
        }
        self.text_ptr += 1;
        self.text_buf[self.text_ptr] = c;
    }
}
