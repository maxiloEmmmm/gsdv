//! [35] Subroutines for math mode (tex.web §699–§718).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §699 `script_script_size`: size code for the smallest size in a family
pub const SCRIPT_SCRIPT_SIZE: i32 = 32;
/// §699 `script_size`: size code for the medium size in a family
pub const SCRIPT_SIZE: i32 = 16;
/// §699 `text_size`: size code for the largest size in a family
pub const TEXT_SIZE: i32 = 0;
/// §700 `total_mathsy_params`.
pub const TOTAL_MATHSY_PARAMS: i32 = 22;
/// §701 `total_mathex_params`.
pub const TOTAL_MATHEX_PARAMS: i32 = 13;

/// §702 `cramped_style(#)==2*(# div 2)+cramped`: cramp the style.
/// Example: `cramped_style(text_style) -> 3`.
#[inline]
pub const fn cramped_style(c: i32) -> i32 {
    2 * (c / 2) + CRAMPED
}
/// §702 `sub_style(#)==2*(# div 4)+script_style+cramped`: smaller and cramped.
/// Example: `sub_style(display_style) -> 5`.
#[inline]
pub const fn sub_style(c: i32) -> i32 {
    2 * (c / 4) + SCRIPT_STYLE + CRAMPED
}
/// §702 `sup_style(#)==2*(# div 4)+script_style+(# mod 2)`: smaller.
/// Example: `sup_style(text_style) -> 4`.
#[inline]
pub const fn sup_style(c: i32) -> i32 {
    2 * (c / 4) + SCRIPT_STYLE + (c % 2)
}
/// §702 `num_style(#)==#+2-2*(# div 6)`: smaller unless already script-script.
/// Example: `num_style(display_style) -> 2`.
#[inline]
pub const fn num_style(c: i32) -> i32 {
    c + 2 - 2 * (c / 6)
}
/// §702 `denom_style(#)==2*(# div 2)+cramped+2-2*(# div 6)`: smaller, cramped.
/// Example: `denom_style(display_style) -> 3`.
#[inline]
pub const fn denom_style(c: i32) -> i32 {
    2 * (c / 2) + CRAMPED + 2 - 2 * (c / 6)
}

impl Globals {
    /// §700 `mathsy(#)==font_info[#+param_base[fam_fnt(2+size)]].sc`:
    /// math-symbol parameter `k` of family 2 at size code `size`.
    /// Example: `mathsy(22, text_size)` is `axis_height(text_size)`.
    #[inline]
    pub fn mathsy(&self, k: i32, size: i32) -> i32 {
        self.font_info[k + self.param_base[self.fam_fnt(2 + size)]].sc()
    }
    /// §700 `math_x_height==mathsy(5)`: height of `x`.
    #[inline]
    pub fn math_x_height(&self, size: i32) -> i32 {
        self.mathsy(5, size)
    }
    /// §700 `math_quad==mathsy(6)`: `18mu`.
    #[inline]
    pub fn math_quad(&self, size: i32) -> i32 {
        self.mathsy(6, size)
    }
    /// §700 `num1==mathsy(8)`: numerator shift-up in display styles.
    #[inline]
    pub fn num1(&self, size: i32) -> i32 {
        self.mathsy(8, size)
    }
    /// §700 `num2==mathsy(9)`: numerator shift-up in non-display, non-`\atop`.
    #[inline]
    pub fn num2(&self, size: i32) -> i32 {
        self.mathsy(9, size)
    }
    /// §700 `num3==mathsy(10)`: numerator shift-up in non-display `\atop`.
    #[inline]
    pub fn num3(&self, size: i32) -> i32 {
        self.mathsy(10, size)
    }
    /// §700 `denom1==mathsy(11)`: denominator shift-down in display styles.
    #[inline]
    pub fn denom1(&self, size: i32) -> i32 {
        self.mathsy(11, size)
    }
    /// §700 `denom2==mathsy(12)`: denominator shift-down in non-display styles.
    #[inline]
    pub fn denom2(&self, size: i32) -> i32 {
        self.mathsy(12, size)
    }
    /// §700 `sup1==mathsy(13)`: superscript shift-up in uncramped display style.
    #[inline]
    pub fn sup1(&self, size: i32) -> i32 {
        self.mathsy(13, size)
    }
    /// §700 `sup2==mathsy(14)`: superscript shift-up in uncramped non-display.
    #[inline]
    pub fn sup2(&self, size: i32) -> i32 {
        self.mathsy(14, size)
    }
    /// §700 `sup3==mathsy(15)`: superscript shift-up in cramped styles.
    #[inline]
    pub fn sup3(&self, size: i32) -> i32 {
        self.mathsy(15, size)
    }
    /// §700 `sub1==mathsy(16)`: subscript shift-down if superscript is absent.
    #[inline]
    pub fn sub1(&self, size: i32) -> i32 {
        self.mathsy(16, size)
    }
    /// §700 `sub2==mathsy(17)`: subscript shift-down if superscript is present.
    #[inline]
    pub fn sub2(&self, size: i32) -> i32 {
        self.mathsy(17, size)
    }
    /// §700 `sup_drop==mathsy(18)`: superscript baseline below top of large box.
    #[inline]
    pub fn sup_drop(&self, size: i32) -> i32 {
        self.mathsy(18, size)
    }
    /// §700 `sub_drop==mathsy(19)`: subscript baseline below bottom of large box.
    #[inline]
    pub fn sub_drop(&self, size: i32) -> i32 {
        self.mathsy(19, size)
    }
    /// §700 `delim1==mathsy(20)`: size of `\atopwithdelims` delimiters in displays.
    #[inline]
    pub fn delim1(&self, size: i32) -> i32 {
        self.mathsy(20, size)
    }
    /// §700 `delim2==mathsy(21)`: size of `\atopwithdelims` delimiters in non-displays.
    #[inline]
    pub fn delim2(&self, size: i32) -> i32 {
        self.mathsy(21, size)
    }
    /// §700 `axis_height==mathsy(22)`: height of fraction lines above the baseline.
    #[inline]
    pub fn axis_height(&self, size: i32) -> i32 {
        self.mathsy(22, size)
    }

