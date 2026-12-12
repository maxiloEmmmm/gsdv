//! [18] The hash table (tex.web §256–§267).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §259 `id_lookup`: finds the control sequence named `buffer[j..j+l)`,
    /// entering it if `no_new_control_sequence` is false.
    /// Example: `buffer="par"` -> the `eqtb` location of `\par`.
    pub fn id_lookup(&mut self, j: i32, l: i32) -> i32 {
        // §261 Compute the hash code h
        let mut h = self.buffer[j];
        for k in j + 1..j + l {
            h = h + h + self.buffer[k];
            while h >= HASH_PRIME {
                h -= HASH_PRIME;
            }
        }
        let mut p = h + HASH_BASE; // we start searching here; note that 0<=h<hash_prime
        loop {
            if self.text(p) > 0
                && self.length(self.text(p)) == l
                && self.str_eq_buf(self.text(p), j)
            {
                return p; // found
            }
            if self.next(p) == 0 {
                if self.no_new_control_sequence {
                    p = UNDEFINED_CONTROL_SEQUENCE;
                } else {
                    // §260 Insert a new control sequence after p, then make p point to it
                    if self.text(p) > 0 {
                        loop {
                            if self.hash_is_full() {
                                self.overflow("hash size", HASH_SIZE);
                            }
                            self.hash_used -= 1;
                            if self.text(self.hash_used) == 0 {
                                break; // search for an empty location in hash
                            }
                        }
                        self.set_next(p, self.hash_used);
                        p = self.hash_used;
                    }
                    self.str_room(l);
                    let d = self.cur_length();
                    while self.pool_ptr > self.str_start[self.str_ptr] {
                        self.pool_ptr -= 1;
                        self.str_pool[self.pool_ptr + l] = self.str_pool[self.pool_ptr];
                    } // move current string up to make room for another
                    for k in j..j + l {
                        self.append_char(self.buffer[k]);
                    }
                    let t = self.make_string();
                    self.set_text(p, t);
                    self.pool_ptr += d;
                    self.cs_count += 1;
                }
                return p; // found
            }
            p = self.next(p);
        }
    }

    /// §262 `print_cs`: prints a purported control sequence (with a
    /// trailing space after a control word).
    /// Example: `print_cs(par_loc)` -> `\par `.
    pub fn print_cs(&mut self, p: i32) {
        if p < HASH_BASE {
            // single character
            if p >= SINGLE_BASE {
                if p == NULL_CS {
                    self.print_esc("csname");
                    self.print_esc("endcsname");
                    self.print_char(b' ' as i32);
                } else {
                    self.print_esc(p - SINGLE_BASE);
                    if self.cat_code(p - SINGLE_BASE) == LETTER {
                        self.print_char(b' ' as i32);
                    }
                }
            } else if p < ACTIVE_BASE {
                self.print_esc("IMPOSSIBLE.");
            } else {
                self.print(p - ACTIVE_BASE);
            }
        } else if p >= UNDEFINED_CONTROL_SEQUENCE {
            self.print_esc("IMPOSSIBLE.");
        } else if self.text(p) < 0 || self.text(p) >= self.str_ptr {
            self.print_esc("NONEXISTENT.");
        } else {
            self.print_esc(self.text(p));
            self.print_char(b' ' as i32);
        }
    }

    /// §263 `sprint_cs`: prints a control sequence without error checks
    /// and without a trailing space.
    /// Example: `sprint_cs(par_loc)` -> `\par`.
    pub fn sprint_cs(&mut self, p: i32) {
        if p < HASH_BASE {
            if p < SINGLE_BASE {
                self.print(p - ACTIVE_BASE);
            } else if p < NULL_CS {
                self.print_esc(p - SINGLE_BASE);
            } else {
                self.print_esc("csname");
                self.print_esc("endcsname");
            }
        } else {
            self.print_esc(self.text(p));
        }
    }

    /// §264 `primitive`: enters primitive `s` with command `c` and
    /// modifier `o` into `eqtb` (INITEX). The name enters the pool through
    /// `id_lookup`, which tex.web then replaces by the identical TANGLE
    /// pool string; rtex keeps the copy made by `id_lookup`. etex.ch: the
    /// name goes to `buffer[first..]`, since the e-TeX primitives are
    /// generated while the first line is in the buffer (§1379).
    /// Example: `primitive("par", par_end, 256)` sets `cur_val=par_loc`.
    pub fn primitive(&mut self, s: &'static str, c: i32, o: i32) {
        let bytes = s.as_bytes();
        if bytes.len() == 1 {
            self.cur_val = bytes[0] as i32 + SINGLE_BASE;
        } else {
            let l = bytes.len() as i32;
            // we will move s into the (possibly non-empty) buffer
            if self.first + l > BUF_SIZE + 1 {
                self.overflow("buffer size", BUF_SIZE);
            }
            for (j, &b) in bytes.iter().enumerate() {
                self.buffer[self.first + j as i32] = b as i32;
            }
            self.cur_val = self.id_lookup(self.first, l); // no_new_control_sequence is false
        }
        self.set_eq_level(self.cur_val, LEVEL_ONE);
        self.set_eq_type(self.cur_val, c);
        self.set_equiv(self.cur_val, o);
    }

    /// §256 `hash_is_full == (hash_used=hash_base)`.
    #[inline]
    pub fn hash_is_full(&self) -> bool {
        self.hash_used == HASH_BASE
    }
}

impl Globals {
    /// §256 `next(#) == hash[#].lh`: link for coalesced lists.
    #[inline]
    pub fn next(&self, p: i32) -> i32 {
        self.hash[p].lh()
    }
    /// §256 set `next(#)`.
    #[inline]
    pub fn set_next(&mut self, p: i32, v: i32) {
        self.hash[p].set_lh(v)
    }
    /// §256 `text(#) == hash[#].rh`: string number for control sequence name.
    #[inline]
    pub fn text(&self, p: i32) -> i32 {
        self.hash[p].rh()
    }
    /// §256 set `text(#)`.
    #[inline]
    pub fn set_text(&mut self, p: i32, v: i32) {
        self.hash[p].set_rh(v)
    }
    /// §256 `font_id_text(#) == text(font_id_base+#)`: a frozen font identifier's name.
    #[inline]
    pub fn font_id_text(&self, f: i32) -> i32 {
        self.text(FONT_ID_BASE + f)
    }
    /// §256 set `font_id_text(#)`.
    #[inline]
    pub fn set_font_id_text(&mut self, f: i32, v: i32) {
        self.set_text(FONT_ID_BASE + f, v)
    }
}
