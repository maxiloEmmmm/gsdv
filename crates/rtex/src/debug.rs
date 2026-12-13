//! [52] Debugging (tex.web §1338–§1339).
//!
//! `debug_help` is tex.web's `debug…gubed` code: it exists only with the
//! cargo feature `debug`, like §165's debug globals and §167/§172
//! (`check_mem`, `search_mem`) that it calls.

#[cfg(feature = "debug")]
use std::io::BufRead;

#[cfg(feature = "debug")]
use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// Pascal `read(term_in, i)` for an `integer` (§1338): skips blanks and
/// line ends, then reads an optionally signed decimal number. `term_in`
/// is the standard input (`AlphaFile::TermIn` reads the same buffered
/// stdin), so input not consumed here stays for `input_ln`. When only
/// blanks remain on the line after the number, the line end is consumed
/// too, as the next `input_ln(term_in,true)` would bypass it (§31).
/// System-dependent: at end of file or on a non-number, where Pascal
/// stops with a run-time error, this returns `-1`, which leaves
/// `debug_help`. Example: input `"3 15\n"` -> `3`, then `15`.
#[cfg(feature = "debug")]
fn read_term_int() -> i32 {
    let stdin = std::io::stdin();
    let mut f = stdin.lock();
    /// Pascal `f^` without advancing; `None` at `eof`.
    fn peek(f: &mut std::io::StdinLock<'_>) -> Option<u8> {
        f.fill_buf().ok().and_then(|b| b.first().copied())
    }
    loop {
        match peek(&mut f) {
            Some(b' ' | b'\t' | b'\r' | b'\n') => f.consume(1),
            Some(_) => break,
            None => return -1,
        }
    }
    let mut negative = false;
    if let Some(c @ (b'+' | b'-')) = peek(&mut f) {
        negative = c == b'-';
        f.consume(1);
    }
    let mut v: i64 = 0;
    let mut digits = false;
    while let Some(c @ b'0'..=b'9') = peek(&mut f) {
        v = (v * 10 + (c - b'0') as i64).min(i32::MAX as i64);
        digits = true;
        f.consume(1);
    }
    if !digits {
        return -1;
    }
    // consume the rest of the line when it is blank
    if let Ok(buf) = f.fill_buf() {
        if let Some(eol) = buf.iter().position(|&b| b == b'\n') {
            if buf[..eol]
                .iter()
                .all(|&b| b == b' ' || b == b'\t' || b == b'\r')
            {
                f.consume(eol + 1);
            }
        }
    }
    if negative { -(v as i32) } else { v as i32 }
}

#[cfg(feature = "debug")]
impl Globals {
    /// §1338 `debug_help`: the `debug #` dialog reached by typing `D`
    /// after an error message (§84) or before `succumb` dies (§93).
    /// Reads `m` (negative exits, zero is the `breakpoint` place) and
    /// then `n` for the numbered cases of §1339.
    /// Example: `debug # (-1 to exit):` `3 100` -> prints `link(100)`.
    pub fn debug_help(&mut self) {
        // clear_terminal (§34): do_nothing in rtex
        loop {
            // wake_up_terminal (§34): do_nothing
            self.print_nl("debug # (-1 to exit):");
            self.update_terminal();
            let m = read_term_int();
            if m < 0 {
                return;
            } else if m == 0 {
                // goto breakpoint; breakpoint: m:=0 {'BREAKPOINT'}
                // (the place for a breakpoint of the host debugger)
            } else {
                let n = read_term_int();
                // §1339 Numbered cases for debug_help
                match m {
                    1 => self.print_word(self.mem[n]), // display mem[n] in all forms
                    2 => self.print_int(self.info(n)),
                    3 => self.print_int(self.link(n)),
                    4 => self.print_word(self.eqtb[n]),
                    5 => self.print_word(self.font_info[n]),
                    6 => self.print_word(self.save_stack[n]),
                    // show a box, abbreviated by show_box_depth and show_box_breadth
                    7 => self.show_box(n),
                    8 => {
                        self.breadth_max = 10000;
                        self.depth_threshold = POOL_SIZE - self.pool_ptr - 10;
                        self.show_node_list(n); // show a box in its entirety
                    }
                    9 => self.show_token_list(n, NULL, 1000),
                    10 => self.slow_print(n),
                    // check wellformedness; print new busy locations if n>0
                    11 => self.check_mem(n > 0),
                    12 => self.search_mem(n), // look for pointers to n
                    13 => {
                        let l = read_term_int();
                        self.print_cmd_chr(n, l);
                    }
                    14 => {
                        for k in 0..=n {
                            self.print(self.buffer[k]);
                        }
                    }
                    15 => {
                        self.font_in_short_display = NULL_FONT;
                        self.short_display(n);
                    }
                    16 => self.panicking = !self.panicking,
                    _ => self.print("?"),
                }
            }
        }
    }
}
