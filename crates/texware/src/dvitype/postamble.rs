//! [12] Reading the postamble, dvitype.web §103–§106: `read_postamble`
//! with its consistency checks and the font definitions it repeats.

use super::dvi_format::*;
use super::globals::Globals;
use super::options::THE_WORKS;

impl Globals {
    /// §103 `read_postamble`: reads and checks the postamble, starting four
    /// bytes after `post`.
    /// Example: `Postamble starts at byte 2801.` and `maxv=…, totalpages=16`.
    pub fn read_postamble(&mut self) {
        self.showing = false;
        self.post_loc = self.cur_loc - 5;
        let pl = self.post_loc;
        self.print_ln(&format!("Postamble starts at byte {pl}."));
        if self.signed_quad() != self.numerator {
            self.print_ln("numerator doesn't match the preamble!");
        }
        if self.signed_quad() != self.denominator {
            self.print_ln("denominator doesn't match the preamble!");
        }
        if self.signed_quad() != self.mag && self.new_mag == 0 {
            self.print_ln("magnification doesn't match the preamble!");
        }
        self.max_v = self.signed_quad();
        self.max_h = self.signed_quad();
        let (mv, mh) = (self.max_v, self.max_h);
        self.print(&format!("maxv={mv}, maxh={mh}"));
        self.max_s = self.get_two_bytes();
        self.total_pages = self.get_two_bytes();
        let (ms, tp) = (self.max_s, self.total_pages);
        self.print_ln(&format!(", maxstackdepth={ms}, totalpages={tp}"));
        if self.out_mode < THE_WORKS {
            // §104 Compare the lust parameters with the accumulated facts
            if self.max_v.wrapping_add(99) < self.max_v_so_far {
                let m = self.max_v_so_far;
                self.print_ln(&format!("warning: observed maxv was {m}"));
            }
            if self.max_h.wrapping_add(99) < self.max_h_so_far {
                let m = self.max_h_so_far;
                self.print_ln(&format!("warning: observed maxh was {m}"));
            }
            if self.max_s < self.max_s_so_far {
                let m = self.max_s_so_far;
                self.print_ln(&format!("warning: observed maxstackdepth was {m}"));
            }
            if self.page_count != self.total_pages {
                let (pc, tp) = (self.page_count, self.total_pages);
                self.print_ln(&format!("there are really {pc} pages, not {tp}!"));
            }
        }
        // §106 Process the font definitions of the postamble
        let mut k; // loop index
        loop {
            k = self.get_byte();
            if k >= FNT_DEF1 && k < FNT_DEF1 + 4 {
                let p = self.first_par(k);
                self.define_font(p);
                self.print_ln(" ");
                k = NOP;
            }
            if k != NOP {
                break;
            }
        }
        if k != POST_POST {
            let at = self.cur_loc - 1;
            self.print_ln(&format!("byte {at} is not postpost!"));
        }
        // §105 Make sure that the end of the file is well-formed
        let q = self.signed_quad();
        if q != self.post_loc {
            let at = self.cur_loc - 4;
            self.print_ln(&format!("bad postamble pointer in byte {at}!"));
        }
        let mut m = self.get_byte();
        if m != ID_BYTE {
            let at = self.cur_loc - 1;
            self.print_ln(&format!("identification in byte {at} should be {ID_BYTE}!"));
        }
        let k = self.cur_loc;
        m = 223;
        while m == 223 && !self.dvi_file.eof() {
            m = self.get_byte();
        }
        if !self.dvi_file.eof() {
            let at = self.cur_loc - 1;
            self.bad_dvi(&format!("signature in byte {at} should be 223"));
        } else if self.cur_loc < k + 4 {
            let n = self.cur_loc - k;
            self.print_ln(&format!("not enough signature bytes at end of file ({n})"));
        }
    }
}
