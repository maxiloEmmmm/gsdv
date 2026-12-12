//! [10] Skipping pages, dvitype.web §95–§99: `skip_pages` and `scan_bop`.

use super::dvi_format::*;
use super::globals::Globals;

impl Globals {
    /// §95 `skip_pages(bop_seen)`: passes over pages until a `bop` that
    /// matches the starting page, or the postamble.
    /// Example: starting page `*` -> stops at the first `bop`.
    pub fn skip_pages(&mut self, mut bop_seen: bool) {
        self.showing = false;
        loop {
            if !bop_seen {
                self.scan_bop();
                if self.in_postamble {
                    return;
                }
                if !self.started && self.start_match() {
                    self.started = true;
                    return;
                }
            }
            // §96 Skip until finding eop
            loop {
                if self.dvi_file.eof() {
                    self.bad_dvi("the file ended prematurely");
                }
                let k = self.get_byte(); // command code
                let mut p = self.first_par(k); // a parameter
                match k {
                    SET_RULE | PUT_RULE => {
                        let _down_the_drain = self.signed_quad();
                    }
                    243..=246 => {
                        // four_cases(fnt_def1)
                        self.define_font(p);
                        self.print_ln(" ");
                    }
                    239..=242 => {
                        // four_cases(xxx1)
                        while p > 0 {
                            let _down_the_drain = self.get_byte();
                            p -= 1;
                        }
                    }
                    BOP | PRE | POST | POST_POST | 250..=255 => {
                        let at = self.cur_loc - 1;
                        self.bad_dvi(&format!("illegal command at byte {at}"));
                    }
                    _ => {}
                }
                if k == EOP {
                    break;
                }
            }
            bop_seen = false;
        }
    }

    /// §99 `scan_bop`: reads commands after the preamble or an `eop` until
    /// a `bop` (whose counts go into `count`) or the postamble.
    /// Example: `bop` at byte 42 -> `new_backpointer=42`, `page_count+1`.
    pub fn scan_bop(&mut self) {
        let mut k; // command code
        loop {
            if self.dvi_file.eof() {
                self.bad_dvi("the file ended prematurely");
            }
            k = self.get_byte();
            if k >= FNT_DEF1 && k < FNT_DEF1 + 4 {
                let e = self.first_par(k);
                self.define_font(e);
                k = NOP;
            }
            if k != NOP {
                break;
            }
        }
        if k == POST {
            self.in_postamble = true;
        } else {
            if k != BOP {
                let at = self.cur_loc - 1;
                self.bad_dvi(&format!("byte {at} is not bop"));
            }
            self.new_backpointer = self.cur_loc - 1;
            self.page_count += 1;
            for k in 0..=9 {
                self.count[k] = self.signed_quad();
            }
            if self.signed_quad() != self.old_backpointer {
                let (at, old) = (self.cur_loc - 4, self.old_backpointer);
                self.print_ln(&format!("backpointer in byte {at} should be {old}!"));
            }
            self.old_backpointer = self.new_backpointer;
        }
    }
}
