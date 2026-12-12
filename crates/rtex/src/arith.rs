//! [7] Arithmetic with scaled dimensions (tex.web §99–§109).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §101 `two`: 2^{17}, represents 2.00000
pub const TWO: i32 = 0o400000;
/// §101 `unity`: 2^{16}, represents 1.00000
pub const UNITY: i32 = 0o200000;
/// §108 `inf_bad`: infinitely bad value
pub const INF_BAD: i32 = 10000;

impl Globals {
    /// §100 `half` — `function half(x:integer):integer;`
    pub fn half(&mut self, x: i32) -> i32 {
        let _ = (x,);
        self.unported(100)
    }

    /// §102 `round_decimals` — `function round_decimals(k:small_number) : scaled;`
    pub fn round_decimals(&mut self, k: i32) -> i32 {
        let _ = (k,);
        self.unported(102)
    }

    /// §103 `print_scaled` — `procedure print_scaled(s:scaled);`
    pub fn print_scaled(&mut self, s: i32) {
        let _ = (s,);
        self.unported(103)
    }

    /// §105 `mult_and_add` — `function mult_and_add(n:integer;x,y,max_answer:scaled):scaled;`
    pub fn mult_and_add(&mut self, n: i32, x: i32, y: i32, max_answer: i32) -> i32 {
        let _ = (n, x, y, max_answer);
        self.unported(105)
    }

    /// §106 `x_over_n` — `function x_over_n(x:scaled;n:integer):scaled;`
    pub fn x_over_n(&mut self, x: i32, n: i32) -> i32 {
        let _ = (x, n);
        self.unported(106)
    }

    /// §107 `xn_over_d` — `function xn_over_d(x:scaled; n,d:integer):scaled;`
    pub fn xn_over_d(&mut self, x: i32, n: i32, d: i32) -> i32 {
        let _ = (x, n, d);
        self.unported(107)
    }

    /// §108 `badness` — `function badness(t,s:scaled):halfword;`
    pub fn badness(&mut self, t: i32, s: i32) -> i32 {
        let _ = (t, s);
        self.unported(108)
    }
}