    /// §701 `mathex(#)==font_info[#+param_base[fam_fnt(3+cur_size)]].sc`:
    /// math-extension parameter `k` of family 3 at `cur_size`.
    /// Example: `mathex(8)` is `default_rule_thickness`.
    #[inline]
    pub fn mathex(&self, k: i32) -> i32 {
        self.font_info[k + self.param_base[self.fam_fnt(3 + self.cur_size)]].sc()
    }
    /// §701 `default_rule_thickness==mathex(8)`: thickness of `\over` bars.
    #[inline]
    pub fn default_rule_thickness(&self) -> i32 {
        self.mathex(8)
    }
    /// §701 `big_op_spacing1==mathex(9)`: minimum clearance above a displayed op.
    #[inline]
    pub fn big_op_spacing1(&self) -> i32 {
        self.mathex(9)
    }
    /// §701 `big_op_spacing2==mathex(10)`: minimum clearance below a displayed op.
    #[inline]
    pub fn big_op_spacing2(&self) -> i32 {
        self.mathex(10)
    }
    /// §701 `big_op_spacing3==mathex(11)`: minimum baselineskip above displayed op.
    #[inline]
    pub fn big_op_spacing3(&self) -> i32 {
        self.mathex(11)
    }
    /// §701 `big_op_spacing4==mathex(12)`: minimum baselineskip below displayed op.
    #[inline]
    pub fn big_op_spacing4(&self) -> i32 {
        self.mathex(12)
    }
    /// §701 `big_op_spacing5==mathex(13)`: padding above and below displayed limits.
    #[inline]
    pub fn big_op_spacing5(&self) -> i32 {
        self.mathex(13)
    }

    /// §703 `@<Set up the values of |cur_size| and |cur_mu|, based on
    /// |cur_style|@>`: used wherever `cur_style` changes in [36].
    /// Example: `cur_style=script_style` -> `cur_size=script_size`.
    pub fn set_cur_size_and_mu(&mut self) {
        if self.cur_style < SCRIPT_STYLE {
            self.cur_size = TEXT_SIZE;
        } else {
            self.cur_size = 16 * ((self.cur_style - TEXT_STYLE) / 2);
        }
        self.cur_mu = self.x_over_n(self.math_quad(self.cur_size), 18);
    }

