//! [12] Displaying boxes (tex.web §173–§198).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §174 `short_display`: prints highlights of list `p`.
    /// Example: chars `ab` of font 1 then glue -> `\FONT1 ab `.
    pub fn short_display(&mut self, mut p: i32) {
        while p > MEM_MIN {
            if self.is_char_node(p) {
                if p <= self.mem_end {
                    if self.font(p) != self.font_in_short_display {
                        if self.font(p) < FONT_BASE || self.font(p) > FONT_MAX {
                            self.print_char(b'*' as i32);
                        } else {
                            // §267 Print the font identifier for font(p)
                            self.print_esc(self.font_id_text(self.font(p)));
                        }
                        self.print_char(b' ' as i32);
                        self.font_in_short_display = self.font(p);
                    }
                    self.print(qo(self.character(p)));
                }
            } else {
                // §175 Print a short indication of the contents of node p
                match self.type_(p) {
                    HLIST_NODE | VLIST_NODE | INS_NODE | WHATSIT_NODE | MARK_NODE | ADJUST_NODE
                    | UNSET_NODE => self.print("[]"),
                    RULE_NODE => self.print_char(b'|' as i32),
                    GLUE_NODE => {
                        if self.glue_ptr(p) != ZERO_GLUE {
                            self.print_char(b' ' as i32);
                        }
                    }
                    MATH_NODE => {
                        // etex.ch: text direction nodes print as `[]`
                        if self.subtype(p) >= L_CODE {
                            self.print("[]");
                        } else {
                            self.print_char(b'$' as i32);
                        }
                    }
                    LIGATURE_NODE => self.short_display(self.lig_ptr(p)),
                    DISC_NODE => {
                        self.short_display(self.pre_break(p));
                        self.short_display(self.post_break(p));
                        let mut n = self.replace_count(p);
                        while n > 0 {
                            if self.link(p) != NULL {
                                p = self.link(p);
                            }
                            n -= 1;
                        }
                    }
                    _ => {}
                }
            }
            p = self.link(p);
        }
    }

    /// §176 `print_font_and_char`: prints `char_node` data.
    /// Example: font 1, char `A` -> `\FONT1 A`.
    pub fn print_font_and_char(&mut self, p: i32) {
        if p > self.mem_end {
            self.print_esc("CLOBBERED.");
        } else {
            if self.font(p) < FONT_BASE || self.font(p) > FONT_MAX {
                self.print_char(b'*' as i32);
            } else {
                // §267 Print the font identifier for font(p)
                self.print_esc(self.font_id_text(self.font(p)));
            }
            self.print_char(b' ' as i32);
            self.print(qo(self.character(p)));
        }
    }

    /// §176 `print_mark`: prints token list data in braces.
    /// Example: mark `{x}` -> `{x}`.
    pub fn print_mark(&mut self, p: i32) {
        self.print_char(b'{' as i32);
        if p < self.hi_mem_min || p > self.mem_end {
            self.print_esc("CLOBBERED.");
        } else {
            self.show_token_list(self.link(p), NULL, MAX_PRINT_LINE - 10);
        }
        self.print_char(b'}' as i32);
    }

    /// §176 `print_rule_dimen`: prints dimension in rule node.
    /// Example: `null_flag` -> `*`.
    pub fn print_rule_dimen(&mut self, d: i32) {
        if self.is_running(d) {
            self.print_char(b'*' as i32);
        } else {
            self.print_scaled(d);
        }
    }

    /// §177 `print_glue`: prints a glue component with its order; `s` is
    /// the unit for finite glue (`0` for none).
    /// Example: `print_glue(65536, fill, 0)` -> `1.0fill`.
    pub fn print_glue(&mut self, d: i32, mut order: i32, s: impl Into<PStr>) {
        let s = s.into();
        self.print_scaled(d);
        if order < NORMAL || order > FILLL {
            self.print("foul");
        } else if order > NORMAL {
            self.print("fil");
            while order > FIL {
                self.print_char(b'l' as i32);
                order -= 1;
            }
        } else if s != PStr::Num(0) {
            self.print(s);
        }
    }

    /// §178 `print_spec`: prints a glue specification; `s` is the unit.
    /// Example: `print_spec(p, "pt")` -> `3.0pt plus 1.0fil`.
    pub fn print_spec(&mut self, p: i32, s: impl Into<PStr>) {
        let s = s.into();
        if p < MEM_MIN || p >= self.lo_mem_max {
            self.print_char(b'*' as i32);
        } else {
            self.print_scaled(self.width(p));
            if s != PStr::Num(0) {
                self.print(s);
            }
            if self.stretch(p) != 0 {
                self.print(" plus ");
                self.print_glue(self.stretch(p), self.stretch_order(p), s);
            }
            if self.shrink(p) != 0 {
                self.print(" minus ");
                self.print_glue(self.shrink(p), self.shrink_order(p), s);
            }
        }
    }

    /// §182 `show_node_list`: prints a node list symbolically.
    /// Example: `\hbox(0.0+0.0)x0.0` lines with `.` nesting prefixes.
    pub fn show_node_list(&mut self, mut p: i32) {
        if self.cur_length() > self.depth_threshold {
            if p > NULL {
                self.print(" []"); // indicate that there's been some truncation
            }
            return;
        }
        let mut n = 0;
        while p > MEM_MIN {
            self.print_ln();
            self.print_current_string(); // display the nesting history
            if p > self.mem_end {
                // pointer out of range
                self.print("Bad link, display aborted.");
                return;
            }
            n += 1;
            if n > self.breadth_max {
                // time to stop
                self.print("etc.");
                return;
            }
            // §183 Display node p
            if self.is_char_node(p) {
                self.print_font_and_char(p);
            } else {
                match self.type_(p) {
                    HLIST_NODE | VLIST_NODE | UNSET_NODE => self.display_box(p),
                    RULE_NODE => {
                        // §187 Display rule p
                        self.print_esc("rule(");
                        self.print_rule_dimen(self.height(p));
                        self.print_char(b'+' as i32);
                        self.print_rule_dimen(self.depth(p));
                        self.print(")x");
                        self.print_rule_dimen(self.width(p));
                    }
                    INS_NODE => {
                        // §188 Display insertion p
                        self.print_esc("insert");
                        self.print_int(qo(self.subtype(p)));
                        self.print(", natural size ");
                        self.print_scaled(self.height(p));
                        self.print("; split(");
                        self.print_spec(self.split_top_ptr(p), 0);
                        self.print_char(b',' as i32);
                        self.print_scaled(self.depth(p));
                        self.print("); float cost ");
                        self.print_int(self.float_cost(p));
                        self.node_list_display(self.ins_ptr(p)); // recursive call
                    }
                    WHATSIT_NODE => {
                        // §1356 Display the whatsit node p
                        match self.subtype(p) {
                            OPEN_NODE => {
                                self.print_write_whatsit("openout", p);
                                self.print_char(b'=' as i32);
                                self.print_file_name(
                                    self.open_name(p),
                                    self.open_area(p),
                                    self.open_ext(p),
                                );
                            }
                            WRITE_NODE => {
                                self.print_write_whatsit("write", p);
                                self.print_mark(self.write_tokens(p));
                            }
                            CLOSE_NODE => self.print_write_whatsit("closeout", p),
                            SPECIAL_NODE => {
                                self.print_esc("special");
                                self.print_mark(self.write_tokens(p));
                            }
                            LANGUAGE_NODE => {
                                self.print_esc("setlanguage");
                                self.print_int(self.what_lang(p));
                                self.print(" (hyphenmin ");
                                self.print_int(self.what_lhm(p));
                                self.print_char(b',' as i32);
                                self.print_int(self.what_rhm(p));
                                self.print_char(b')' as i32);
                            }
                            _ => self.print("whatsit?"),
                        }
                    }
                    GLUE_NODE => self.display_glue(p),
                    KERN_NODE => {
                        // §191 Display kern p
                        if self.subtype(p) != MU_GLUE {
                            self.print_esc("kern");
                            if self.subtype(p) != NORMAL {
                                self.print_char(b' ' as i32);
                            }
                            self.print_scaled(self.width(p));
                            if self.subtype(p) == ACC_KERN {
                                self.print(" (for accent)");
                            }
                        } else {
                            self.print_esc("mkern");
                            self.print_scaled(self.width(p));
                            self.print("mu");
                        }
                    }
                    MATH_NODE => {
                        // §192 (etex.ch) Display math node p
                        if self.subtype(p) > AFTER {
                            if self.end_lr(p) {
                                self.print_esc("end");
                            } else {
                                self.print_esc("begin");
                            }
                            if self.subtype(p) > R_CODE {
                                self.print_char(b'R' as i32);
                            } else if self.subtype(p) > L_CODE {
                                self.print_char(b'L' as i32);
                            } else {
                                self.print_char(b'M' as i32);
                            }
                        } else {
                            self.print_esc("math");
                            if self.subtype(p) == BEFORE {
                                self.print("on");
                            } else {
                                self.print("off");
                            }
                            if self.width(p) != 0 {
                                self.print(", surrounded ");
                                self.print_scaled(self.width(p));
                            }
                        }
                    }
                    LIGATURE_NODE => {
                        // §193 Display ligature p
                        self.print_font_and_char(self.lig_char(p));
                        self.print(" (ligature ");
                        if self.subtype(p) > 1 {
                            self.print_char(b'|' as i32);
                        }
                        self.font_in_short_display = self.font(self.lig_char(p));
                        self.short_display(self.lig_ptr(p));
                        if odd(self.subtype(p)) {
                            self.print_char(b'|' as i32);
                        }
                        self.print_char(b')' as i32);
                    }
                    PENALTY_NODE => {
                        // §194 Display penalty p
                        self.print_esc("penalty ");
                        self.print_int(self.penalty(p));
                    }
                    DISC_NODE => {
                        // §195 Display discretionary p
                        self.print_esc("discretionary");
                        if self.replace_count(p) > 0 {
                            self.print(" replacing ");
                            self.print_int(self.replace_count(p));
                        }
                        self.node_list_display(self.pre_break(p)); // recursive call
                        self.append_char(b'|' as i32);
                        self.show_node_list(self.post_break(p));
                        self.flush_char(); // recursive call
                    }
                    MARK_NODE => {
                        // §196 (etex.ch) Display mark p
                        self.print_esc("mark");
                        if self.mark_class(p) != 0 {
                            self.print_char(b's' as i32);
                            self.print_int(self.mark_class(p));
                        }
                        self.print_mark(self.mark_ptr(p));
                    }
                    ADJUST_NODE => {
                        // §197 Display adjustment p
                        self.print_esc("vadjust");
                        self.node_list_display(self.adjust_ptr(p)); // recursive call
                    }
                    // §690 Cases of show_node_list that arise in mlists only
                    STYLE_NODE => self.print_style(self.subtype(p)),
                    CHOICE_NODE => {
                        // §695 Display choice node p
                        self.print_esc("mathchoice");
                        self.append_char(b'D' as i32);
                        self.show_node_list(self.display_mlist(p));
                        self.flush_char();
                        self.append_char(b'T' as i32);
                        self.show_node_list(self.text_mlist(p));
                        self.flush_char();
                        self.append_char(b'S' as i32);
                        self.show_node_list(self.script_mlist(p));
                        self.flush_char();
                        self.append_char(b's' as i32);
                        self.show_node_list(self.script_script_mlist(p));
                        self.flush_char();
                    }
                    ORD_NOAD | OP_NOAD | BIN_NOAD | REL_NOAD | OPEN_NOAD | CLOSE_NOAD
                    | PUNCT_NOAD | INNER_NOAD | RADICAL_NOAD | OVER_NOAD | UNDER_NOAD
                    | VCENTER_NOAD | ACCENT_NOAD | LEFT_NOAD | RIGHT_NOAD => {
                        self.display_normal_noad(p)
                    }
                    FRACTION_NOAD => self.display_fraction_noad(p),
                    _ => self.print("Unknown node type!"),
                }
            }
            p = self.link(p);
        }
    }

    /// §198 `show_box`: the recursive display of box `p` starts here.
    /// Example: `\showbox0` output body.
    pub fn show_box(&mut self, p: i32) {
        // §236 Assign the values depth_threshold:=show_box_depth and
        // breadth_max:=show_box_breadth
        self.depth_threshold = self.show_box_depth();
        self.breadth_max = self.show_box_breadth();
        if self.breadth_max <= 0 {
            self.breadth_max = 5;
        }
        if self.pool_ptr + self.depth_threshold >= POOL_SIZE {
            self.depth_threshold = POOL_SIZE - self.pool_ptr - 1;
        } // now there's enough room for prefix string
        self.show_node_list(p); // the show starts at p
        self.print_ln();
    }

    /// §180 `node_list_display(#)`: show list `p` one level deeper.
    fn node_list_display(&mut self, p: i32) {
        self.append_char(b'.' as i32);
        self.show_node_list(p);
        self.flush_char();
    }

    /// §184 Display box `p` (part of `show_node_list`).
    fn display_box(&mut self, p: i32) {
        if self.type_(p) == HLIST_NODE {
            self.print_esc("h");
        } else if self.type_(p) == VLIST_NODE {
            self.print_esc("v");
        } else {
            self.print_esc("unset");
        }
        self.print("box(");
        self.print_scaled(self.height(p));
        self.print_char(b'+' as i32);
        self.print_scaled(self.depth(p));
        self.print(")x");
        self.print_scaled(self.width(p));
        if self.type_(p) == UNSET_NODE {
            // §185 Display special fields of the unset node p
            if self.span_count(p) != MIN_QUARTERWORD {
                self.print(" (");
                self.print_int(qo(self.span_count(p)) + 1);
                self.print(" columns)");
            }
            if self.glue_stretch(p) != 0 {
                self.print(", stretch ");
                self.print_glue(self.glue_stretch(p), self.glue_order(p), 0);
            }
            if self.glue_shrink(p) != 0 {
                self.print(", shrink ");
                self.print_glue(self.glue_shrink(p), self.glue_sign(p), 0);
            }
        } else {
            // §186 Display the value of glue_set(p)
            let g = float(self.glue_set(p));
            if g != float_constant(0) && self.glue_sign(p) != NORMAL {
                self.print(", glue set ");
                if self.glue_sign(p) == SHRINKING {
                    self.print("- ");
                }
                // System dependent (§186 "dirty Pascal"): tex.web flags a
                // `glue_set` that is no properly formed real by reading it as
                // an integer (`abs(mem[p+glue_offset].int)<@'4000000`). Here
                // `glue_ratio` is an f64 whose `int` view is its low half,
                // which is 0 for ordinary ratios such as 1952.0; the only
                // malformed f64 that could upset the arithmetic below is NaN.
                if g.is_nan() {
                    self.print("?.?");
                } else if g.abs() > float_constant(20000) {
                    if g > float_constant(0) {
                        self.print_char(b'>' as i32);
                    } else {
                        self.print("< -");
                    }
                    self.print_glue(20000 * UNITY, self.glue_order(p), 0);
                } else {
                    self.print_glue(round(UNITY as f64 * g), self.glue_order(p), 0);
                }
            }
            if self.shift_amount(p) != 0 {
                self.print(", shifted ");
                self.print_scaled(self.shift_amount(p));
            }
            if self.etex_ex() {
                // §1435 Display if this box is never to be reversed
                if (self.type_(p) == HLIST_NODE) && (self.box_lr(p) == DLIST) {
                    self.print(", display");
                }
            }
        }
        self.node_list_display(self.list_ptr(p)); // recursive call
    }

    /// §189 Display glue `p` (part of `show_node_list`).
    fn display_glue(&mut self, p: i32) {
        if self.subtype(p) >= A_LEADERS {
            // §190 Display leaders p
            self.print_esc("");
            if self.subtype(p) == C_LEADERS {
                self.print_char(b'c' as i32);
            } else if self.subtype(p) == X_LEADERS {
                self.print_char(b'x' as i32);
            }
            self.print("leaders ");
            self.print_spec(self.glue_ptr(p), 0);
            self.node_list_display(self.leader_ptr(p)); // recursive call
        } else {
            self.print_esc("glue");
            if self.subtype(p) != NORMAL {
                self.print_char(b'(' as i32);
                if self.subtype(p) < COND_MATH_GLUE {
                    self.print_skip_param(self.subtype(p) - 1);
                } else if self.subtype(p) == COND_MATH_GLUE {
                    self.print_esc("nonscript");
                } else {
                    self.print_esc("mskip");
                }
                self.print_char(b')' as i32);
            }
            if self.subtype(p) != COND_MATH_GLUE {
                self.print_char(b' ' as i32);
                if self.subtype(p) < COND_MATH_GLUE {
                    self.print_spec(self.glue_ptr(p), 0);
                } else {
                    self.print_spec(self.glue_ptr(p), "mu");
                }
            }
        }
    }

    /// §696 Display normal noad `p` (part of `show_node_list`).
    fn display_normal_noad(&mut self, p: i32) {
        match self.type_(p) {
            ORD_NOAD => self.print_esc("mathord"),
            OP_NOAD => self.print_esc("mathop"),
            BIN_NOAD => self.print_esc("mathbin"),
            REL_NOAD => self.print_esc("mathrel"),
            OPEN_NOAD => self.print_esc("mathopen"),
            CLOSE_NOAD => self.print_esc("mathclose"),
            PUNCT_NOAD => self.print_esc("mathpunct"),
            INNER_NOAD => self.print_esc("mathinner"),
            OVER_NOAD => self.print_esc("overline"),
            UNDER_NOAD => self.print_esc("underline"),
            VCENTER_NOAD => self.print_esc("vcenter"),
            RADICAL_NOAD => {
                self.print_esc("radical");
                self.print_delimiter(left_delimiter(p));
            }
            ACCENT_NOAD => {
                self.print_esc("accent");
                self.print_fam_and_char(accent_chr(p));
            }
            LEFT_NOAD => {
                self.print_esc("left");
                self.print_delimiter(delimiter(p));
            }
            RIGHT_NOAD => {
                // etex.ch: a right noad of subtype `middle_noad` is `\middle`
                if self.subtype(p) == NORMAL {
                    self.print_esc("right");
                } else {
                    self.print_esc("middle");
                }
                self.print_delimiter(delimiter(p));
            }
            _ => {}
        }
        if self.type_(p) < LEFT_NOAD {
            if self.subtype(p) != NORMAL {
                if self.subtype(p) == LIMITS {
                    self.print_esc("limits");
                } else {
                    self.print_esc("nolimits");
                }
            }
            self.print_subsidiary_data(nucleus(p), b'.' as i32);
        }
        self.print_subsidiary_data(supscr(p), b'^' as i32);
        self.print_subsidiary_data(subscr(p), b'_' as i32);
    }

    /// §697 Display fraction noad `p` (part of `show_node_list`).
    fn display_fraction_noad(&mut self, p: i32) {
        self.print_esc("fraction, thickness ");
        if self.thickness(p) == DEFAULT_CODE {
            self.print("= default");
        } else {
            self.print_scaled(self.thickness(p));
        }
        let l = left_delimiter(p);
        if self.small_fam(l) != 0
            || self.small_char(l) != MIN_QUARTERWORD
            || self.large_fam(l) != 0
            || self.large_char(l) != MIN_QUARTERWORD
        {
            self.print(", left-delimiter ");
            self.print_delimiter(l);
        }
        let r = right_delimiter(p);
        if self.small_fam(r) != 0
            || self.small_char(r) != MIN_QUARTERWORD
            || self.large_fam(r) != 0
            || self.large_char(r) != MIN_QUARTERWORD
        {
            self.print(", right-delimiter ");
            self.print_delimiter(r);
        }
        self.print_subsidiary_data(numerator(p), b'\\' as i32);
        self.print_subsidiary_data(denominator(p), b'/' as i32);
    }
}
