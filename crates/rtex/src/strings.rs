//! [4] String handling (tex.web §38–§53).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// A WEB string argument: either a pool string number (`str_number`) or a
/// WEB string constant written in the source.
///
/// TANGLE turns a one-character constant such as `"="` into its character
/// code and a longer one into a pool string number; `From<&'static str>`
/// does the same split, so `print("=")` takes the `s<256` path of §59 just
/// as in tex.web. Example: `PStr::from("=") -> PStr::Num(61)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PStr {
    /// A `str_number` (including single characters `0..255`).
    Num(i32),
    /// A multi-character WEB string constant.
    Lit(&'static str),
}

impl From<i32> for PStr {
    fn from(s: i32) -> PStr {
        PStr::Num(s)
    }
}

impl From<&'static str> for PStr {
    fn from(s: &'static str) -> PStr {
        if s.len() == 1 {
            PStr::Num(s.as_bytes()[0] as i32)
        } else {
            PStr::Lit(s)
        }
    }
}

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[
    "",
    ".tex",
    ".log",
    ".dvi",
    ".fmt",
    "texput",
    "nullfont",
    " (INITEX)",
    "inaccessible",
    "endwrite",
    "notexpanded:",
    "FONT",
    "TeXinputs/",
    "TeXfonts/",
    ".tfm",
    "endtemplate",
];

/// §51 stand-in for `TEX.POOL`: every module's `POOL`, in tex.web chapter
/// order. TANGLE gives WEB string constants pool numbers at compile time;
/// rtex enters the constants that tex.web uses as `str_number` values
/// after the 256 single-character strings (duplicates once), so they lie
/// below `init_str_ptr` and are never flushed. Primitive names enter the
/// pool through `primitive` (§264) instead.
/// Example: `g.s(".tex")` returns the number preloaded for `".tex"`.
pub const POOL_STRINGS: &[&[&str]] = &[
    crate::chars::POOL,
    crate::io::POOL,
    crate::strings::POOL,
    crate::printing::POOL,
    crate::errors::POOL,
    crate::arith::POOL,
    crate::packed::POOL,
    crate::memory::POOL,
    crate::nodes::POOL,
    crate::mem_layout::POOL,
    crate::display::POOL,
    crate::destroy::POOL,
    crate::copy::POOL,
    crate::commands::POOL,
    crate::nest::POOL,
    crate::eqtb::POOL,
    crate::hash::POOL,
    crate::save::POOL,
    crate::tokens::POOL,
    crate::syntax::POOL,
    crate::input_stack::POOL,
    crate::input_maint::POOL,
    crate::scanner::POOL,
    crate::expand::POOL,
    crate::scan::POOL,
    crate::build_tokens::POOL,
    crate::conditional::POOL,
    crate::files::POOL,
    crate::tfm::POOL,
    crate::dvi::POOL,
    crate::shipout::POOL,
    crate::pack::POOL,
    crate::math_struct::POOL,
    crate::math_sub::POOL,
    crate::mlist::POOL,
    crate::align::POOL,
    crate::linebreak::POOL,
    crate::linebreak_post::POOL,
    crate::prehyph::POOL,
    crate::posthyph::POOL,
    crate::hyphen::POOL,
    crate::trie_init::POOL,
    crate::vsplit::POOL,
    crate::page::POOL,
    crate::main_control::POOL,
    crate::build_boxes::POOL,
    crate::build_math::POOL,
    crate::mode_indep::POOL,
    crate::dump::POOL,
    crate::main_program::POOL,
    crate::debug::POOL,
    crate::extensions::POOL,
    crate::etex_mode::POOL,
    crate::etex_trace::POOL,
    crate::etex_tokens::POOL,
    crate::etex_texxet::POOL,
    crate::etex_pseudo::POOL,
    crate::etex_cond::POOL,
    crate::etex_expr::POOL,
    crate::etex_sparse::POOL,
    crate::etex_para::POOL,
    crate::pdftex::POOL,
];

