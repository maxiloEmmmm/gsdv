//! [8] Packed data (tex.web §110–§114).
//!
//! The Pascal variant record `memory_word` (§113) is one 64-bit cell with
//! overlapping views, laid out like this:
//!
//! ```text
//! bits 63..48 | 47..32 | 31..16 | 15..0
//! hh.b1       | hh.b0  |   hh.rh (32 bits)
//!   hh.lh (32 bits)    |   int / sc (32 bits)
//! qqqq.b1     | qqqq.b0| qqqq.b3| qqqq.b2
//! gr: all 64 bits (f64)
//! ```
//!
//! So `hh.b0`/`hh.b1` overlap `hh.lh` as in §113, `int` overlaps `hh.rh`,
//! and `qqqq.b0`/`qqqq.b1` coincide with `hh.b0`/`hh.b1`. tex.web never
//! relies on a particular overlap; this one is simply the usual one.
//! All views read and write `i32` (Pascal `integer`) so WEB arithmetic
//! needs no casts; quarterwords are stored in 16 bits.

use std::ops::{Index, IndexMut};

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §110 `max_halfword`: largest allowable value in a `halfword`.
/// tex.web: 65535. rtex: `0xFFFFFFF`, web2c's value; a halfword view
/// (`lh`, `rh`) holds 32 bits (see the layout above), and §111/§290
/// require `cs_token_flag+undefined_control_sequence`, `mem_max`,
/// `max_strings`, `save_size` and `buf_size` to fit, which LaTeX's
/// capacities (constants.rs) exceed at 65535.
#[cfg(not(feature = "trip"))]
pub const MAX_HALFWORD: i32 = 0x0FFF_FFFF;
/// §110 `max_halfword` (tex.web: 65535).
#[cfg(feature = "trip")]
pub const MAX_HALFWORD: i32 = 65535;
/// §110 `max_quarterword`: largest allowable value in a `quarterword`
pub const MAX_QUARTERWORD: i32 = 255;
/// §110 `min_halfword`: smallest allowable value in a `halfword`
pub const MIN_HALFWORD: i32 = 0;
/// §110 `min_quarterword`: smallest allowable value in a `quarterword`
pub const MIN_QUARTERWORD: i32 = 0;

/// §113 `memory_word`: one word of `mem`, `eqtb`, `font_info`,
/// `save_stack`, `trie` (as `two_halves`) or the format file.
///
/// Example: `w.set_rh(5); w.rh() -> 5`, `w.set_sc(-3); w.sc() -> -3`.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct MemoryWord(pub u64);

/// §113 `two_halves`: the same 64-bit cell used where tex.web declares a
/// plain `two_halves` array (`hash`, `trie`).
pub type TwoHalves = MemoryWord;

/// §113 `four_quarters`: the same 64-bit cell used for `qqqq` values
/// (`char_info`, `font_check`, `null_character`, `null_delimiter`).
pub type FourQuarters = MemoryWord;

impl MemoryWord {
    /// §113 `hh.rh`: right halfword. Example: after `set_rh(7)` -> `7`.
    #[inline]
    pub fn rh(self) -> i32 {
        self.0 as u32 as i32
    }
    /// §113 set `hh.rh`. Example: `set_rh(-1)` keeps `lh` intact.
    #[inline]
    pub fn set_rh(&mut self, v: i32) {
        self.0 = (self.0 & 0xFFFF_FFFF_0000_0000) | (v as u32 as u64);
    }
    /// §113 `hh.lh`: left halfword (overlaps `b0`, `b1`).
    #[inline]
    pub fn lh(self) -> i32 {
        (self.0 >> 32) as u32 as i32
    }
    /// §113 set `hh.lh`.
    #[inline]
    pub fn set_lh(&mut self, v: i32) {
        self.0 = (self.0 & 0x0000_0000_FFFF_FFFF) | ((v as u32 as u64) << 32);
    }
    /// §113 `hh.b0` / `qqqq.b0`: bits 32..48.
    #[inline]
    pub fn b0(self) -> i32 {
        ((self.0 >> 32) & 0xFFFF) as i32
    }
    /// §113 set `hh.b0` / `qqqq.b0`.
    #[inline]
    pub fn set_b0(&mut self, v: i32) {
        self.0 = (self.0 & !(0xFFFF << 32)) | (((v as u64) & 0xFFFF) << 32);
    }
    /// §113 `hh.b1` / `qqqq.b1`: bits 48..64.
    #[inline]
    pub fn b1(self) -> i32 {
        ((self.0 >> 48) & 0xFFFF) as i32
    }
    /// §113 set `hh.b1` / `qqqq.b1`.
    #[inline]
    pub fn set_b1(&mut self, v: i32) {
        self.0 = (self.0 & !(0xFFFF << 48)) | (((v as u64) & 0xFFFF) << 48);
    }
    /// §113 `qqqq.b2`: bits 0..16.
    #[inline]
    pub fn b2(self) -> i32 {
        (self.0 & 0xFFFF) as i32
    }
    /// §113 set `qqqq.b2`.
    #[inline]
    pub fn set_b2(&mut self, v: i32) {
        self.0 = (self.0 & !0xFFFF) | ((v as u64) & 0xFFFF);
    }
    /// §113 `qqqq.b3`: bits 16..32.
    #[inline]
    pub fn b3(self) -> i32 {
        ((self.0 >> 16) & 0xFFFF) as i32
    }
    /// §113 set `qqqq.b3`.
    #[inline]
    pub fn set_b3(&mut self, v: i32) {
        self.0 = (self.0 & !(0xFFFF << 16)) | (((v as u64) & 0xFFFF) << 16);
    }
    /// §113 `int`: the integer view (shares bits with `rh`).
    #[inline]
    pub fn int(self) -> i32 {
        self.rh()
    }
    /// §113 set `int`.
    #[inline]
    pub fn set_int(&mut self, v: i32) {
        self.set_rh(v)
    }
    /// §113 `sc`: `scaled` data is equivalent to `int`.
    #[inline]
    pub fn sc(self) -> i32 {
        self.rh()
    }
    /// §113 set `sc`.
    #[inline]
    pub fn set_sc(&mut self, v: i32) {
        self.set_rh(v)
    }
    /// §113 `gr`: the `glue_ratio` (Pascal `real`, here `f64`) view.
    #[inline]
    pub fn gr(self) -> f64 {
        f64::from_bits(self.0)
    }
    /// §113 set `gr`.
    #[inline]
    pub fn set_gr(&mut self, v: f64) {
        self.0 = v.to_bits()
    }
    /// Builds a `four_quarters` value `(b0,b1,b2,b3)`.
    /// Example: `qqqq(1,2,3,4).b3() -> 4`.
    pub fn qqqq(b0: i32, b1: i32, b2: i32, b3: i32) -> MemoryWord {
        let mut w = MemoryWord(0);
        w.set_b0(b0);
        w.set_b1(b1);
        w.set_b2(b2);
        w.set_b3(b3);
        w
    }
}

