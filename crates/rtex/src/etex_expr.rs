//! [53a] e-TeX expressions `\numexpr`, `\dimexpr`, `\glueexpr`, `\muexpr`
//! and the glue items `\gluestretch`, `\mutoglue`, …
//! (etex.web §1513–§1543).
//!
//! `Process an expression and return` (§1515) and the `Cases for fetching
//! a … value` (§1538, §1539, §1542, §1543) are spliced into
//! `scan_something_internal` (scan.rs).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1519 `expr_none=0`: `(` seen, or `( <expr> )` seen.
pub const EXPR_NONE: i32 = 0;
/// §1519 `expr_add=1`: `( <expr> +` seen.
pub const EXPR_ADD: i32 = 1;
/// §1519 `expr_sub=2`: `( <expr> -` seen.
pub const EXPR_SUB: i32 = 2;
/// §1519 `expr_mult=3`: `<term> *` seen.
pub const EXPR_MULT: i32 = 3;
/// §1519 `expr_div=4`: `<term> /` seen.
pub const EXPR_DIV: i32 = 4;
/// §1519 `expr_scale=5`: `<term> * <factor> /` seen.
pub const EXPR_SCALE: i32 = 5;
/// §1523 `expr_node_size=4`: number of words in stack entry for
/// subexpressions.
pub const EXPR_NODE_SIZE: i32 = 4;
/// §1536 `glue_stretch_order_code=eTeX_int+6`: `\gluestretchorder`.
pub const GLUE_STRETCH_ORDER_CODE: i32 = ETEX_INT + 6;
/// §1536 `glue_shrink_order_code=eTeX_int+7`: `\glueshrinkorder`.
pub const GLUE_SHRINK_ORDER_CODE: i32 = ETEX_INT + 7;
/// §1536 `glue_stretch_code=eTeX_dim+7`: `\gluestretch`.
pub const GLUE_STRETCH_CODE: i32 = ETEX_DIM + 7;
/// §1536 `glue_shrink_code=eTeX_dim+8`: `\glueshrink`.
pub const GLUE_SHRINK_CODE: i32 = ETEX_DIM + 8;
/// §1540 `mu_to_glue_code=eTeX_glue`: `\mutoglue`.
pub const MU_TO_GLUE_CODE: i32 = ETEX_GLUE;
/// §1540 `glue_to_mu_code=eTeX_mu`: `\gluetomu`.
pub const GLUE_TO_MU_CODE: i32 = ETEX_MU;

impl Globals {
    /// §1517 `scan_expr`: scans and evaluates an expression of level
    /// `cur_val_level`, leaving the value in `cur_val` (a new glue spec
    /// for glue levels).
    /// Example: `\numexpr 7*(3+4)/2\relax` -> `cur_val=25`.
    pub fn scan_expr(&mut self) {
        self.unported(1517)
    }

    /// §1522 `scan_normal_glue == scan_glue(glue_val)`.
    /// Example: `\gluestretch 1pt plus 2fil` scans `1pt plus 2fil`.
    pub fn scan_normal_glue(&mut self) {
        self.unported(1522)
    }

    /// §1522 `scan_mu_glue == scan_glue(mu_val)`.
    /// Example: `\mutoglue 3mu` scans `3mu`.
    pub fn scan_mu_glue(&mut self) {
        self.unported(1522)
    }

    /// §1528 `add_or_sub`: `x+y` (or `x-y` if `negative`), with
    /// `arith_error` and `0` when `|result|>max_answer`.
    /// Example: `add_or_sub(5, 3, infinity, true) -> 2`.
    pub fn add_or_sub(&mut self, x: i32, y: i32, max_answer: i32, negative: bool) -> i32 {
        let _ = (x, y, max_answer, negative);
        self.unported(1528)
    }

    /// §1532 `quotient`: the rounded quotient `n/d` (halves away from 0).
    /// Example: `quotient(7, 2) -> 4`.
    pub fn quotient(&mut self, n: i32, d: i32) -> i32 {
        let _ = (n, d);
        self.unported(1532)
    }

    /// §1534 `fract`: the rounded value of `x*n/d` within `max_answer`.
    /// Example: `fract(10, 2, 3, infinity) -> 7`.
    pub fn fract(&mut self, x: i32, n: i32, d: i32, max_answer: i32) -> i32 {
        let _ = (x, n, d, max_answer);
        self.unported(1534)
    }
}
