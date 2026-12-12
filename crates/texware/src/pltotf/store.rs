//! [7] Storing the property values, pltotf.web §67–§80: header bytes,
//! the sorted dimension lists in `memory`/`link`, and the rounding
//! procedures `min_cover`, `shorten` and `set_indices`.

use super::globals::Globals;
use super::names::{DEPTH, HEIGHT, ITALIC, WIDTH};
use super::numeric::UNITY;
use super::scanning::ch;

/// §70 `check_sum_loc`.
pub const CHECK_SUM_LOC: i32 = 0;
/// §70 `design_size_loc`.
pub const DESIGN_SIZE_LOC: i32 = 4;
/// §70 `coding_scheme_loc`.
pub const CODING_SCHEME_LOC: i32 = 8;
/// §70 `family_loc`.
pub const FAMILY_LOC: i32 = CODING_SCHEME_LOC + 40;
/// §70 `seven_flag_loc`.
pub const SEVEN_FLAG_LOC: i32 = FAMILY_LOC + 20;
/// §70 `face_loc`.
pub const FACE_LOC: i32 = SEVEN_FLAG_LOC + 3;

/// §71 `mem_size`: number of nonzero memory addresses.
pub const MEM_SIZE: i32 = 1028 + 4;

/// §72 `no_tag`: vanilla character.
pub const NO_TAG: i32 = 0;
/// §72 `lig_tag`: character has a ligature/kerning program.
pub const LIG_TAG: i32 = 1;
/// §72 `list_tag`: character has a successor in a charlist.
pub const LIST_TAG: i32 = 2;
/// §72 `ext_tag`: character is extensible.
pub const EXT_TAG: i32 = 3;

impl Globals {
    /// §72 `bchar_label`: `char_remainder[256]`, the beginning of the
    /// ligature program for the left boundary.
    /// Example: `0o77777` until `(LABEL BOUNDARYCHAR)` is read.
    pub fn bchar_label(&self) -> i32 {
        self.char_remainder[256]
    }

    /// §72 `bchar_label:=v`.
    /// Example: `set_bchar_label(nl)` for `LABEL BOUNDARYCHAR`.
    pub fn set_bchar_label(&mut self, v: i32) {
        self.char_remainder[256] = v;
    }

    /// §70 `Set initial values` of the header block and its companions:
    /// coding scheme and family `UNSPECIFIED`, design size 10, one unit.
    /// Example: afterwards `header_bytes[8..20]` is `11 "UNSPECIFIED"`.
    pub fn init_header(&mut self) {
        for d in 0..=18 * 4 - 1 {
            self.header_bytes[d] = 0;
        }
        self.header_bytes[8] = 11;
        for (i, &b) in b"UNSPECIFIED".iter().enumerate() {
            self.header_bytes[9 + i as i32] = ch(b);
        }
        for d in FAMILY_LOC..=FAMILY_LOC + 11 {
            self.header_bytes[d] = self.header_bytes[d - 40];
        }
        self.design_size = 10 * UNITY;
        self.design_units = UNITY;
        self.seven_bit_safe_flag = false;
        self.header_ptr = 18 * 4;
        self.nl = 0;
        self.min_nl = 0;
        self.nk = 0;
        self.ne = 0;
        self.np = 0;
        self.check_sum_specified = false;
        self.bchar = 256;
    }

    /// §74 `Set initial values` of the character tables and the four empty
    /// dimension lists.
    /// Example: afterwards `memory[0]` is the "infinite" `0o17777777777`.
    pub fn init_char_tables(&mut self) {
        self.set_bchar_label(0o77777);
        for c in 0..=255 {
            self.char_wd[c] = 0;
            self.char_ht[c] = 0;
            self.char_dp[c] = 0;
            self.char_ic[c] = 0;
            self.char_tag[c] = NO_TAG;
            self.char_remainder[c] = 0;
        }
        self.memory[0] = 0o17777777777; // an "infinite" element at the end of the lists
        self.memory[WIDTH] = 0;
        self.link[WIDTH] = 0; // width list is empty
        self.memory[HEIGHT] = 0;
        self.link[HEIGHT] = 0; // height list is empty
        self.memory[DEPTH] = 0;
        self.link[DEPTH] = 0; // depth list is empty
        self.memory[ITALIC] = 0;
        self.link[ITALIC] = 0; // italic list is empty
        self.mem_ptr = ITALIC;
    }

