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

/// §105 `nx_plus_y(#)==mult_and_add(#,@'7777777777)` takes `(n,x,y)`.
pub const NX_PLUS_Y_MAX: i32 = 0o7777777777;
/// §105 `mult_integers(#)==mult_and_add(#,0,@'17777777777)` takes `(n,x)`.
pub const MULT_INTEGERS_MAX: i32 = 0o17777777777;

/// §109 `set_glue_ratio_zero(#) == #:=0.0`: store the representation of
/// zero ratio. Example: `set_glue_ratio_zero(&mut g)` -> `g == 0.0`.
#[inline]
pub fn set_glue_ratio_zero(g: &mut f64) {
    *g = 0.0;
}
/// §109 `set_glue_ratio_one(#) == #:=1.0`: store the representation of
/// unit ratio. Example: `set_glue_ratio_one(&mut g)` -> `g == 1.0`.
#[inline]
pub fn set_glue_ratio_one(g: &mut f64) {
    *g = 1.0;
}
/// §109 `float(#) == #`: convert from `glue_ratio` to type `real`.
/// Example: `float(0.5) -> 0.5`.
#[inline]
pub fn float(g: f64) -> f64 {
    g
}
/// §109 `unfloat(#) == #`: convert from `real` to type `glue_ratio`.
/// Example: `unfloat(0.5) -> 0.5`.
#[inline]
pub fn unfloat(g: f64) -> f64 {
    g
}
/// §109 `float_constant(#) == #.0`: convert `integer` constant to `real`.
/// Example: `float_constant(20000) -> 20000.0`.
#[inline]
pub fn float_constant(n: i32) -> f64 {
    n as f64
}
/// Pascal `round(r)`: nearest integer, halves away from zero.
/// Example: `round(2.5) -> 3`, `round(-2.5) -> -3`.
#[inline]
pub fn round(r: f64) -> i32 {
    r.round() as i32
}

/// Pascal `odd(x)`: is `x` odd (also for negative `x`)?
/// Example: `odd(3) -> true`, `odd(-3) -> true`, `odd(0) -> false`.
#[inline]
pub const fn odd(x: i32) -> bool {
    x % 2 != 0
}
/// Pascal `trunc(r)`: the integer part of `r`, truncated toward zero.
/// Example: `trunc(2.7) -> 2`, `trunc(-2.7) -> -2`.
#[inline]
pub fn trunc(r: f64) -> i32 {
    r.trunc() as i32
}

impl Globals {
    /// §100 `half`: half of an integer, rounding odd values up.
    /// Example: `half(3) -> 2`, `half(-3) -> -1`.
    pub fn half(&mut self, x: i32) -> i32 {
        if x % 2 != 0 { (x + 1) / 2 } else { x / 2 }
    }

    /// §102 `round_decimals`: converts the decimal fraction `.dig[0]…dig[k-1]`
    /// to scaled. Example: digits `5` (k=1) -> `32768` (0.5).
    pub fn round_decimals(&mut self, mut k: i32) -> i32 {
        let mut a: i32 = 0;
        while k > 0 {
            k -= 1;
            a = (a + self.dig[k as usize] * TWO) / 10;
        }
        (a + 1) / 2
    }

    /// §103 `print_scaled`: prints scaled real, rounded to five digits.
    /// Example: `print_scaled(65536*3/2)` -> `1.5`.
    pub fn print_scaled(&mut self, mut s: i32) {
        if s < 0 {
            self.print_char(b'-' as i32);
            s = -s; // print the sign, if negative
        }
        self.print_int(s / UNITY); // print the integer part
        self.print_char(b'.' as i32);
        s = 10 * (s % UNITY) + 5;
        let mut delta: i32 = 10;
        loop {
            if delta > UNITY {
                s += 0o100000 - 50000; // round the last digit
            }
            self.print_char(b'0' as i32 + s / UNITY);
            s = 10 * (s % UNITY);
            delta *= 10;
            if s <= delta {
                break;
            }
        }
    }