/// The preloaded constants of [`POOL_STRINGS`] in order, duplicates removed.
/// Example: `pool_order()[0] == ""`.
fn pool_order() -> &'static [&'static str] {
    static ORDER: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    ORDER.get_or_init(|| {
        let mut v: Vec<&'static str> = Vec::new();
        for lit in POOL_STRINGS.iter().flat_map(|p| p.iter()) {
            if !v.contains(lit) {
                v.push(lit);
            }
        }
        v
    })
}

/// TANGLE's compile-time numbering of the preloaded constants: the k-th
/// entry of [`pool_order`] is string number `256+k`, the number that
/// `get_strings_started` gives it, so `s()` works before the pool exists
/// (as WEB constants do). Example: `pool_literals()[""] == 256`.
fn pool_literals() -> &'static std::collections::HashMap<&'static str, i32> {
    static MAP: std::sync::OnceLock<std::collections::HashMap<&'static str, i32>> =
        std::sync::OnceLock::new();
    MAP.get_or_init(|| {
        pool_order()
            .iter()
            .enumerate()
            .map(|(k, &lit)| (lit, 256 + k as i32))
            .collect()
    })
}

/// The string-pool check value that TANGLE writes as `@$` (§53, checked by
/// §1307/§1308: "check that strings are the same"). rtex has no
/// `TEX.POOL`; its pool constants are [`pool_order`], so the check value
/// is computed over them (length and characters of each string, in
/// order) with TANGLE's recurrence `c:=c+c+x` modulo `check_sum_prime`
/// (2^29-73), starting at 271828. A format written by an rtex with other
/// pool constants is rejected. Example: same build -> same value.
pub fn pool_check_sum() -> i32 {
    /// TANGLE's `check_sum_prime`, `@'3777777667`.
    const CHECK_SUM_PRIME: i64 = 0o3777777667;
    let mut c: i64 = 271828;
    let mut fold = |x: i64| {
        c = c + c + x;
        while c > CHECK_SUM_PRIME {
            c -= CHECK_SUM_PRIME;
        }
    };
    for lit in pool_order() {
        fold(lit.len() as i64);
        for b in lit.bytes() {
            fold(b as i64);
        }
    }
    c as i32
}

/// §40 `length(#)==(str_start[#+1]-str_start[#])`, as a method below.
/// §38 `si(#) == #`: convert from `ASCII_code` to `packed_ASCII_code`.
/// Example: `si(65) -> 65`.
#[inline]
pub const fn si(x: i32) -> i32 {
    x
}
/// §38 `so(#) == #`: convert from `packed_ASCII_code` to `ASCII_code`.
/// Example: `so(65) -> 65`.
#[inline]
pub const fn so(x: i32) -> i32 {
    x
}

impl Globals {
    /// §40 `length`: the number of characters in string number `s`.
    /// Example: `length(s(".tex")) -> 4`.
    #[inline]
    pub fn length(&self, s: i32) -> i32 {
        self.str_start[s + 1] - self.str_start[s]
    }

    /// §41 `cur_length`: the length of the current (unfinished) string.
    #[inline]
    pub fn cur_length(&self) -> i32 {
        self.pool_ptr - self.str_start[self.str_ptr]
    }

    /// §42 `append_char`: put `ASCII_code` `c` at the end of `str_pool`.
    #[inline]
    pub fn append_char(&mut self, c: i32) {
        self.str_pool[self.pool_ptr] = c as u8;
        self.pool_ptr += 1;
    }

    /// §42 `flush_char`: forget the last character in the pool.
    #[inline]
    pub fn flush_char(&mut self) {
        self.pool_ptr -= 1;
    }

    /// §42 `str_room`: make sure that the pool hasn't overflowed.
    /// Example: `str_room(10)` with room -> returns; else `overflow`.
    #[inline]
    pub fn str_room(&mut self, n: i32) {
        if self.pool_ptr + n > POOL_SIZE {
            self.overflow("pool size", POOL_SIZE - self.init_pool_ptr);
        }
    }

