//! [43] Initializing the hyphenation tables (tex.web §942–§966).
//!
//! All of this is INITEX code (`init…tini`). §946 and §951 belong to
//! `initialize` (§8); §945, §952 and §958 are fragments of `init_trie`.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §950 `trie_back(#) == trie[#].lh`: backward links in `trie` holes.
    /// Example: after `set_trie_back(5, 4)` -> `trie_back(5) = 4`.
    #[inline]
    pub fn trie_back(&self, p: i32) -> i32 {
        self.trie[p].lh()
    }
    /// §950 set `trie_back(#)`.
    #[inline]
    pub fn set_trie_back(&mut self, p: i32, v: i32) {
        self.trie[p].set_lh(v)
    }

    /// §944 `new_trie_op`: the op code for the triple `(d, n, v)` of the
    /// current language, allocating a new one only if this triple has not
    /// appeared before for `cur_lang`.
    /// Example: `v' = new_trie_op(0, 1, min_quarterword)`, then
    /// `new_trie_op(3, 2, v')` for the pattern `ab2cde1`.
    pub fn new_trie_op(&mut self, d: i32, n: i32, v: i32) -> i32 {
        let mut h: i32; // trial hash location
        let mut u: i32; // trial op code
        let mut l: i32; // pointer to stored data
        h = (n + 313 * d + 361 * v + 1009 * self.cur_lang).abs() % (TRIE_OP_SIZE + TRIE_OP_SIZE)
            - TRIE_OP_SIZE;
        loop {
            l = self.trie_op_hash[h];
            if l == 0 {
                // empty position found for a new op
                if self.trie_op_ptr == TRIE_OP_SIZE {
                    self.overflow("pattern memory ops", TRIE_OP_SIZE);
                }
                u = self.trie_used[self.cur_lang];
                if u == MAX_QUARTERWORD {
                    self.overflow(
                        "pattern memory ops per language",
                        MAX_QUARTERWORD - MIN_QUARTERWORD,
                    );
                }
                self.trie_op_ptr += 1;
                u += 1;
                self.trie_used[self.cur_lang] = u;
                let ptr = self.trie_op_ptr;
                self.hyf_distance[ptr] = d;
                self.hyf_num[ptr] = n;
                self.hyf_next[ptr] = v;
                self.trie_op_lang[ptr] = self.cur_lang;
                self.trie_op_hash[h] = ptr;
                self.trie_op_val[ptr] = u;
                return u;
            }
            if self.hyf_distance[l] == d
                && self.hyf_num[l] == n
                && self.hyf_next[l] == v
                && self.trie_op_lang[l] == self.cur_lang
            {
                return self.trie_op_val[l];
            }
            if h > -TRIE_OP_SIZE {
                h -= 1;
            } else {
                h = TRIE_OP_SIZE;
            }
        }
    }

    /// §948 `trie_node`: converts linked-trie node `p` to a canonical
    /// form, returning `p` if it is distinct from all nodes seen so far,
    /// else the first equivalent node seen.
    /// Example: two leaves with equal `(c,o,l,r)` -> the first one's index.
    pub fn trie_node(&mut self, p: i32) -> i32 {
        let mut h: i32; // trial hash location
        let mut q: i32; // trial trie node
        h = (self.trie_c[p]
            + 1009 * self.trie_o[p]
            + 2718 * self.trie_l[p]
            + 3142 * self.trie_r[p])
            .abs()
            % TRIE_SIZE;
        loop {
            q = self.trie_hash[h];
            if q == 0 {
                self.trie_hash[h] = p;
                return p;
            }
            if self.trie_c[q] == self.trie_c[p]
                && self.trie_o[q] == self.trie_o[p]
                && self.trie_l[q] == self.trie_l[p]
                && self.trie_r[q] == self.trie_r[p]
            {
                return q;
            }
            if h > 0 {
                h -= 1;
            } else {
                h = TRIE_SIZE;
            }
        }
    }

    /// §949 `compress_trie`: compresses the linked trie rooted at `p` by
    /// identifying equivalent subtries, bottom up (recursive).
    /// Example: `trie_root := compress_trie(trie_root)`.
    pub fn compress_trie(&mut self, p: i32) -> i32 {
        if p == 0 {
            0
        } else {
            let x = self.compress_trie(self.trie_l[p]);
            self.trie_l[p] = x;
            let x = self.compress_trie(self.trie_r[p]);
            self.trie_r[p] = x;
            self.trie_node(p)
        }
    }

    /// §953 `first_fit`: packs the family starting at linked-trie node `p`
    /// into the smallest hole of `trie` where all its characters fit,
    /// setting `trie_ref[p]`.
    /// Example: the first call (the root family) takes location 1.
    pub fn first_fit(&mut self, p: i32) {
        let mut h: i32; // candidate for trie_ref[p]
        let mut z: i32; // runs through holes
        let mut q: i32; // runs through the family starting at p
        let c: i32; // smallest character in the family
        let mut l: i32; // left and right neighbors
        let mut r: i32;
        let mut ll: i32; // upper limit of trie_min updating

        c = so(self.trie_c[p]);
        z = self.trie_min[c]; // get the first conceivably good hole
        'found: loop {
            h = z - c;
            // §954 Ensure that trie_max>=h+256
            if self.trie_max < h + 256 {
                if TRIE_SIZE <= h + 256 {
                    self.overflow("pattern memory", TRIE_SIZE);
                }
                loop {
                    self.trie_max += 1;
                    let tm = self.trie_max;
                    self.trie_taken[tm] = false;
                    self.set_trie_link(tm, tm + 1);
                    self.set_trie_back(tm, tm - 1);
                    if self.trie_max == h + 256 {
                        break;
                    }
                }
            }
            'not_found: {
                if self.trie_taken[h] {
                    break 'not_found;
                }
                // §955 If all characters of the family fit relative to h,
                // then goto found, otherwise goto not_found
                q = self.trie_r[p];
                while q > 0 {
                    if self.trie_link(h + so(self.trie_c[q])) == 0 {
                        break 'not_found;
                    }
                    q = self.trie_r[q];
                }
                break 'found;
            }
            // not_found:
            z = self.trie_link(z); // move to the next hole
        }
        // found: §956 Pack the family into trie relative to h
        self.trie_taken[h] = true;
        self.trie_hash[p] = h; // trie_ref[p]:=h
        q = p;
        loop {
            z = h + so(self.trie_c[q]);
            l = self.trie_back(z);
            r = self.trie_link(z);
            self.set_trie_back(r, l);
            self.set_trie_link(l, r);
            self.set_trie_link(z, 0);
            if l < 256 {
                if z < 256 {
                    ll = z;
                } else {
                    ll = 256;
                }
                loop {
                    self.trie_min[l] = r;
                    l += 1;
                    if l == ll {
                        break;
                    }
                }
            }
            q = self.trie_r[q];
            if q == 0 {
                break;
            }
        }
    }

    /// §957 `trie_pack`: packs the subtries of the family starting at `p`
    /// (recursive; `trie_ref == trie_hash`).
    /// Example: `trie_pack(trie_root)` after `first_fit(trie_root)`.
    pub fn trie_pack(&mut self, p: i32) {
        let mut p = p;
        let mut q: i32; // a local variable that need not be saved on recursive calls
        loop {
            q = self.trie_l[p];
            if q > 0 && self.trie_hash[q] == 0 {
                self.first_fit(q);
                self.trie_pack(q);
            }
            p = self.trie_r[p];
            if p == 0 {
                break;
            }
        }
    }

    /// §959 `trie_fix`: moves `p` and its siblings into their packed
    /// `trie` locations (recursive).
    /// Example: `trie_fix(trie_root)` fills `trie_link/char/op` of the
    /// non-holes.
    pub fn trie_fix(&mut self, p: i32) {
        let mut p = p;
        let mut q: i32; // a local variable that need not be saved on recursive calls
        let mut c: i32; // another one that need not be saved
        let z: i32; // trie reference; this local variable must be saved
        z = self.trie_hash[p]; // trie_ref[p]
        loop {
            q = self.trie_l[p];
            c = so(self.trie_c[p]);
            self.set_trie_link(z + c, self.trie_hash[q]); // trie_ref[q]
            self.set_trie_char(z + c, qi(c));
            self.set_trie_op(z + c, self.trie_o[p]);
            if q > 0 {
                self.trie_fix(q);
            }
            p = self.trie_r[p];
            if p == 0 {
                break;
            }
        }
    }

    /// §960 `new_patterns`: enters the patterns of `\patterns{...}` into
    /// the linked trie (INITEX only, before the trie is packed).
    /// Example: `\patterns{.ab2c}` -> trie path `0 a b c` with op
    /// `new_trie_op(1, 2, min_quarterword)`.
    pub fn new_patterns(&mut self) {
        let mut k: i32; // indices into hc and hyf; not always in small_number range
        let mut l: i32;
        let mut digit_sensed: bool; // should the next digit be treated as a letter?
        let mut v: i32; // trie op code
        let mut p: i32; // nodes of trie traversed during insertion
        let mut q: i32;
        let mut first_child: bool; // is p=trie_l[q]?
        let mut c: i32; // character being inserted

        if self.trie_not_ready {
            self.set_cur_lang();
            self.scan_left_brace(); // a left brace must follow \patterns
            // §961 Enter all of the patterns into a linked trie, until
            // coming to a right brace
            k = 0;
            self.hyf[0] = 0;
            digit_sensed = false;
            'done: loop {
                self.get_x_token();
                match self.cur_cmd {
                    LETTER | OTHER_CHAR => {
                        // §962 Append a new letter or a hyphen level
                        if digit_sensed || self.cur_chr < b'0' as i32 || self.cur_chr > b'9' as i32
                        {
                            if self.cur_chr == b'.' as i32 {
                                self.cur_chr = 0; // edge-of-word delimiter
                            } else {
                                self.cur_chr = self.lc_code(self.cur_chr);
                                if self.cur_chr == 0 {
                                    self.print_err("Nonletter");
                                    self.help(&["(See Appendix H.)"]);
                                    self.error();
                                }
                            }
                            if k < 63 {
                                k += 1;
                                self.hc[k as usize] = self.cur_chr;
                                self.hyf[k as usize] = 0;
                                digit_sensed = false;
                            }
                        } else if k < 63 {
                            self.hyf[k as usize] = self.cur_chr - b'0' as i32;
                            digit_sensed = true;
                        }
                    }
                    SPACER | RIGHT_BRACE => {
                        if k > 0 {
                            // §963 Insert a new pattern into the linked trie
                            // §965 Compute the trie op code, v, and set l:=0
                            if self.hc[1] == 0 {
                                self.hyf[0] = 0;
                            }
                            if self.hc[k as usize] == 0 {
                                self.hyf[k as usize] = 0;
                            }
                            l = k;
                            v = MIN_QUARTERWORD;
                            loop {
                                if self.hyf[l as usize] != 0 {
                                    v = self.new_trie_op(k - l, self.hyf[l as usize], v);
                                }
                                if l > 0 {
                                    l -= 1;
                                } else {
                                    break;
                                }
                            }
                            // done1:
                            q = 0;
                            self.hc[0] = self.cur_lang;
                            while l <= k {
                                c = self.hc[l as usize];
                                l += 1;
                                p = self.trie_l[q];
                                first_child = true;
                                while p > 0 && c > so(self.trie_c[p]) {
                                    q = p;
                                    p = self.trie_r[q];
                                    first_child = false;
                                }
                                if p == 0 || c < so(self.trie_c[p]) {
                                    // §964 Insert a new trie node between q and
                                    // p, and make p point to it
                                    if self.trie_ptr == TRIE_SIZE {
                                        self.overflow("pattern memory", TRIE_SIZE);
                                    }
                                    self.trie_ptr += 1;
                                    self.trie_r[self.trie_ptr] = p;
                                    p = self.trie_ptr;
                                    self.trie_l[p] = 0;
                                    if first_child {
                                        self.trie_l[q] = p;
                                    } else {
                                        self.trie_r[q] = p;
                                    }
                                    self.trie_c[p] = si(c);
                                    self.trie_o[p] = MIN_QUARTERWORD;
                                }
                                q = p; // now node q represents p_1...p_{l-1}
                            }
                            if self.trie_o[q] != MIN_QUARTERWORD {
                                self.print_err("Duplicate pattern");
                                self.help(&["(See Appendix H.)"]);
                                self.error();
                            }
                            self.trie_o[q] = v;
                        }
                        if self.cur_cmd == RIGHT_BRACE {
                            break 'done;
                        }
                        k = 0;
                        self.hyf[0] = 0;
                        digit_sensed = false;
                    }
                    _ => {
                        self.print_err("Bad ");
                        self.print_esc("patterns");
                        self.help(&["(See Appendix H.)"]);
                        self.error();
                    }
                }
            }
            // done:
            if self.saving_hyph_codes() > 0 {
                // §1590 Store hyphenation codes for current language
                // (etex.ch)
                c = self.cur_lang;
                first_child = false;
                p = 0;
                loop {
                    q = p;
                    p = self.trie_r[q];
                    if p == 0 || c <= so(self.trie_c[p]) {
                        break;
                    }
                }
                if p == 0 || c < so(self.trie_c[p]) {
                    // §964 Insert a new trie node between q and p, and make
                    // p point to it
                    if self.trie_ptr == TRIE_SIZE {
                        self.overflow("pattern memory", TRIE_SIZE);
                    }
                    self.trie_ptr += 1;
                    self.trie_r[self.trie_ptr] = p;
                    p = self.trie_ptr;
                    self.trie_l[p] = 0;
                    if first_child {
                        self.trie_l[q] = p;
                    } else {
                        self.trie_r[q] = p;
                    }
                    self.trie_c[p] = si(c);
                    self.trie_o[p] = MIN_QUARTERWORD;
                }
                q = p; // now node q represents cur_lang
                // §1591 Store all current lc_code values
                p = self.trie_l[q];
                first_child = true;
                for c in 0..=255 {
                    if self.lc_code(c) > 0 || (c == 255 && first_child) {
                        if p == 0 {
                            // §964 Insert a new trie node between q and p,
                            // and make p point to it
                            if self.trie_ptr == TRIE_SIZE {
                                self.overflow("pattern memory", TRIE_SIZE);
                            }
                            self.trie_ptr += 1;
                            self.trie_r[self.trie_ptr] = p;
                            p = self.trie_ptr;
                            self.trie_l[p] = 0;
                            if first_child {
                                self.trie_l[q] = p;
                            } else {
                                self.trie_r[q] = p;
                            }
                            self.trie_c[p] = si(c);
                            self.trie_o[p] = MIN_QUARTERWORD;
                        } else {
                            self.trie_c[p] = si(c);
                        }
                        self.trie_o[p] = qi(self.lc_code(c));
                        q = p;
                        p = self.trie_r[q];
                        first_child = false;
                    }
                }
                if first_child {
                    self.trie_l[q] = 0;
                } else {
                    self.trie_r[q] = 0;
                }
            }
        } else {
            self.print_err("Too late for ");
            self.print_esc("patterns");
            self.help(&["All patterns must be given before typesetting begins."]);
            self.error();
            let x = self.scan_toks(false, false);
            self.set_link(GARBAGE, x);
            self.flush_list(self.def_ref);
        }
    }

    /// §966 `init_trie`: sorts the op tables, compresses the linked trie
    /// and packs it into `trie` (root family at location 1); afterwards
    /// no more patterns are accepted.
    /// Example: no `\patterns` at all -> `trie[0..256]` empty,
    /// `trie_max=256`, `trie_not_ready=false`.
    pub fn init_trie(&mut self) {
        let mut j: i32; // all-purpose registers for initialization
        let mut k: i32;
        let mut t: i32;
        let mut r: i32; // used to clean up the packed trie
        let mut s: i32;
        let mut h = MemoryWord(0); // template used to zero out trie's holes

        // §952 Get ready to compress the trie
        // §945 Sort the hyphenation op tables into proper order
        self.op_start[0] = -MIN_QUARTERWORD;
        for j in 1..=255 {
            self.op_start[j] = self.op_start[j - 1] + qo(self.trie_used[j - 1]);
        }
        for j in 1..=self.trie_op_ptr {
            self.trie_op_hash[j] = self.op_start[self.trie_op_lang[j]] + self.trie_op_val[j]; // destination
        }
        j = 1;
        while j <= self.trie_op_ptr {
            while self.trie_op_hash[j] > j {
                k = self.trie_op_hash[j];
                t = self.hyf_distance[k];
                self.hyf_distance[k] = self.hyf_distance[j];
                self.hyf_distance[j] = t;
                t = self.hyf_num[k];
                self.hyf_num[k] = self.hyf_num[j];
                self.hyf_num[j] = t;
                t = self.hyf_next[k];
                self.hyf_next[k] = self.hyf_next[j];
                self.hyf_next[j] = t;
                self.trie_op_hash[j] = self.trie_op_hash[k];
                self.trie_op_hash[k] = k;
            }
            j += 1;
        }
        for p in 0..=TRIE_SIZE {
            self.trie_hash[p] = 0;
        }
        let hroot = self.compress_trie(self.hyph_root()); // etex.ch
        self.set_hyph_root(hroot);
        let root = self.compress_trie(self.trie_l[0]); // identify equivalent subtries
        self.trie_l[0] = root; // trie_root
        for p in 0..=self.trie_ptr {
            self.trie_hash[p] = 0; // trie_ref[p]:=0
        }
        for p in 0..=255 {
            self.trie_min[p] = p + 1;
        }
        self.set_trie_link(0, 1);
        self.trie_max = 0;

        if self.trie_l[0] != 0 {
            self.first_fit(self.trie_l[0]);
            self.trie_pack(self.trie_l[0]);
        }
        if self.hyph_root() != 0 {
            // §1592 Pack all stored hyph_codes (etex.ch)
            if self.trie_l[0] == 0 {
                for p in 0..=255 {
                    self.trie_min[p] = p + 2;
                }
            }
            self.first_fit(self.hyph_root());
            self.trie_pack(self.hyph_root());
            self.hyph_start = self.trie_hash[self.hyph_root()]; // trie_ref[hyph_root]
        }

        // §958 Move the data into trie
        h.set_rh(0);
        h.set_b0(MIN_QUARTERWORD);
        h.set_b1(MIN_QUARTERWORD); // trie_link:=0, trie_op:=min_quarterword, trie_char:=qi(0)
        if self.trie_max == 0 {
            // no patterns were given (etex.ch)
            for r in 0..=256 {
                self.trie[r] = h;
            }
            self.trie_max = 256;
        } else {
            // etex.ch
            if self.hyph_root() > 0 {
                self.trie_fix(self.hyph_root());
            }
            if self.trie_l[0] > 0 {
                self.trie_fix(self.trie_l[0]); // this fixes the non-holes in trie
            }
            r = 0; // now we will zero out all the holes
            loop {
                s = self.trie_link(r);
                self.trie[r] = h;
                r = s;
                if r > self.trie_max {
                    break;
                }
            }
        }
        self.set_trie_char(0, qi(b'?' as i32)); // make trie_char(c)<>c for all c

        self.trie_not_ready = false;
    }
}