    /// §105 `mult_and_add`: `n*x+y` with overflow check against `max_answer`.
    /// Example: `mult_and_add(2, 3, 1, NX_PLUS_Y_MAX) -> 7`.
    pub fn mult_and_add(&mut self, mut n: i32, mut x: i32, y: i32, max_answer: i32) -> i32 {
        // Pascal integer overflow wraps as in TeX's 32-bit implementations
        if n < 0 {
            x = x.wrapping_neg();
            n = n.wrapping_neg();
        }
        if n == 0 {
            y
        } else if x <= max_answer.wrapping_sub(y) / n
            && x.wrapping_neg() <= max_answer.wrapping_add(y) / n
        {
            n.wrapping_mul(x).wrapping_add(y)
        } else {
            self.arith_error = true;
            0
        }
    }

    /// §105 `nx_plus_y(n,x,y)`. Example: `nx_plus_y(3, 2, 1) -> 7`.
    #[inline]
    pub fn nx_plus_y(&mut self, n: i32, x: i32, y: i32) -> i32 {
        self.mult_and_add(n, x, y, NX_PLUS_Y_MAX)
    }

    /// §105 `mult_integers(n,x)`. Example: `mult_integers(3, 4) -> 12`.
    #[inline]
    pub fn mult_integers(&mut self, n: i32, x: i32) -> i32 {
        self.mult_and_add(n, x, 0, MULT_INTEGERS_MAX)
    }

    /// §106 `x_over_n`: divide scaled `x` by integer `n`, truncating, and
    /// set `remainder`. Example: `x_over_n(-7, 2) -> -3`, `remainder=-1`.
    pub fn x_over_n(&mut self, mut x: i32, mut n: i32) -> i32 {
        let mut negative = false;
        let result;
        if n == 0 {
            self.arith_error = true;
            result = 0;
            self.remainder = x;
        } else {
            if n < 0 {
                x = x.wrapping_neg();
                n = n.wrapping_neg();
                negative = true;
            }
            if x >= 0 {
                result = x.wrapping_div(n);
                self.remainder = x.wrapping_rem(n);
            } else {
                result = (x.wrapping_neg().wrapping_div(n)).wrapping_neg();
                self.remainder = (x.wrapping_neg().wrapping_rem(n)).wrapping_neg();
            }
        }
        if negative {
            self.remainder = self.remainder.wrapping_neg();
        }
        result
    }

    /// §107 `xn_over_d`: `x*n/d` for `0<=n,d<=2^16`, setting `remainder`.
    /// Example: `xn_over_d(65536, 7227, 100) -> 4736286`.
    pub fn xn_over_d(&mut self, mut x: i32, n: i32, d: i32) -> i32 {
        let positive = if x >= 0 {
            true
        } else {
            x = x.wrapping_neg();
            false
        };
        let t = (x % 0o100000) * n;
        let mut u = (x / 0o100000) * n + (t / 0o100000);
        let v = (u % d) * 0o100000 + (t % 0o100000);
        if u / d >= 0o100000 {
            self.arith_error = true;
        } else {
            u = 0o100000 * (u / d) + (v / d);
        }
        if positive {
            self.remainder = v % d;
            u
        } else {
            self.remainder = -(v % d);
            -u
        }
    }

    /// §108 `badness`: approximately `100(t/s)^3`, given `t>=0`.
    /// Example: `badness(0, 5) -> 0`, `badness(10, 10) -> 100`.
    pub fn badness(&mut self, t: i32, s: i32) -> i32 {
        if t == 0 {
            0
        } else if s <= 0 {
            INF_BAD
        } else {
            let r = if t <= 7230584 {
                (t * 297) / s // 297^3=99.94*2^18
            } else if s >= 1663497 {
                t / (s / 297)
            } else {
                t
            };
            if r > 1290 {
                INF_BAD // 1290^3<2^31<1291^3
            } else {
                (r * r * r + 0o400000) / 0o1000000
            }
        }
    }
}
