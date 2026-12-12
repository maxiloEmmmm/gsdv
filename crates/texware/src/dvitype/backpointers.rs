//! [11] Using the backpointers, dvitype.web §100–§102: finding the
//! postamble from the end of the file and following the `bop` chain back
//! to the starting page (only when `out_mode=the_works`).

use super::dvi_format::*;
use super::globals::Globals;

impl Globals {
    /// §100 `Find the postamble, working back from the end`; sets
    /// `post_loc` and `first_backpointer`.
    /// Example: a DVI ending in `post_post q 2 223 223 223 223` -> `post_loc=q`.
    pub fn find_the_postamble(&mut self) {
        self.n = self.dvi_length();
        if self.n < 53 {
            let n = self.n;
            self.bad_dvi(&format!("only {n} bytes long"));
        }
        self.m = self.n - 4;
        loop {
            if self.m == 0 {
                self.bad_dvi("all 223s");
            }
            let m = self.m;
            self.move_to_byte(m);
            self.k = self.get_byte();
            self.m -= 1;
            if self.k != 223 {
                break;
            }
        }
        if self.k != ID_BYTE {
            let k = self.k;
            self.bad_dvi(&format!("ID byte is {k}"));
        }
        let m = self.m;
        self.move_to_byte(m - 3);
        self.q = self.signed_quad();
        if self.q < 0 || self.q > self.m - 33 {
            let (q, at) = (self.q, self.m - 3);
            self.bad_dvi(&format!("post pointer {q} at byte {at}"));
        }
        let q = self.q;
        self.move_to_byte(q);
        self.k = self.get_byte();
        if self.k != POST {
            self.bad_dvi(&format!("byte {q} is not post"));
        }
        self.post_loc = q;
        self.first_backpointer = self.signed_quad();
    }

    /// §102 `Count the pages and move to the starting page`.
    /// Example: 16 pages with starting page `*` -> back at `after_pre`.
    pub fn count_the_pages_and_move_to_the_starting_page(&mut self) {
        self.q = self.post_loc;
        self.p = self.first_backpointer;
        self.start_loc = -1;
        if self.p < 0 {
            self.in_postamble = true;
        } else {
            loop {
                // now q points to a post or bop command; p>=0 is prev pointer
                if self.p > self.q - 46 {
                    let (p, q) = (self.p, self.q);
                    self.bad_dvi(&format!("page link {p} after byte {q}"));
                }
                self.q = self.p;
                let q = self.q;
                self.move_to_byte(q);
                self.k = self.get_byte();
                if self.k == BOP {
                    self.page_count += 1;
                } else {
                    self.bad_dvi(&format!("byte {q} is not bop"));
                }
                for k in 0..=9 {
                    self.k = k;
                    self.count[k] = self.signed_quad();
                }
                self.p = self.signed_quad();
                if self.start_match() {
                    self.start_loc = self.q;
                    self.old_backpointer = self.p;
                }
                if self.p < 0 {
                    break;
                }
            }
            if self.start_loc < 0 {
                self.abort("starting page number could not be found!");
            }
            if self.old_backpointer < 0 {
                self.start_loc = self.after_pre; // we want to check everything
            }
            let l = self.start_loc;
            self.move_to_byte(l);
        }
        if self.page_count != self.total_pages {
            let (pc, tp) = (self.page_count, self.total_pages);
            self.print_ln(&format!("there are really {pc} pages, not {tp}!"));
        }
    }
}