    /// §43 `make_string`: current string enters the pool.
    /// Example: after appending `"ab"` -> the new string's number.
    pub fn make_string(&mut self) -> i32 {
        if self.str_ptr == MAX_STRINGS {
            self.overflow("number of strings", MAX_STRINGS - self.init_str_ptr);
        }
        self.str_ptr += 1;
        self.str_start[self.str_ptr] = self.pool_ptr;
        self.str_ptr - 1
    }

    /// §44 `flush_string`: destroy the most recently made string.
    #[inline]
    pub fn flush_string(&mut self) {
        self.str_ptr -= 1;
        self.pool_ptr = self.str_start[self.str_ptr];
    }

    /// §45 `str_eq_buf`: does string `s` match `buffer[k..]`?
    /// Example: `s="par"`, buffer `"par"` at `k` -> `true`.
    pub fn str_eq_buf(&mut self, s: i32, mut k: i32) -> bool {
        let mut j = self.str_start[s];
        while j < self.str_start[s + 1] {
            if self.str_pool[j] as i32 != self.buffer[k] {
                return false;
            }
            j += 1;
            k += 1;
        }
        true
    }

    /// §46 `str_eq_str`: compares two strings in the string pool.
    /// Example: two copies of `"cmr10"` -> `true`.
    pub fn str_eq_str(&mut self, s: i32, t: i32) -> bool {
        if self.length(s) != self.length(t) {
            return false;
        }
        let mut j = self.str_start[s];
        let mut k = self.str_start[t];
        while j < self.str_start[s + 1] {
            if self.str_pool[j] != self.str_pool[k] {
                return false;
            }
            j += 1;
            k += 1;
        }
        true
    }

    /// §47 `get_strings_started`: initializes the string pool, but returns
    /// `false` if something goes wrong. §48 makes the first 256 strings;
    /// §51–§53 (reading `TEX.POOL`) become entering [`POOL_STRINGS`].
    /// Example: fresh `Globals` -> `true`, `str_ptr = 256 + POOL_STRINGS.len()`.
    pub fn get_strings_started(&mut self) -> bool {
        self.pool_ptr = 0;
        self.str_ptr = 0;
        self.str_start[0] = 0;
        // §48 Make the first 256 strings
        for k in 0..256 {
            if k < b' ' as i32 || k > b'~' as i32 {
                // §49 Character k cannot be printed
                self.append_char(b'^' as i32);
                self.append_char(b'^' as i32);
                if k < 0o100 {
                    self.append_char(k + 0o100);
                } else if k < 0o200 {
                    self.append_char(k - 0o100);
                } else {
                    self.app_lc_hex(k / 16);
                    self.app_lc_hex(k % 16);
                }
            } else {
                self.append_char(k);
            }
            self.make_string();
        }
        // §51 Read the other strings (here: the preloaded WEB constants, in
        // the order that `pool_literals` numbers them)
        for &lit in pool_order() {
            let l = lit.len() as i32;
            if self.pool_ptr + l + STRING_VACANCIES > POOL_SIZE {
                self.term_out.write(b"! You have to increase POOLSIZE.");
                self.term_out.write_ln();
                return false;
            }
            for b in lit.bytes() {
                self.append_char(self.xord[b as i32]);
            }
            let g = self.make_string();
            debug_assert_eq!(g, self.s(lit));
        }
        true
    }

    /// §48 `app_lc_hex`: append a lowercase hex digit. Example: `11 -> 'b'`.
    fn app_lc_hex(&mut self, l: i32) {
        if l < 10 {
            self.append_char(l + b'0' as i32);
        } else {
            self.append_char(l - 10 + b'a' as i32);
        }
    }

    /// The `str_number` TANGLE would have given the WEB constant `lit`:
    /// its character code for one character, else its preloaded number.
    /// Example: `s("=") -> 61`, `s(".tex") -> 256+2`.
    pub fn s(&self, lit: &'static str) -> i32 {
        if lit.len() == 1 {
            return lit.as_bytes()[0] as i32;
        }
        match pool_literals().get(lit) {
            Some(&n) => n,
            None => panic!("rtex: WEB string {lit:?} is missing from POOL_STRINGS"),
        }
    }
}
