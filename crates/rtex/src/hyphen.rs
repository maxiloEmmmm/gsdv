//! [42] Hyphenation (tex.web §919–§941).
//!
//! The pattern lookup (§923–§924) and the exception lookup (§930–§932)
//! are fragments of `hyphenate` (`prehyph.rs`); §928 belongs to
//! `initialize` and §933 to `search_mem`.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §921 `trie_link(#) == trie[#].rh`: "downward" link in a trie.
    /// Example: after `set_trie_link(1, 7)` -> `trie_link(1) = 7`.
    #[inline]
    pub fn trie_link(&self, p: i32) -> i32 {
        self.trie[p].rh()
    }
    /// §921 set `trie_link(#)`.
    #[inline]
    pub fn set_trie_link(&mut self, p: i32, v: i32) {
        self.trie[p].set_rh(v)
    }
    /// §921 `trie_char(#) == trie[#].b1`: character matched at this trie location.
    /// Example: `trie_char(cur_lang+1) = qi(cur_lang)` iff patterns exist.
    #[inline]
    pub fn trie_char(&self, p: i32) -> i32 {
        self.trie[p].b1()
    }
    /// §921 set `trie_char(#)`.
    #[inline]
    pub fn set_trie_char(&mut self, p: i32, v: i32) {
        self.trie[p].set_b1(v)
    }
    /// §921 `trie_op(#) == trie[#].b0`: program for hyphenation at this trie location.
    /// Example: `min_quarterword` -> no hyphenation ops here.
    #[inline]
    pub fn trie_op(&self, p: i32) -> i32 {
        self.trie[p].b0()
    }
    /// §921 set `trie_op(#)`.
    #[inline]
    pub fn set_trie_op(&mut self, p: i32, v: i32) {
        self.trie[p].set_b0(v)
    }

    /// §934 `set_cur_lang` macro: `cur_lang := language`, or 0 when
    /// `\language` is out of the range `1..255`.
    /// Example: `\language=300` -> `cur_lang=0`; `\language=2` -> `2`.
    pub fn set_cur_lang(&mut self) {
        if self.language() <= 0 {
            self.cur_lang = 0;
        } else if self.language() > 255 {
            self.cur_lang = 0;
        } else {
            self.cur_lang = self.language();
        }
    }

    /// §934 `new_hyph_exceptions`: enters the words of
    /// `\hyphenation{...}` into the ordered hash table `hyph_word` /
    /// `hyph_list` (with the language code appended to each word).
    /// Example: `\hyphenation{ta-ble}` -> word `"table"+chr(cur_lang)`
    /// with hyphen list `[2]`.
    pub fn new_hyph_exceptions(&mut self) {
        let mut n: i32; // length of current word; not always a small_number
        let mut h: i32; // an index into hyph_word and hyph_list
        let mut k: i32; // an index into str_start
        let mut p: i32; // head of a list of hyphen positions
        let mut q: i32; // used when creating a new node for list p
        let mut s: i32; // strings being compared or stored
        let mut t: i32;
        let mut u: i32; // indices into str_pool
        let mut v: i32;

        self.scan_left_brace(); // a left brace must follow \hyphenation
        self.set_cur_lang();
        // etex.ch: init ... tini
        if self.trie_not_ready {
            self.hyph_index = 0; // goto not_found1
        } else {
            self.set_hyph_index();
        }
        // not_found1:
        // §935 Enter as many hyphenation exceptions as are listed, until
        // coming to a right brace; then return
        n = 0;
        p = NULL;
        loop {
            self.get_x_token();
            'reswitch: loop {
                match self.cur_cmd {
                    LETTER | OTHER_CHAR | CHAR_GIVEN => {
                        // §937 Append a new letter or hyphen
                        if self.cur_chr == b'-' as i32 {
                            // §938 Append the value n to list p
                            if n < 63 {
                                q = self.get_avail();
                                self.set_link(q, p);
                                self.set_info(q, n);
                                p = q;
                            }
                        } else {
                            self.set_lc_code(self.cur_chr); // etex.ch
                            if self.hc[0] == 0 {
                                self.print_err("Not a letter");
                                self.help(&[
                                    "Letters in \\hyphenation words must have \\lccode>0.",
                                    "Proceed; I'll ignore the character I just read.",
                                ]);
                                self.error();
                            } else if n < 63 {
                                n += 1;
                                self.hc[n as usize] = self.hc[0]; // etex.ch
                            }
                        }
                    }
                    CHAR_NUM => {
                        self.scan_char_num();
                        self.cur_chr = self.cur_val;
                        self.cur_cmd = CHAR_GIVEN;
                        continue 'reswitch;
                    }
                    SPACER | RIGHT_BRACE => {
                        if n > 1 {
                            // §939 Enter a hyphenation exception
                            n += 1;
                            self.hc[n as usize] = self.cur_lang;
                            self.str_room(n);
                            h = 0;
                            for j in 1..=n {
                                h = (h + h + self.hc[j as usize]) % HYPH_SIZE;
                                self.append_char(self.hc[j as usize]);
                            }
                            s = self.make_string();
                            // §940 Insert the pair (s,p) into the exception table
                            if self.hyph_count == HYPH_SIZE {
                                self.overflow("exception dictionary", HYPH_SIZE);
                            }
                            self.hyph_count += 1;
                            while self.hyph_word[h] != 0 {
                                // §941 If the string hyph_word[h] is less than
                                // or equal to s, interchange (hyph_word[h],
                                // hyph_list[h]) with (s,p)
                                'not_found: {
                                    'found: {
                                        k = self.hyph_word[h];
                                        if self.length(k) < self.length(s) {
                                            break 'found;
                                        }
                                        if self.length(k) > self.length(s) {
                                            break 'not_found;
                                        }
                                        u = self.str_start[k];
                                        v = self.str_start[s];
                                        loop {
                                            if self.str_pool[u] < self.str_pool[v] {
                                                break 'found;
                                            }
                                            if self.str_pool[u] > self.str_pool[v] {
                                                break 'not_found;
                                            }
                                            u += 1;
                                            v += 1;
                                            if u == self.str_start[k + 1] {
                                                break;
                                            }
                                        }
                                    }
                                    // found:
                                    q = self.hyph_list[h];
                                    self.hyph_list[h] = p;
                                    p = q;
                                    t = self.hyph_word[h];
                                    self.hyph_word[h] = s;
                                    s = t;
                                }
                                // not_found:
                                if h > 0 {
                                    h -= 1;
                                } else {
                                    h = HYPH_SIZE;
                                }
                            }
                            self.hyph_word[h] = s;
                            self.hyph_list[h] = p;
                        }
                        if self.cur_cmd == RIGHT_BRACE {
                            return;
                        }
                        n = 0;
                        p = NULL;
                    }
                    _ => {
                        // §936 Give improper \hyphenation error
                        self.print_err("Improper ");
                        self.print_esc("hyphenation");
                        self.print(" will be flushed");
                        self.help(&[
                            "Hyphenation exceptions must contain only letters",
                            "and hyphens. But continue; I'll forgive and forget.",
                        ]);
                        self.error();
                    }
                }
                break;
            }
        }
    }
}