    /// §699 `print_size` — `procedure print_size(s:integer);`
    /// Prints the font-family size primitive for size code `s`.
    /// Example: `print_size(16) -> \scriptfont`.
    pub fn print_size(&mut self, s: i32) {
        if s == TEXT_SIZE {
            self.print_esc("textfont");
        } else if s == SCRIPT_SIZE {
            self.print_esc("scriptfont");
        } else {
            self.print_esc("scriptscriptfont");
        }
    }

    /// §704 `fraction_rule` — `function fraction_rule(t:scaled):pointer;`
    /// Constructs the bar for a fraction: a rule of height `t`, depth 0.
    /// Example: `fraction_rule(26214) -> rule node`.
    pub fn fraction_rule(&mut self, t: i32) -> i32 {
        let p = self.new_rule();
        self.set_height(p, t);
        self.set_depth(p, 0);
        p
    }

    /// §705 `overbar` — `function overbar(b:pointer;k,t:scaled):pointer;`
    /// Puts kern `k`, a rule of thickness `t` and space `t` above box `b`.
    /// Example: `overbar(b, 3t, t) -> vlist box`.
    pub fn overbar(&mut self, b: i32, k: i32, t: i32) -> i32 {
        let mut p = self.new_kern(k);
        self.set_link(p, b);
        let q = self.fraction_rule(t);
        self.set_link(q, p);
        p = self.new_kern(t);
        self.set_link(p, q);
        self.vpackage(p, 0, ADDITIONAL, MAX_DIMEN) // vpack(p,natural)
    }

