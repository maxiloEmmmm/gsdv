//! [40] Pre-hyphenation (tex.web §891–§899).
//!
//! The fragments §891 and §894–§899 are expanded inside `line_break`
//! (`linebreak.rs`); this module holds the `hyphenate` procedure (§895),
//! whose body is made of §923–§932 (hyphen locations) and §902–§918
//! (reconstitution of the hyphenated word).

// Locals are declared up front as in the WEB `var` section and assigned
// later in the WEB order.
#![allow(clippy::needless_late_init)]

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §895 `hyphenate`: finds the hyphen positions of the word
    /// `hc[1..hn]` (exception table, then patterns) and, if there are
    /// any, replaces nodes `ha..hb` by a reconstituted word containing
    /// discretionary hyphens.
    /// Example: `hc="hyphenation"` with US patterns ->
    /// `hy-phen-ation` as discretionaries after `ha`.
    // §915 ends with `decr(i)` whose value tex.web never reads again;
    // kept verbatim, hence the allow.
    #[allow(unused_assignments)]
    pub fn hyphenate(&mut self) {
        // §901 Local variables for hyphenation
        let mut i: i32; // indices into hc or hu
        let mut j: i32;
        let mut l: i32;
        let q: i32; // temporary registers for list manipulation
        let mut r: i32;
        let mut s: i32;
        let bchar: i32; // boundary character of hyphenated word, or non_char
        // §912
        let mut major_tail: i32; // the end of lists in the main and
        let mut minor_tail: i32; // discretionary branches being reconstructed
        let mut c: i32 = 0; // character temporarily replaced by a hyphen
        let mut c_loc: i32; // where that character came from
        let mut r_count: i32; // replacement count for discretionary
        let mut hyf_node: i32; // the hyphen, if it exists
        // §922
        let mut z: i32; // an index into trie
        let mut v: i32; // an index into hyf_distance, etc.
        // §929
        let mut h: i32; // an index into hyph_word and hyph_list
        let mut k: i32; // an index into str_start
        let mut u: i32; // an index into str_pool

        // §923 Find hyphen locations for the word in hc, or return
        for j in 0..=self.hn {
            self.hyf[j as usize] = 0;
        }
        'found: {
            // §930 Look for the word hc[1..hn] in the exception table, and
            // goto found (with hyf containing the hyphens) if an entry is found
            h = self.hc[1];
            self.hn += 1;
            self.hc[self.hn as usize] = self.cur_lang;
            for j in 2..=self.hn {
                h = (h + h + self.hc[j as usize]) % HYPH_SIZE;
            }
            'not_found: loop {
                // §931 If the string hyph_word[h] is less than hc[1..hn],
                // goto not_found; but if the two strings are equal, set hyf
                // to the hyphen positions and goto found
                k = self.hyph_word[h];
                if k == 0 {
                    break 'not_found;
                }
                if self.length(k) < self.hn {
                    break 'not_found;
                }
                if self.length(k) == self.hn {
                    'done: {
                        j = 1;
                        u = self.str_start[k];
                        loop {
                            if so(self.str_pool[u] as i32) < self.hc[j as usize] {
                                break 'not_found;
                            }
                            if so(self.str_pool[u] as i32) > self.hc[j as usize] {
                                break 'done;
                            }
                            j += 1;
                            u += 1;
                            if j > self.hn {
                                break;
                            }
                        }
                        // §932 Insert hyphens as specified in hyph_list[h]
                        s = self.hyph_list[h];
                        while s != NULL {
                            self.hyf[self.info(s) as usize] = 1;
                            s = self.link(s);
                        }
                        self.hn -= 1;
                        break 'found;
                    }
                    // done:
                }
                if h > 0 {
                    h -= 1;
                } else {
                    h = HYPH_SIZE;
                }
            }
            // not_found:
            self.hn -= 1;

            if self.trie_char(self.cur_lang + 1) != qi(self.cur_lang) {
                return; // no patterns for cur_lang
            }
            self.hc[0] = 0;
            self.hc[(self.hn + 1) as usize] = 0;
            self.hc[(self.hn + 2) as usize] = 256; // insert delimiters
            for j in 0..=self.hn - self.r_hyf + 1 {
                z = self.trie_link(self.cur_lang + 1) + self.hc[j as usize];
                l = j;
                while self.hc[l as usize] == qo(self.trie_char(z)) {
                    if self.trie_op(z) != MIN_QUARTERWORD {
                        // §924 Store maximum values in the hyf table
                        v = self.trie_op(z);
                        loop {
                            v += self.op_start[self.cur_lang];
                            i = l - self.hyf_distance[v];
                            if self.hyf_num[v] > self.hyf[i as usize] {
                                self.hyf[i as usize] = self.hyf_num[v];
                            }
                            v = self.hyf_next[v];
                            if v == MIN_QUARTERWORD {
                                break;
                            }
                        }
                    }
                    l += 1;
                    z = self.trie_link(z) + self.hc[l as usize];
                }
            }
        }
        // found:
        for j in 0..=self.l_hyf - 1 {
            self.hyf[j as usize] = 0;
        }
        for j in 0..=self.r_hyf - 1 {
            self.hyf[(self.hn - j) as usize] = 0;
        }

        // §902 If no hyphens were found, return
        'found1: {
            for j in self.l_hyf..=self.hn - self.r_hyf {
                if odd(self.hyf[j as usize]) {
                    break 'found1;
                }
            }
            return;
        }
        // found1:

        // §903 Replace nodes ha..hb by a sequence of nodes that includes the
        // discretionary hyphens
        q = self.link(self.hb);
        self.set_link(self.hb, NULL);
        r = self.link(self.ha);
        self.set_link(self.ha, NULL);
        bchar = self.hyf_bchar;
        let ha = self.ha;
        'common_ending: {
            'found2: {
                if self.is_char_node(ha) {
                    if self.font(ha) != self.hf {
                        break 'found2;
                    } else {
                        self.init_list = ha;
                        self.init_lig = false;
                        self.hu[0] = qo(self.character(ha));
                    }
                } else if self.type_(ha) == LIGATURE_NODE {
                    if self.font(self.lig_char(ha)) != self.hf {
                        break 'found2;
                    } else {
                        self.init_list = self.lig_ptr(ha);
                        self.init_lig = true;
                        self.init_lft = self.subtype(ha) > 1;
                        self.hu[0] = qo(self.character(self.lig_char(ha)));
                        if self.init_list == NULL && self.init_lft {
                            self.hu[0] = 256;
                            self.init_lig = false;
                        } // in this case a ligature will be reconstructed from scratch
                        self.free_node(ha, SMALL_NODE_SIZE);
                    }
                } else {
                    // no punctuation found; look for left boundary
                    if !self.is_char_node(r)
                        && self.type_(r) == LIGATURE_NODE
                        && self.subtype(r) > 1
                    {
                        break 'found2;
                    }
                    j = 1;
                    s = ha;
                    self.init_list = NULL;
                    break 'common_ending;
                }
                s = self.cur_p; // we have cur_p<>ha because type(cur_p)=glue_node
                while self.link(s) != ha {
                    s = self.link(s);
                }
                j = 0;
                break 'common_ending;
            }
            // found2:
            s = ha;
            j = 0;
            self.hu[0] = 256;
            self.init_lig = false;
            self.init_list = NULL;
        }
        // common_ending:
        self.flush_node_list(r);

        // §913 Reconstitute nodes for the hyphenated word, inserting
        // discretionary hyphens
        loop {
            l = j;
            j = self.reconstitute(j, self.hn, bchar, qi(self.hyf_char)) + 1;
            if self.hyphen_passed == 0 {
                self.set_link(s, self.link(HOLD_HEAD));
                while self.link(s) > NULL {
                    s = self.link(s);
                }
                if odd(self.hyf[(j - 1) as usize]) {
                    l = j;
                    self.hyphen_passed = j - 1;
                    self.set_link(HOLD_HEAD, NULL);
                }
            }
            if self.hyphen_passed > 0 {
                // §914 Create and append a discretionary node as an
                // alternative to the unhyphenated word, and continue to
                // develop both branches until they become equivalent
                loop {
                    r = self.get_node(SMALL_NODE_SIZE);
                    self.set_link(r, self.link(HOLD_HEAD));
                    self.set_type(r, DISC_NODE);
                    major_tail = r;
                    r_count = 0;
                    while self.link(major_tail) > NULL {
                        // advance_major_tail
                        major_tail = self.link(major_tail);
                        r_count += 1;
                    }
                    i = self.hyphen_passed;
                    self.hyf[i as usize] = 0;

                    // §915 Put the characters hu[l..i] and a hyphen into pre_break(r)
                    minor_tail = NULL;
                    self.set_pre_break(r, NULL);
                    hyf_node = self.new_character(self.hf, self.hyf_char);
                    if hyf_node != NULL {
                        i += 1;
                        c = self.hu[i as usize];
                        self.hu[i as usize] = self.hyf_char;
                        self.free_avail(hyf_node);
                    }
                    while l <= i {
                        l = self.reconstitute(l, i, self.font_bchar[self.hf], NON_CHAR) + 1;
                        if self.link(HOLD_HEAD) > NULL {
                            if minor_tail == NULL {
                                self.set_pre_break(r, self.link(HOLD_HEAD));
                            } else {
                                self.set_link(minor_tail, self.link(HOLD_HEAD));
                            }
                            minor_tail = self.link(HOLD_HEAD);
                            while self.link(minor_tail) > NULL {
                                minor_tail = self.link(minor_tail);
                            }
                        }
                    }
                    if hyf_node != NULL {
                        self.hu[i as usize] = c; // restore the character in the hyphen position
                        l = i;
                        i -= 1;
                    }

                    // §916 Put the characters hu[i+1..] into post_break(r),
                    // appending to this list and to major_tail until
                    // synchronization has been achieved
                    minor_tail = NULL;
                    self.set_post_break(r, NULL);
                    c_loc = 0;
                    if self.bchar_label[self.hf] != NON_ADDRESS {
                        // put left boundary at beginning of new line
                        l -= 1;
                        c = self.hu[l as usize];
                        c_loc = l;
                        self.hu[l as usize] = 256;
                    }
                    while l < j {
                        loop {
                            l = self.reconstitute(l, self.hn, bchar, NON_CHAR) + 1;
                            if c_loc > 0 {
                                self.hu[c_loc as usize] = c;
                                c_loc = 0;
                            }
                            if self.link(HOLD_HEAD) > NULL {
                                if minor_tail == NULL {
                                    self.set_post_break(r, self.link(HOLD_HEAD));
                                } else {
                                    self.set_link(minor_tail, self.link(HOLD_HEAD));
                                }
                                minor_tail = self.link(HOLD_HEAD);
                                while self.link(minor_tail) > NULL {
                                    minor_tail = self.link(minor_tail);
                                }
                            }
                            if l >= j {
                                break;
                            }
                        }
                        while l > j {
                            // §917 Append characters of hu[j..] to major_tail, advancing j
                            j = self.reconstitute(j, self.hn, bchar, NON_CHAR) + 1;
                            self.set_link(major_tail, self.link(HOLD_HEAD));
                            while self.link(major_tail) > NULL {
                                // advance_major_tail
                                major_tail = self.link(major_tail);
                                r_count += 1;
                            }
                        }
                    }

                    // §918 Move pointer s to the end of the current list, and
                    // set replace_count(r) appropriately
                    if r_count > 127 {
                        // we have to forget the discretionary hyphen
                        self.set_link(s, self.link(r));
                        self.set_link(r, NULL);
                        self.flush_node_list(r);
                    } else {
                        self.set_link(s, r);
                        self.set_replace_count(r, r_count);
                    }
                    s = major_tail;

                    self.hyphen_passed = j - 1;
                    self.set_link(HOLD_HEAD, NULL);
                    if !odd(self.hyf[(j - 1) as usize]) {
                        break;
                    }
                }
            }
            if j > self.hn {
                break;
            }
        }
        self.set_link(s, q);

        self.flush_list(self.init_list);
    }
}