    /// §75 `sort_in(h,d)`: inserts dimension `d` into the sorted list with
    /// head `h` unless present; returns its `memory` location (0 for a zero
    /// height, depth or italic correction).
    /// Example: `sort_in(width, 0)` on an empty list -> 5.
    pub fn sort_in(&mut self, h: i32, d: i32) -> i32 {
        if d == 0 && h != WIDTH {
            0
        } else {
            let mut p = h; // the current node of interest
            while d >= self.memory[self.link[p]] {
                p = self.link[p];
            }
            if d == self.memory[p] && p != h {
                p
            } else if self.mem_ptr == MEM_SIZE {
                self.err_print("Memory overflow: more than 1028 widths, etc");
                self.print_ln("Congratulations! It's hard to make this error.");
                p
            } else {
                self.mem_ptr += 1;
                self.memory[self.mem_ptr] = d;
                self.link[self.mem_ptr] = self.link[p];
                self.link[p] = self.mem_ptr;
                self.memory[h] += 1;
                self.mem_ptr
            }
        }
    }

    /// §77 `min_cover(h,d)`: the least number of intervals of width `d` that
    /// cover list `h`; sets `next_d` to the next interval worth trying.
    /// Example: list `1,2,10` with `d=0` -> 3, `next_d=1`.
    pub fn min_cover(&mut self, h: i32, d: i32) -> i32 {
        let mut m = 0; // the current size of the cover being generated
        let mut p = self.link[h]; // the current node of interest
        self.next_d = self.memory[0];
        while p != 0 {
            m += 1;
            let l = self.memory[p]; // the least element covered by the current interval
            while self.memory[self.link[p]] <= l.wrapping_add(d) {
                p = self.link[p];
            }
            p = self.link[p];
            if self.memory[p].wrapping_sub(l) < self.next_d {
                self.next_d = self.memory[p].wrapping_sub(l);
            }
        }
        m
    }

    /// §78 `shorten(h,m)`: the smallest interval `d` such that list `h` can
    /// be covered by at most `m` intervals (0 if it already fits); sets
    /// `excess`.
    /// Example: 20 distinct heights, `m=15` -> some `d>0`, `excess=5`.
    pub fn shorten(&mut self, h: i32, m: i32) -> i32 {
        if self.memory[h] > m {
            self.excess = self.memory[h] - m;
            self.min_cover(h, 0); // k:=min_cover(h,0); only next_d is used
            let mut d = self.next_d; // now the answer is at least d
            let mut k; // the size of a minimum cover
            loop {
                d = d.wrapping_add(d);
                k = self.min_cover(h, d);
                if k <= m {
                    break; // first we ascend rapidly until finding the range
                }
            }
            d /= 2;
            k = self.min_cover(h, d); // now we run through the feasible steps
            while k > m {
                d = self.next_d;
                k = self.min_cover(h, d);
            }
            d
        } else {
            0
        }
    }

    /// §80 `set_indices(h,d)`: numbers the clusters of list `h` (intervals
    /// of width `d`) in `index`, keeps one midpoint per cluster.
    /// Example: list `1,2,10`, `d=1`, `excess=1` -> `index` 1,1,2, list `1,10`.
    pub fn set_indices(&mut self, h: i32, mut d: i32) {
        let mut q = h; // trails one step behind p
        let mut p = self.link[q]; // the current node of interest
        let mut m = 0; // index number of nodes in the current interval
        while p != 0 {
            m += 1;
            let l = self.memory[p]; // least value in the current interval
            self.index[p] = m;
            while self.memory[self.link[p]] <= l.wrapping_add(d) {
                p = self.link[p];
                self.index[p] = m;
                self.excess -= 1;
                if self.excess == 0 {
                    d = 0;
                }
            }
            self.link[q] = p;
            self.memory[p] = l + (self.memory[p] - l) / 2;
            q = p;
            p = self.link[p];
        }
        self.memory[h] = m;
    }
}