    /// §706 `var_delimiter` — `function var_delimiter(d:pointer;s:small_number;v:scaled):pointer;`
    /// Finds or builds a delimiter for field `d` at size `s` with
    /// height plus depth at least `v`, centered on the axis.
    /// Example: `var_delimiter(left_delimiter(q), text_size, 20pt) -> box`.
    pub fn var_delimiter(&mut self, d: i32, s: i32, v: i32) -> i32 {
        let b: i32; // the box that will be constructed
        let mut f: i32; // best-so-far font code
        let mut g: i32; // tentative font code
        let mut c: i32 = MIN_QUARTERWORD; // best-so-far character code
        let mut x: i32; // tentative character code
        let mut y: i32; // tentative character code
        let mut u: i32; // height-plus-depth of a tentative character
        let mut w: i32; // largest height-plus-depth so far
        let mut q: FourQuarters = FourQuarters::default(); // character info
        let mut hd: i32; // height-depth byte
        let r: FourQuarters; // extensible pieces
        let mut z: i32; // runs through font family members
        let mut large_attempt: bool; // are we trying the "large" variant?
        f = NULL_FONT;
        w = 0;
        large_attempt = false;
        z = self.small_fam(d);
        x = self.small_char(d);
        'found: loop {
            // §707 Look at the variants of (z,x); set f and c whenever a
            // better character is found; goto found as soon as a large
            // enough variant is encountered
            if z != 0 || x != MIN_QUARTERWORD {
                z = z + s + 16;
                loop {
                    z -= 16;
                    g = self.fam_fnt(z);
                    if g != NULL_FONT {
                        // §708 Look at the list of characters starting with x in font g
                        y = x;
                        if qo(y) >= self.font_bc[g] && qo(y) <= self.font_ec[g] {
                            'continue_: loop {
                                q = self.char_info(g, y);
                                if char_exists(q) {
                                    if char_tag(q) == EXT_TAG {
                                        f = g;
                                        c = y;
                                        break 'found;
                                    }
                                    hd = height_depth(q);
                                    u = self.char_height(g, hd) + self.char_depth(g, hd);
                                    if u > w {
                                        f = g;
                                        c = y;
                                        w = u;
                                        if u >= v {
                                            break 'found;
                                        }
                                    }
                                    if char_tag(q) == LIST_TAG {
                                        y = rem_byte(q);
                                        continue 'continue_;
                                    }
                                }
                                break;
                            }
                        }
                    }
                    if z < 16 {
                        break;
                    }
                }
            }
            if large_attempt {
                break 'found; // there were none large enough
            }
            large_attempt = true;
            z = self.large_fam(d);
            x = self.large_char(d);
        }
        // found:
        if f != NULL_FONT {
            // §710 Make variable b point to a box for (f,c)
            if char_tag(q) == EXT_TAG {
                // §713 Construct an extensible character in a new box b,
                // using recipe rem_byte(q) and font f
                b = self.new_null_box();
                self.set_type(b, VLIST_NODE);
                r = self.font_info[self.exten_base[f] + rem_byte(q)];
                // §714 Compute the minimum suitable height, w, and the
                // corresponding number of extension steps, n; also set width(b)
                c = ext_rep(r);
                u = self.height_plus_depth(f, c);
                w = 0;
                q = self.char_info(f, c);
                let wd = self.char_width(f, q) + self.char_italic(f, q);
                self.set_width(b, wd);
                c = ext_bot(r);
                if c != MIN_QUARTERWORD {
                    w += self.height_plus_depth(f, c);
                }
                c = ext_mid(r);
                if c != MIN_QUARTERWORD {
                    w += self.height_plus_depth(f, c);
                }
                c = ext_top(r);
                if c != MIN_QUARTERWORD {
                    w += self.height_plus_depth(f, c);
                }
                let mut n: i32 = 0; // the number of extensible pieces
                if u > 0 {
                    while w < v {
                        w += u;
                        n += 1;
                        if ext_mid(r) != MIN_QUARTERWORD {
                            w += u;
                        }
                    }
                }
                c = ext_bot(r);
                if c != MIN_QUARTERWORD {
                    self.stack_into_box(b, f, c);
                }
                c = ext_rep(r);
                for _m in 1..=n {
                    self.stack_into_box(b, f, c);
                }
                c = ext_mid(r);
                if c != MIN_QUARTERWORD {
                    self.stack_into_box(b, f, c);
                    c = ext_rep(r);
                    for _m in 1..=n {
                        self.stack_into_box(b, f, c);
                    }
                }
                c = ext_top(r);
                if c != MIN_QUARTERWORD {
                    self.stack_into_box(b, f, c);
                }
                let dp = w - self.height(b);
                self.set_depth(b, dp);
            } else {
                b = self.char_box(f, c);
            }
        } else {
            b = self.new_null_box();
            let nds = self.null_delimiter_space();
            self.set_width(b, nds); // use this width if no delimiter was found
        }
        let sh = self.half(self.height(b) - self.depth(b)) - self.axis_height(s);
        self.set_shift_amount(b, sh);
        b
    }

    /// §709 `char_box` — `function char_box(f:internal_font_number;c:quarterword):pointer;`
    /// Boxes one character; the width includes its italic correction.
    /// Example: `char_box(f, "(") -> hlist box with one char node`.
    pub fn char_box(&mut self, f: i32, c: i32) -> i32 {
        let q = self.char_info(f, c);
        let hd = height_depth(q);
        let b = self.new_null_box();
        let wd = self.char_width(f, q) + self.char_italic(f, q);
        self.set_width(b, wd);
        let ht = self.char_height(f, hd);
        self.set_height(b, ht);
        let dp = self.char_depth(f, hd);
        self.set_depth(b, dp);
        let p = self.get_avail();
        self.set_character(p, c);
        self.set_font(p, f);
        self.set_list_ptr(b, p);
        b
    }

    /// §711 `stack_into_box` — `procedure stack_into_box(b:pointer;f:internal_font_number; c:quarterword);`
    /// Puts character `c` of font `f` on top of the characters in box `b`.
    /// Example: building an extensible brace bottom-up.
    pub fn stack_into_box(&mut self, b: i32, f: i32, c: i32) {
        let p = self.char_box(f, c);
        self.set_link(p, self.list_ptr(b));
        self.set_list_ptr(b, p);
        self.set_height(b, self.height(p));
    }

    /// §712 `height_plus_depth` — `function height_plus_depth(f:internal_font_number;c:quarterword):scaled;`
    /// Height plus depth of character `c` in font `f`.
    /// Example: a 10pt-tall, 2pt-deep glyph -> `12pt`.
    pub fn height_plus_depth(&mut self, f: i32, c: i32) -> i32 {
        let q = self.char_info(f, c);
        let hd = height_depth(q);
        self.char_height(f, hd) + self.char_depth(f, hd)
    }

    /// §715 `rebox` — `function rebox(b:pointer;w:scaled):pointer;`
    /// Centers box `b` in a box of width `w` with `\hss` glue on both sides.
    /// Example: `rebox(numerator, width(denominator)) -> new hbox`.
    pub fn rebox(&mut self, mut b: i32, w: i32) -> i32 {
        let mut p: i32; // temporary register for list manipulation
        let f: i32; // font in a one-character box
        let v: i32; // width of a character without italic correction
        if self.width(b) != w && self.list_ptr(b) != NULL {
            if self.type_(b) == VLIST_NODE {
                b = self.hpack(b, 0, ADDITIONAL);
            }
            p = self.list_ptr(b);
            if self.is_char_node(p) && self.link(p) == NULL {
                f = self.font(p);
                v = self.char_width(f, self.char_info(f, self.character(p)));
                if v != self.width(b) {
                    let k = self.new_kern(self.width(b) - v);
                    self.set_link(p, k);
                }
            }
            self.free_node(b, BOX_NODE_SIZE);
            b = self.new_glue(SS_GLUE);
            self.set_link(b, p);
            while self.link(p) != NULL {
                p = self.link(p);
            }
            let g = self.new_glue(SS_GLUE);
            self.set_link(p, g);
            self.hpack(b, w, EXACTLY)
        } else {
            self.set_width(b, w);
            b
        }
    }

    /// §716 `mu_mult(#)==nx_plus_y(n,#,xn_over_d(#,f,@'200000))`.
    /// Example: `mu_mult(n=1, f=0, 65536) -> 65536`.
    fn mu_mult(&mut self, n: i32, f: i32, x: i32) -> i32 {
        let y = self.xn_over_d(x, f, 0o200000);
        self.nx_plus_y(n, x, y)
    }

    /// §716 `math_glue` — `function math_glue(g:pointer;m:scaled):pointer;`
    /// Converts the `mu` glue spec `g` to points, given math unit `m`.
    /// Example: `math_glue(thin_mu_skip, cur_mu) -> new glue spec`.
    pub fn math_glue(&mut self, g: i32, m: i32) -> i32 {
        let mut n: i32; // integer part of m
        let mut f: i32; // fraction part of m
        n = self.x_over_n(m, 0o200000);
        f = self.remainder;
        if f < 0 {
            n -= 1;
            f += 0o200000;
        }
        let p = self.get_node(GLUE_SPEC_SIZE);
        let v = self.mu_mult(n, f, self.width(g));
        self.set_width(p, v); // convert mu to pt
        self.set_stretch_order(p, self.stretch_order(g));
        if self.stretch_order(p) == NORMAL {
            let v = self.mu_mult(n, f, self.stretch(g));
            self.set_stretch(p, v);
        } else {
            self.set_stretch(p, self.stretch(g));
        }
        self.set_shrink_order(p, self.shrink_order(g));
        if self.shrink_order(p) == NORMAL {
            let v = self.mu_mult(n, f, self.shrink(g));
            self.set_shrink(p, v);
        } else {
            self.set_shrink(p, self.shrink(g));
        }
        p
    }

    /// §717 `math_kern` — `procedure math_kern(p:pointer;m:scaled);`
    /// Converts a `mu_glue` kern node `p` to an explicit kern.
    /// Example: `\mkern18mu` with `m=1pt` -> explicit kern of 18pt.
    pub fn math_kern(&mut self, p: i32, m: i32) {
        let mut n: i32; // integer part of m
        let mut f: i32; // fraction part of m
        if self.subtype(p) == MU_GLUE {
            n = self.x_over_n(m, 0o200000);
            f = self.remainder;
            if f < 0 {
                n -= 1;
                f += 0o200000;
            }
            let v = self.mu_mult(n, f, self.width(p));
            self.set_width(p, v);
            self.set_subtype(p, EXPLICIT);
        }
    }

    /// §718 `flush_math` — `procedure flush_math;`
    /// Empties the current mlist, assuming `abs(mode)=mmode`.
    /// Example: after an insufficient-fonts error.
    pub fn flush_math(&mut self) {
        let head = self.cur_list.head_field;
        self.flush_node_list(self.link(head));
        self.flush_node_list(self.cur_list.aux_field.int()); // incompleat_noad
        self.set_link(head, NULL);
        self.cur_list.tail_field = head;
        self.cur_list.aux_field.set_int(NULL);
    }
}
