//! [53a] e-TeX expressions `\numexpr`, `\dimexpr`, `\glueexpr`, `\muexpr`
//! and the glue items `\gluestretch`, `\mutoglue`, …
//! (etex.web §1513–§1543).
//!
//! `Process an expression and return` (§1515) and the `Cases for fetching
//! a … value` (§1538, §1539, §1542, §1543) are spliced into
//! `scan_something_internal` (scan.rs).

use crate::globals::Globals;
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1518 `expr_none=0`: `(` seen, or `( <expr> )` seen.
pub const EXPR_NONE: i32 = 0;
/// §1518 `expr_add=1`: `( <expr> +` seen.
pub const EXPR_ADD: i32 = 1;
/// §1518 `expr_sub=2`: `( <expr> -` seen.
pub const EXPR_SUB: i32 = 2;
/// §1518 `expr_mult=3`: `<term> *` seen.
pub const EXPR_MULT: i32 = 3;
/// §1518 `expr_div=4`: `<term> /` seen.
pub const EXPR_DIV: i32 = 4;
/// §1518 `expr_scale=5`: `<term> * <factor> /` seen.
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
    crate::mem_field!(
        /// §1523 `expr_e_field(#)==mem[#+1].int`: saved expression so far.
        expr_e_field, set_expr_e_field, int, set_int, 1
    );
    crate::mem_field!(
        /// §1523 `expr_t_field(#)==mem[#+2].int`: saved term so far.
        expr_t_field, set_expr_t_field, int, set_int, 2
    );
    crate::mem_field!(
        /// §1523 `expr_n_field(#)==mem[#+3].int`: saved numerator.
        expr_n_field, set_expr_n_field, int, set_int, 3
    );

    /// §1517 `scan_expr`: scans and evaluates an expression of level
    /// `cur_val_level`, leaving the value in `cur_val` (a new glue spec
    /// for glue levels).
    /// Example: `\numexpr 7*(3+4)/2\relax` -> `cur_val=25`.
    pub fn scan_expr(&mut self) {
        // etex.ch also counts `expand_depth_count` against `expand_depth`
        // here; both are web2c (tex.ch) variables that neither tex.web nor
        // etex.ch declares, so they are not part of this port.
        let mut l = self.cur_val_level; // type of expression
        let a = self.arith_error; // saved value of arith_error
        let mut b = false; // arith_error of the evaluation so far
        let mut p = NULL; // top of expression stack
        let mut r: i32; // state of expression so far
        let mut s: i32; // state of term so far
        let mut o: i32; // next operation or type of next factor
        let mut e: i32; // expression so far
        let mut t: i32; // term so far
        let mut f: i32; // current factor
        let mut n: i32; // numerator of combined multiplication and division
        // §1518 Scan and evaluate an expression e of type l
        'restart: loop {
            r = EXPR_NONE;
            e = 0;
            s = EXPR_NONE;
            t = 0;
            n = 0;
            'continue_: loop {
                o = if s == EXPR_NONE { l } else { INT_VAL };
                // §1520 Scan a factor f of type o or start a subexpression
                self.get_next_nonblank_noncall();
                if self.cur_tok == OTHER_TOKEN + b'(' as i32 {
                    // §1523 Push the expression stack and goto restart
                    let q = self.get_node(EXPR_NODE_SIZE);
                    self.set_link(q, p);
                    self.set_type(q, l);
                    self.set_subtype(q, 4 * s + r);
                    self.set_expr_e_field(q, e);
                    self.set_expr_t_field(q, t);
                    self.set_expr_n_field(q, n);
                    p = q;
                    l = o;
                    continue 'restart;
                }
                self.back_input();
                if o == INT_VAL {
                    self.scan_int();
                } else if o == DIMEN_VAL {
                    self.scan_normal_dimen();
                } else if o == GLUE_VAL {
                    self.scan_normal_glue();
                } else {
                    self.scan_mu_glue();
                }
                f = self.cur_val;
                // found: (the loop repeats after a pop)
                loop {
                    // §1519 Scan the next operator and set o
                    self.get_next_nonblank_noncall();
                    if self.cur_tok == OTHER_TOKEN + b'+' as i32 {
                        o = EXPR_ADD;
                    } else if self.cur_tok == OTHER_TOKEN + b'-' as i32 {
                        o = EXPR_SUB;
                    } else if self.cur_tok == OTHER_TOKEN + b'*' as i32 {
                        o = EXPR_MULT;
                    } else if self.cur_tok == OTHER_TOKEN + b'/' as i32 {
                        o = EXPR_DIV;
                    } else {
                        o = EXPR_NONE;
                        if p == NULL {
                            if self.cur_cmd != RELAX {
                                self.back_input();
                            }
                        } else if self.cur_tok != OTHER_TOKEN + b')' as i32 {
                            self.print_err("Missing ) inserted for expression");
                            self.help(&[
                                "I was expecting to see `+', `-', `*', `/', or `)'. Didn't.",
                            ]);
                            self.back_error();
                        }
                    }
                    self.arith_error = b;
                    // §1525 Make sure that f is in the proper range
                    if l == INT_VAL || s > EXPR_SUB {
                        if f > INFINITY || f < -INFINITY {
                            self.num_error(&mut f);
                        }
                    } else if l == DIMEN_VAL {
                        // Pascal abs(-2^31) wraps as in 32-bit C TeX
                        if f.wrapping_abs() > MAX_DIMEN {
                            self.num_error(&mut f);
                        }
                    } else if self.width(f).wrapping_abs() > MAX_DIMEN
                        || self.stretch(f).wrapping_abs() > MAX_DIMEN
                        || self.shrink(f).wrapping_abs() > MAX_DIMEN
                    {
                        self.glue_error(&mut f);
                    }
                    match s {
                        // §1526 Cases for evaluation of the current term
                        EXPR_NONE => {
                            // copy the glue unless `)` follows, so that
                            // later steps may modify its components
                            if l >= GLUE_VAL && o != EXPR_NONE {
                                t = self.new_spec(f);
                                self.delete_glue_ref(f);
                                self.normalize_glue(t);
                            } else {
                                t = f;
                            }
                        }
                        // §1530 (expr_m: x:=nx_plus_y(x,f,0))
                        EXPR_MULT => {
                            if o == EXPR_DIV {
                                // `*` then `/`: a scaling operation
                                n = f;
                                o = EXPR_SCALE;
                            } else if l == INT_VAL {
                                t = self.mult_integers(t, f);
                            } else if l == DIMEN_VAL {
                                t = self.nx_plus_y(t, f, 0);
                            } else {
                                let v = self.nx_plus_y(self.width(t), f, 0);
                                self.set_width(t, v);
                                let v = self.nx_plus_y(self.stretch(t), f, 0);
                                self.set_stretch(t, v);
                                let v = self.nx_plus_y(self.shrink(t), f, 0);
                                self.set_shrink(t, v);
                            }
                        }
                        // §1531 (expr_d: x:=quotient(x,f))
                        EXPR_DIV => {
                            if l < GLUE_VAL {
                                t = self.quotient(t, f);
                            } else {
                                let v = self.quotient(self.width(t), f);
                                self.set_width(t, v);
                                let v = self.quotient(self.stretch(t), f);
                                self.set_stretch(t, v);
                                let v = self.quotient(self.shrink(t), f);
                                self.set_shrink(t, v);
                            }
                        }
                        // §1533 (expr_s: x:=fract(x,n,f,max_dimen))
                        EXPR_SCALE => {
                            if l == INT_VAL {
                                t = self.fract(t, n, f, INFINITY);
                            } else if l == DIMEN_VAL {
                                t = self.fract(t, n, f, MAX_DIMEN);
                            } else {
                                let v = self.fract(self.width(t), n, f, MAX_DIMEN);
                                self.set_width(t, v);
                                let v = self.fract(self.stretch(t), n, f, MAX_DIMEN);
                                self.set_stretch(t, v);
                                let v = self.fract(self.shrink(t), n, f, MAX_DIMEN);
                                self.set_shrink(t, v);
                            }
                        }
                        _ => {} // there are no other cases
                    }
                    if o > EXPR_SUB {
                        s = o;
                    } else {
                        // §1527 Evaluate the current expression
                        s = EXPR_NONE;
                        if r == EXPR_NONE {
                            e = t;
                        } else if l == INT_VAL {
                            e = self.add_or_sub(e, t, INFINITY, r == EXPR_SUB);
                        } else if l == DIMEN_VAL {
                            e = self.add_or_sub(e, t, MAX_DIMEN, r == EXPR_SUB);
                        } else {
                            self.add_or_sub_glue(e, t, r == EXPR_SUB);
                        }
                        r = o;
                    }
                    b = self.arith_error;
                    if o != EXPR_NONE {
                        continue 'continue_;
                    }
                    if p == NULL {
                        break 'restart;
                    }
                    // §1524 Pop the expression stack and goto found
                    f = e;
                    let q = p;
                    e = self.expr_e_field(q);
                    t = self.expr_t_field(q);
                    n = self.expr_n_field(q);
                    s = self.subtype(q) / 4;
                    r = self.subtype(q) % 4;
                    l = self.type_(q);
                    p = self.link(q);
                    self.free_node(q, EXPR_NODE_SIZE);
                }
            }
        }
        if b {
            self.print_err("Arithmetic overflow");
            self.help(&[
                "I can't evaluate this expression,",
                "since the result is out of range.",
            ]);
            self.error();
            if l >= GLUE_VAL {
                self.delete_glue_ref(e);
                e = ZERO_GLUE;
                self.add_glue_ref(e);
            } else {
                e = 0;
            }
        }
        self.arith_error = a;
        self.cur_val = e;
        self.cur_val_level = l;
    }

    /// §1522 `scan_normal_glue == scan_glue(glue_val)`.
    /// Example: `\gluestretch 1pt plus 2fil` scans `1pt plus 2fil`.
    pub fn scan_normal_glue(&mut self) {
        self.scan_glue(GLUE_VAL);
    }

    /// §1522 `scan_mu_glue == scan_glue(mu_val)`.
    /// Example: `\mutoglue 3mu` scans `3mu`.
    pub fn scan_mu_glue(&mut self) {
        self.scan_glue(MU_VAL);
    }

    /// §1525 `num_error(#)`: clears a number or dimension and sets
    /// `arith_error`. Example: `f=2^30` in `\dimexpr` -> `f=0`.
    fn num_error(&mut self, v: &mut i32) {
        self.arith_error = true;
        *v = 0;
    }

    /// §1525 `glue_error(#)`: replaces a glue spec by a fresh copy of
    /// `zero_glue` and sets `arith_error`.
    /// Example: a spec with `width=2^30` -> a new `0pt` spec.
    fn glue_error(&mut self, v: &mut i32) {
        self.arith_error = true;
        self.delete_glue_ref(*v);
        *v = self.new_spec(ZERO_GLUE);
    }

    /// §1526 `normalize_glue(#)`: a zero stretch or shrink component
    /// gets order `normal`. Example: `0pt plus 0fil` -> `0pt`.
    fn normalize_glue(&mut self, g: i32) {
        if self.stretch(g) == 0 {
            self.set_stretch_order(g, NORMAL);
        }
        if self.shrink(g) == 0 {
            self.set_shrink_order(g, NORMAL);
        }
    }

    /// §1528 `add_or_sub`: `x+y` (or `x-y` if `negative`), with
    /// `arith_error` and `0` when `|result|>max_answer`.
    /// Example: `add_or_sub(5, 3, infinity, true) -> 2`.
    pub fn add_or_sub(&mut self, x: i32, mut y: i32, max_answer: i32, negative: bool) -> i32 {
        let mut a: i32 = 0; // the answer
        if negative {
            y = y.wrapping_neg();
        }
        if x >= 0 {
            if y <= max_answer.wrapping_sub(x) {
                a = x.wrapping_add(y);
            } else {
                self.num_error(&mut a);
            }
        } else if y >= max_answer.wrapping_neg().wrapping_sub(x) {
            a = x.wrapping_add(y);
        } else {
            self.num_error(&mut a);
        }
        a
    }

    /// §1529 Compute the sum or difference of two glue specs: `e:=e±t`
    /// in place (`e` is a private copy), then `t` is released.
    /// Example: `1pt plus 1fil` + `2pt plus 3pt` -> `3pt plus 1fil`.
    fn add_or_sub_glue(&mut self, e: i32, t: i32, negative: bool) {
        let v = self.add_or_sub(self.width(e), self.width(t), MAX_DIMEN, negative);
        self.set_width(e, v);
        if self.stretch_order(e) == self.stretch_order(t) {
            let v = self.add_or_sub(self.stretch(e), self.stretch(t), MAX_DIMEN, negative);
            self.set_stretch(e, v);
        } else if self.stretch_order(e) < self.stretch_order(t) && self.stretch(t) != 0 {
            self.set_stretch(e, self.stretch(t));
            self.set_stretch_order(e, self.stretch_order(t));
        }
        if self.shrink_order(e) == self.shrink_order(t) {
            let v = self.add_or_sub(self.shrink(e), self.shrink(t), MAX_DIMEN, negative);
            self.set_shrink(e, v);
        } else if self.shrink_order(e) < self.shrink_order(t) && self.shrink(t) != 0 {
            self.set_shrink(e, self.shrink(t));
            self.set_shrink_order(e, self.shrink_order(t));
        }
        self.delete_glue_ref(t);
        self.normalize_glue(e);
    }

    /// §1532 `quotient`: the rounded quotient `n/d` (halves away from 0);
    /// `d=0` sets `arith_error` and gives 0.
    /// Example: `quotient(7, 2) -> 4`, `quotient(-7, 2) -> -4`.
    pub fn quotient(&mut self, mut n: i32, mut d: i32) -> i32 {
        let mut a: i32 = 0; // the answer
        if d == 0 {
            self.num_error(&mut a);
        } else {
            let mut negative; // should the answer be negated?
            if d > 0 {
                negative = false;
            } else {
                d = d.wrapping_neg();
                negative = true;
            }
            if n < 0 {
                n = n.wrapping_neg();
                negative = !negative;
            }
            a = n.wrapping_div(d);
            n = n.wrapping_sub(a.wrapping_mul(d));
            d = n.wrapping_sub(d); // avoid certain compiler optimizations!
            if d.wrapping_add(n) >= 0 {
                a = a.wrapping_add(1);
            }
            if negative {
                a = a.wrapping_neg();
            }
        }
        a
    }

    /// §1534 `fract`: the rounded value of `x*n/d` within `max_answer`
    /// (simulated double precision); too big sets `arith_error`, gives 0.
    /// Example: `fract(10, 2, 3, infinity) -> 7`.
    pub fn fract(&mut self, mut x: i32, mut n: i32, mut d: i32, max_answer: i32) -> i32 {
        // `Some(a)` reaches `done` with the answer, `None` is `too_big`
        let result: Option<i32> = 'done: {
            if d == 0 {
                break 'done None;
            }
            let mut a: i32 = 0; // the answer
            let mut negative; // should the answer be negated?
            if d > 0 {
                negative = false;
            } else {
                d = d.wrapping_neg();
                negative = true;
            }
            if x < 0 {
                x = x.wrapping_neg();
                negative = !negative;
            } else if x == 0 {
                break 'done Some(a);
            }
            if n < 0 {
                n = n.wrapping_neg();
                negative = !negative;
            }
            let mut t = n.wrapping_div(d); // temp variable
            if t > max_answer.wrapping_div(x) {
                break 'done None;
            }
            a = t.wrapping_mul(x);
            n = n.wrapping_sub(t.wrapping_mul(d));
            'found: {
                if n == 0 {
                    break 'found;
                }
                t = x.wrapping_div(d);
                if t > max_answer.wrapping_sub(a).wrapping_div(n) {
                    break 'done None;
                }
                a = a.wrapping_add(t.wrapping_mul(n));
                x = x.wrapping_sub(t.wrapping_mul(d));
                if x == 0 {
                    break 'found;
                }
                if x < n {
                    std::mem::swap(&mut x, &mut n);
                } // now 0<n<=x<d
                // §1535 Compute f=floor(xn/d+1/2)
                let mut f: i32 = 0; // a proper fraction
                let mut r: i32 = (d / 2) - d; // intermediate remainder
                let h: i32 = -r; // smallest integer such that 2*h>=d
                loop {
                    if n % 2 == 1 {
                        r += x;
                        if r >= 0 {
                            r -= d;
                            f += 1;
                        }
                    }
                    n /= 2;
                    if n == 0 {
                        break;
                    }
                    if x < h {
                        x += x;
                    } else {
                        // (x-d)+x instead of (x+x)-d, which could overflow
                        t = x - d;
                        x += t;
                        f += n;
                        if x < n {
                            if x == 0 {
                                break;
                            }
                            std::mem::swap(&mut x, &mut n);
                        }
                    }
                }
                if f > max_answer.wrapping_sub(a) {
                    break 'done None;
                }
                a += f;
            }
            // found:
            if negative {
                a = a.wrapping_neg();
            }
            Some(a)
        };
        match result {
            Some(a) => a,
            None => {
                // too_big: num_error(a)
                let mut a = 0;
                self.num_error(&mut a);
                a
            }
        }
    }
}