/// A Pascal `array[lo..hi] of T`, indexed by `i32` exactly as in tex.web
/// (e.g. `mem[mem_min..mem_max]`, `trie_op_hash[-trie_op_size..]`).
///
/// Example: `PArray::new(-2, 2, 0)[-2] -> 0`.
#[derive(Clone, Debug)]
pub struct PArray<T> {
    /// Lowest legal index (`lo`).
    pub lo: i32,
    /// Storage for `lo..=hi`.
    pub v: Vec<T>,
}

impl<T: Clone> PArray<T> {
    /// Allocates `array[lo..hi]` filled with `init`.
    /// Example: `PArray::new(1, 3, 0u8).v.len() -> 3`.
    pub fn new(lo: i32, hi: i32, init: T) -> Self {
        PArray {
            lo,
            v: vec![init; (hi - lo + 1).max(0) as usize],
        }
    }
}

impl<T> Index<i32> for PArray<T> {
    type Output = T;
    #[inline]
    fn index(&self, i: i32) -> &T {
        &self.v[(i - self.lo) as usize]
    }
}

impl<T> IndexMut<i32> for PArray<T> {
    #[inline]
    fn index_mut(&mut self, i: i32) -> &mut T {
        &mut self.v[(i - self.lo) as usize]
    }
}

/// §112 `qi`: put an `eight_bits` item into a quarterword. `qi(65) -> 65`.
#[inline]
pub const fn qi(x: i32) -> i32 {
    x + MIN_QUARTERWORD
}
/// §112 `qo`: take an `eight_bits` item out of a quarterword. `qo(65) -> 65`.
#[inline]
pub const fn qo(x: i32) -> i32 {
    x - MIN_QUARTERWORD
}
/// §112 `hi`: put a sixteen-bit item into a halfword. `hi(9) -> 9`.
#[inline]
pub const fn hi(x: i32) -> i32 {
    x + MIN_HALFWORD
}
/// §112 `ho`: take a sixteen-bit item from a halfword. `ho(9) -> 9`.
#[inline]
pub const fn ho(x: i32) -> i32 {
    x - MIN_HALFWORD
}

impl Globals {
    /// §114 `print_word` (debug): prints `w` in all ways.
    /// Example: `print_word(MemoryWord(5))` -> `5 0.00008 …`.
    pub fn print_word(&mut self, w: MemoryWord) {
        self.print_int(w.int());
        self.print_char(b' ' as i32);
        self.print_scaled(w.sc());
        self.print_char(b' ' as i32);
        self.print_scaled(round(UNITY as f64 * float(w.gr())));
        self.print_ln();
        self.print_int(w.lh());
        self.print_char(b'=' as i32);
        self.print_int(w.b0());
        self.print_char(b':' as i32);
        self.print_int(w.b1());
        self.print_char(b';' as i32);
        self.print_int(w.rh());
        self.print_char(b' ' as i32);
        self.print_int(w.b0());
        self.print_char(b':' as i32);
        self.print_int(w.b1());
        self.print_char(b':' as i32);
        self.print_int(w.b2());
        self.print_char(b':' as i32);
        self.print_int(w.b3());
    }
}
