//! [48] Building math lists (tex.web §1136–§1207).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1178 `above_code`: `.{above}'
pub const ABOVE_CODE: i32 = 0;
/// §1178 `atop_code`: `.{atop}'
pub const ATOP_CODE: i32 = 2;
/// §1178 `delimited_code`: `.{abovewithdelims}', etc.
pub const DELIMITED_CODE: i32 = 3;
/// §1178 `over_code`: `.{over}'
pub const OVER_CODE: i32 = 1;

impl Globals {
    /// §1151 `fam_in_range==((cur_fam>=0)and(cur_fam<16))`.
    /// Example: `\fam=1` -> `true`; `\fam=-1` -> `false`.
    #[inline]
    pub fn fam_in_range(&self) -> bool {
        self.cur_fam() >= 0 && self.cur_fam() < 16
    }

    /// §1136 `push_math` — `procedure push_math(c:group_code);`
    /// Enters a new level of non-display math mode for group code `c`.
    /// Example: `push_math(math_group)` for a `{`-subformula.
    pub fn push_math(&mut self, c: i32) {
        self.push_nest();
        self.cur_list.mode_field = -MMODE;
        self.cur_list.aux_field.set_int(NULL); // incompleat_noad:=null
        self.new_save_level(c);
    }

    /// §1139 `@<Go into ordinary math mode@>`, shared by `init_math`
    /// (§1138) and `start_eq_no` (§1142).
    /// Example: `$` in horizontal mode -> math shift group, `\fam=-1`.
    fn go_into_ordinary_math_mode(&mut self) {
        self.push_math(MATH_SHIFT_GROUP);
        self.eq_word_define(INT_BASE + CUR_FAM_CODE, -1);
        if self.every_math() != NULL {
            self.begin_token_list(self.every_math(), EVERY_MATH_TEXT);
        }
    }

    /// §1138 `init_math` — `procedure init_math;`
    /// Starts text math (`$`) or display math (`$$`) from horizontal mode.
    /// Example: `$$` -> `line_break`, then display math mode.
    pub fn init_math(&mut self) {
        let mut w: i32; // new or partial pre_display_size
        let l: i32; // new display_width
        let s: i32; // new display_indent
        let mut p: i32; // current node when calculating pre_display_size
        let mut q: i32; // glue specification when calculating pre_display_size
        let mut f: i32; // font in current char_node
        let n: i32; // scope of paragraph shape specification
        let mut v: i32; // w plus possible glue amount
        let mut d: i32; // increment to v
        let mut j: i32; // prototype box for display (etex.ch)
        let x: i32; // new `pre_display_direction` (etex.ch)
        self.get_token(); // get_x_token would fail on \ifmmode!
        if self.cur_cmd == MATH_SHIFT && self.cur_list.mode_field > 0 {
            // §1145 (etex.ch) Go into display math mode
            j = NULL;
            w = -MAX_DIMEN;
            if self.cur_list.head_field == self.cur_list.tail_field {
                // `\noindent$$` or `$${ }$$`
                // §1467 Prepare for display after an empty paragraph
                self.pop_nest();
                // §1466 Set the value of `x` to the text direction before the display
                if self.cur_list.etex_aux_field == NULL {
                    x = 0; // LR_save=null
                } else if self.info(self.cur_list.etex_aux_field) >= R_CODE {
                    x = -1;
                } else {
                    x = 1;
                }
            } else {
                self.line_break(true);
                // §1146 (etex.ch) Calculate the natural width, w, by which the
                // characters of the final line extend to the right of the
                // reference point, plus two ems; or set w:=max_dimen if the
                // non-blank information on that line is affected by
                // stretching or shrinking
                // §1469 Prepare for display after a non-empty paragraph
                if self.etex_ex() {
                    // §1475 Let `j` be the prototype box for the display
                    if self.right_skip() == ZERO_GLUE {
                        j = self.new_kern(0);
                    } else {
                        j = self.new_param_glue(RIGHT_SKIP_CODE);
                    }
                    if self.left_skip() == ZERO_GLUE {
                        p = self.new_kern(0);
                    } else {
                        p = self.new_param_glue(LEFT_SKIP_CODE);
                    }
                    self.set_link(p, j);
                    j = self.new_null_box();
                    self.set_width(j, self.width(self.just_box));
                    self.set_shift_amount(j, self.shift_amount(self.just_box));
                    self.set_list_ptr(j, p);
                    self.set_glue_order(j, self.glue_order(self.just_box));
                    self.set_glue_sign(j, self.glue_sign(self.just_box));
                    self.set_glue_set(j, self.glue_set(self.just_box));
                }
                v = self.shift_amount(self.just_box);
                // §1466 Set the value of `x` to the text direction before the display
                if self.cur_list.etex_aux_field == NULL {
                    x = 0; // LR_save=null
                } else if self.info(self.cur_list.etex_aux_field) >= R_CODE {
                    x = -1;
                } else {
                    x = 1;
                }
                if x >= 0 {
                    p = self.list_ptr(self.just_box);
                    self.set_link(TEMP_HEAD, NULL);
                } else {
                    v = -v - self.width(self.just_box);
                    p = self.new_math(0, BEGIN_L_CODE);
                    self.set_link(TEMP_HEAD, p);
                    let e = self.new_math(0, END_L_CODE);
                    self.just_copy(self.list_ptr(self.just_box), p, e);
                    self.cur_dir = RIGHT_TO_LEFT;
                }
                v += 2 * self.quad(self.cur_font());
                if self.texxet_en() {
                    self.put_lr(BEFORE); // §1441 Initialize the LR stack
                }
                'done: while p != NULL {
                    // §1147 Let d be the natural width of node p; if the node
                    // is "visible," goto found; if the node is glue that
                    // stretches or shrinks, set v:=max_dimen
                    let found: bool;
                    'reswitch: loop {
                        if self.is_char_node(p) {
                            f = self.font(p);
                            d = self.char_width(f, self.char_info(f, self.character(p)));
                            found = true;
                            break 'reswitch;
                        }
                        match self.type_(p) {
                            HLIST_NODE | VLIST_NODE | RULE_NODE => {
                                d = self.width(p);
                                found = true;
                            }
                            LIGATURE_NODE => {
                                // §652 Make node p look like a char_node and goto reswitch
                                self.mem[LIG_TRICK] = self.mem[self.lig_char(p)];
                                self.set_link(LIG_TRICK, self.link(p));
                                p = LIG_TRICK;
                                continue 'reswitch;
                            }
                            KERN_NODE => {
                                d = self.width(p);
                                found = false;
                            }
                            MATH_NODE => {
                                // §1471 Cases of `Let d be the natural width' that need
                                // special treatment
                                d = self.width(p);
                                if self.texxet_en() {
                                    // §1472 Adjust the LR stack for the `init_math` routine
                                    if self.end_lr(p) {
                                        if self.info(self.lr_ptr) == self.end_lr_type(p) {
                                            self.pop_lr();
                                        } else if self.subtype(p) > L_CODE {
                                            w = MAX_DIMEN;
                                            break 'done;
                                        }
                                    } else {
                                        self.push_lr(p);
                                        if self.lr_dir(p) != self.cur_dir {
                                            self.just_reverse(p);
                                            p = TEMP_HEAD;
                                        }
                                    }
                                } else if self.subtype(p) >= L_CODE {
                                    w = MAX_DIMEN;
                                    break 'done;
                                }
                                found = false;
                            }
                            EDGE_NODE => {
                                d = self.width(p);
                                self.cur_dir = self.subtype(p);
                                found = false;
                            }
                            GLUE_NODE => {
                                // §1148 Let d be the natural width of this glue;
                                // if stretching or shrinking, set v:=max_dimen;
                                // goto found in the case of leaders
                                q = self.glue_ptr(p);
                                d = self.width(q);
                                if self.glue_sign(self.just_box) == STRETCHING {
                                    if self.glue_order(self.just_box) == self.stretch_order(q)
                                        && self.stretch(q) != 0
                                    {
                                        v = MAX_DIMEN;
                                    }
                                } else if self.glue_sign(self.just_box) == SHRINKING {
                                    if self.glue_order(self.just_box) == self.shrink_order(q)
                                        && self.shrink(q) != 0
                                    {
                                        v = MAX_DIMEN;
                                    }
                                }
                                found = self.subtype(p) >= A_LEADERS;
                            }
                            WHATSIT_NODE => {
                                // §1361 Let d be the width of the whatsit p
                                d = 0;
                                found = false;
                            }
                            _ => {
                                d = 0;
                                found = false;
                            }
                        }
                        break 'reswitch;
                    }
                    if found {
                        // found:
                        if v < MAX_DIMEN {
                            v += d;
                            w = v;
                        } else {
                            w = MAX_DIMEN;
                            break 'done;
                        }
                    } else if v < MAX_DIMEN {
                        v += d;
                    }
                    // not_found:
                    p = self.link(p);
                }
                // done:
                // §1470 Finish the natural width computation
                if self.texxet_en() {
                    while self.lr_ptr != NULL {
                        self.pop_lr();
                    }
                    if self.lr_problems != 0 {
                        w = MAX_DIMEN;
                        self.lr_problems = 0;
                    }
                }
                self.cur_dir = LEFT_TO_RIGHT;
                self.flush_node_list(self.link(TEMP_HEAD));
            }
            // now we are in vertical mode, working on the list that will
            // contain the display
            // §1149 Calculate the length, l, and the shift amount, s, of the
            // display lines
            if self.par_shape_ptr() == NULL {
                if self.hang_indent() != 0
                    && ((self.hang_after() >= 0 && self.cur_list.pg_field + 2 > self.hang_after())
                        || (self.cur_list.pg_field + 1 < -self.hang_after()))
                {
                    l = self.hsize() - self.hang_indent().abs();
                    if self.hang_indent() > 0 {
                        s = self.hang_indent();
                    } else {
                        s = 0;
                    }
                } else {
                    l = self.hsize();
                    s = 0;
                }
            } else {
                n = self.info(self.par_shape_ptr());
                if self.cur_list.pg_field + 2 >= n {
                    p = self.par_shape_ptr() + 2 * n;
                } else {
                    p = self.par_shape_ptr() + 2 * (self.cur_list.pg_field + 2);
                }
                s = self.mem[p - 1].sc();
                l = self.mem[p].sc();
            }
            self.push_math(MATH_SHIFT_GROUP);
            self.cur_list.mode_field = MMODE;
            self.eq_word_define(INT_BASE + CUR_FAM_CODE, -1);
            self.eq_word_define(DIMEN_BASE + PRE_DISPLAY_SIZE_CODE, w);
            self.cur_list.etex_aux_field = j; // etex.ch: LR_box:=j
            if self.etex_ex() {
                self.eq_word_define(INT_BASE + PRE_DISPLAY_DIRECTION_CODE, x);
            }
            self.eq_word_define(DIMEN_BASE + DISPLAY_WIDTH_CODE, l);
            self.eq_word_define(DIMEN_BASE + DISPLAY_INDENT_CODE, s);
            if self.every_display() != NULL {
                self.begin_token_list(self.every_display(), EVERY_DISPLAY_TEXT);
            }
            if self.nest_ptr == 1 {
                self.build_page();
            }
        } else {
            self.back_input();
            self.go_into_ordinary_math_mode();
        }
    }

    /// §1142 `start_eq_no` — `procedure start_eq_no;`
    /// Starts an equation number (`\eqno`: `cur_chr=0`, `\leqno`: 1).
    /// Example: `$$x\eqno(1)$$` -> ordinary math for `(1)`.
    pub fn start_eq_no(&mut self) {
        self.set_saved(0, self.cur_chr);
        self.save_ptr += 1;
        self.go_into_ordinary_math_mode();
    }

    /// §1151 `scan_math` — `procedure scan_math(p:pointer);`
    /// Scans a math character or a braced subformula into noad field `p`.
    /// Example: `^2` -> `math_type(p)=math_char`, `character(p)="2"`.
    pub fn scan_math(&mut self, p: i32) {
        let mut c: i32; // math character code
        'restart: loop {
            // §404 Get the next non-blank non-relax non-call token
            loop {
                self.get_x_token();
                if self.cur_cmd != SPACER && self.cur_cmd != RELAX {
                    break;
                }
            }
            'reswitch: loop {
                match self.cur_cmd {
                    LETTER | OTHER_CHAR | CHAR_GIVEN => {
                        c = ho(self.math_code(self.cur_chr));
                        if c == 0o100000 {
                            // §1152 Treat cur_chr as an active character
                            self.cur_cs = self.cur_chr + ACTIVE_BASE;
                            self.cur_cmd = self.eq_type(self.cur_cs);
                            self.cur_chr = self.equiv(self.cur_cs);
                            self.x_token();
                            self.back_input();
                            continue 'restart;
                        }
                    }
                    CHAR_NUM => {
                        self.scan_char_num();
                        self.cur_chr = self.cur_val;
                        self.cur_cmd = CHAR_GIVEN;
                        continue 'reswitch;
                    }
                    MATH_CHAR_NUM => {
                        self.scan_fifteen_bit_int();
                        c = self.cur_val;
                    }
                    MATH_GIVEN => c = self.cur_chr,
                    DELIM_NUM => {
                        self.scan_twenty_seven_bit_int();
                        c = self.cur_val / 0o10000;
                    }
                    _ => {
                        // §1153 Scan a subformula enclosed in braces and return
                        self.back_input();
                        self.scan_left_brace();
                        self.set_saved(0, p);
                        self.save_ptr += 1;
                        self.push_math(MATH_GROUP);
                        return;
                    }
                }
                break 'reswitch;
            }
            break 'restart;
        }
        self.set_math_type(p, MATH_CHAR);
        self.set_character(p, qi(c % 256));
        if c >= VAR_CODE && self.fam_in_range() {
            self.set_fam(p, self.cur_fam());
        } else {
            self.set_fam(p, (c / 256) % 16);
        }
    }

    /// §1155 `set_math_char` — `procedure set_math_char(c:integer);`
    /// Appends a noad for math code `c`, or expands `cur_chr` as an
    /// active character when `c>="8000`.
    /// Example: `set_math_char("7161)` -> `ord_noad` for fam 1 `a`.
    pub fn set_math_char(&mut self, c: i32) {
        let p: i32; // the new noad
        if c >= 0o100000 {
            // §1152 Treat cur_chr as an active character
            self.cur_cs = self.cur_chr + ACTIVE_BASE;
            self.cur_cmd = self.eq_type(self.cur_cs);
            self.cur_chr = self.equiv(self.cur_cs);
            self.x_token();
            self.back_input();
        } else {
            p = self.new_noad();
            self.set_math_type(nucleus(p), MATH_CHAR);
            self.set_character(nucleus(p), qi(c % 256));
            self.set_fam(nucleus(p), (c / 256) % 16);
            if c >= VAR_CODE {
                if self.fam_in_range() {
                    self.set_fam(nucleus(p), self.cur_fam());
                }
                self.set_type(p, ORD_NOAD);
            } else {
                self.set_type(p, ORD_NOAD + (c / 0o10000));
            }
            self.set_link(self.cur_list.tail_field, p);
            self.cur_list.tail_field = p;
        }
    }

    /// §1159 `math_limit_switch` — `procedure math_limit_switch;`
    /// Applies `\limits`/`\nolimits`/`\displaylimits` to a preceding op.
    /// Example: `\sum\limits` -> `subtype(tail)=limits`.
    pub fn math_limit_switch(&mut self) {
        if self.cur_list.head_field != self.cur_list.tail_field
            && self.type_(self.cur_list.tail_field) == OP_NOAD
        {
            self.set_subtype(self.cur_list.tail_field, self.cur_chr);
            return;
        }
        self.print_err("Limit controls must follow a math operator");
        self.help(&["I'm ignoring this misplaced \\limits or \\nolimits command."]);
        self.error();
    }

    /// §1160 `scan_delimiter` — `procedure scan_delimiter(p:pointer;r:boolean);`
    /// Scans a delimiter into the delimiter field `p`; `r` means it
    /// follows `\radical` (a 27-bit code is expected).
    /// Example: `\left(` -> small/large fam and char from `\delcode`.
    pub fn scan_delimiter(&mut self, p: i32, r: bool) {
        if r {
            self.scan_twenty_seven_bit_int();
        } else {
            // §404 Get the next non-blank non-relax non-call token
            loop {
                self.get_x_token();
                if self.cur_cmd != SPACER && self.cur_cmd != RELAX {
                    break;
                }
            }
            match self.cur_cmd {
                LETTER | OTHER_CHAR => self.cur_val = self.del_code(self.cur_chr),
                DELIM_NUM => self.scan_twenty_seven_bit_int(),
                _ => self.cur_val = -1,
            }
        }
        if self.cur_val < 0 {
            // §1161 Report that an invalid delimiter code is being changed
            // to null; set cur_val:=0
            self.print_err("Missing delimiter (. inserted)");
            self.help(&[
                "I was expecting to see something like `(' or `\\{' or",
                "`\\}' here. If you typed, e.g., `{' instead of `\\{', you",
                "should probably delete the `{' by typing `1' now, so that",
                "braces don't get unbalanced. Otherwise just proceed.",
                "Acceptable delimiters are characters whose \\delcode is",
                "nonnegative, or you can use `\\delimiter <delimiter code>'.",
            ]);
            self.back_error();
            self.cur_val = 0;
        }
        self.set_small_fam(p, (self.cur_val / 0o4000000) % 16);
        self.set_small_char(p, qi((self.cur_val / 0o10000) % 256));
        self.set_large_fam(p, (self.cur_val / 256) % 16);
        self.set_large_char(p, qi(self.cur_val % 256));
    }

    /// §1163 `math_radical` — `procedure math_radical;`
    /// Appends a radical noad and scans its delimiter and nucleus.
    /// Example: `\radical"270370 x`.
    pub fn math_radical(&mut self) {
        let n = self.get_node(RADICAL_NOAD_SIZE);
        self.tail_append(n);
        let tail = self.cur_list.tail_field;
        self.set_type(tail, RADICAL_NOAD);
        self.set_subtype(tail, NORMAL);
        self.mem[nucleus(tail)] = self.empty_field;
        self.mem[subscr(tail)] = self.empty_field;
        self.mem[supscr(tail)] = self.empty_field;
        self.scan_delimiter(left_delimiter(tail), true);
        self.scan_math(nucleus(tail));
    }

    /// §1165 `math_ac` — `procedure math_ac;`
    /// Appends an accent noad for `\mathaccent` (or a misused `\accent`).
    /// Example: `\mathaccent"7016 x`.
    pub fn math_ac(&mut self) {
        if self.cur_cmd == ACCENT {
            // §1166 Complain that the user should have said \mathaccent
            self.print_err("Please use ");
            self.print_esc("mathaccent");
            self.print(" for accents in math mode");
            self.help(&[
                "I'm changing \\accent to \\mathaccent here; wish me luck.",
                "(Accents are not the same in formulas as they are in text.)",
            ]);
            self.error();
        }
        let n = self.get_node(ACCENT_NOAD_SIZE);
        self.tail_append(n);
        let tail = self.cur_list.tail_field;
        self.set_type(tail, ACCENT_NOAD);
        self.set_subtype(tail, NORMAL);
        self.mem[nucleus(tail)] = self.empty_field;
        self.mem[subscr(tail)] = self.empty_field;
        self.mem[supscr(tail)] = self.empty_field;
        self.set_math_type(accent_chr(tail), MATH_CHAR);
        self.scan_fifteen_bit_int();
        self.set_character(accent_chr(tail), qi(self.cur_val % 256));
        if self.cur_val >= VAR_CODE && self.fam_in_range() {
            self.set_fam(accent_chr(tail), self.cur_fam());
        } else {
            self.set_fam(accent_chr(tail), (self.cur_val / 256) % 16);
        }
        self.scan_math(nucleus(tail));
    }

    /// §1172 `append_choices` — `procedure append_choices;`
    /// Appends a choice node and starts scanning its first mlist.
    /// Example: `\mathchoice{D}{T}{S}{SS}` -> scanning `{D}`.
    pub fn append_choices(&mut self) {
        let c = self.new_choice();
        self.tail_append(c);
        self.save_ptr += 1;
        self.set_saved(-1, 0);
        self.push_math(MATH_CHOICE_GROUP);
        self.scan_left_brace();
    }

    /// §1174 `build_choices` — `procedure build_choices;`
    /// Stores the just-finished mlist of `\mathchoice` and starts the next.
    /// Example: after `{D}` -> `display_mlist(tail)` set, scanning `{T}`.
    pub fn build_choices(&mut self) {
        let p: i32; // the current mlist
        self.unsave();
        p = self.fin_mlist(NULL);
        let tail = self.cur_list.tail_field;
        match self.saved(-1) {
            0 => self.set_display_mlist(tail, p),
            1 => self.set_text_mlist(tail, p),
            2 => self.set_script_mlist(tail, p),
            3 => {
                self.set_script_script_mlist(tail, p);
                self.save_ptr -= 1;
                return;
            }
            _ => {} // there are no other cases
        }
        self.set_saved(-1, self.saved(-1) + 1);
        self.push_math(MATH_CHOICE_GROUP);
        self.scan_left_brace();
    }

    /// §1176 `sub_sup` — `procedure sub_sup;`
    /// Attaches a subscript or superscript to the previous nucleus.
    /// Example: `x^2` -> `supscr(tail)` gets `2`.
    pub fn sub_sup(&mut self) {
        let mut t: i32; // type of previous sub/superscript
        let mut p: i32; // field to be filled by scan_math
        t = EMPTY;
        p = NULL;
        let tail = self.cur_list.tail_field;
        if tail != self.cur_list.head_field && self.scripts_allowed(tail) {
            p = supscr(tail) + self.cur_cmd - SUP_MARK; // supscr or subscr
            t = self.math_type(p);
        }
        if p == NULL || t != EMPTY {
            // §1177 Insert a dummy noad to be sub/superscripted
            let n = self.new_noad();
            self.tail_append(n);
            p = supscr(self.cur_list.tail_field) + self.cur_cmd - SUP_MARK; // supscr or subscr
            if t != EMPTY {
                if self.cur_cmd == SUP_MARK {
                    self.print_err("Double superscript");
                    self.help(&["I treat `x^1^2' essentially like `x^1{}^2'."]);
                } else {
                    self.print_err("Double subscript");
                    self.help(&["I treat `x_1_2' essentially like `x_1{}_2'."]);
                }
                self.error();
            }
        }
        self.scan_math(p);
    }

    /// §1181 `math_fraction` — `procedure math_fraction;`
    /// Starts a generalized fraction (`\over`, `\atop`, `\above`, …):
    /// the mlist so far becomes the numerator of `incompleat_noad`.
    /// Example: `a\over b` -> fraction noad with numerator `a`.
    pub fn math_fraction(&mut self) {
        let c: i32; // the type of generalized fraction we are scanning
        c = self.cur_chr;
        if self.cur_list.aux_field.int() != NULL {
            // §1183 Ignore the fraction operation and complain about this
            // ambiguous case
            if c >= DELIMITED_CODE {
                self.scan_delimiter(GARBAGE, false);
                self.scan_delimiter(GARBAGE, false);
            }
            if c % DELIMITED_CODE == ABOVE_CODE {
                self.scan_dimen(false, false, false); // scan_normal_dimen
            }
            self.print_err("Ambiguous; you need another { and }");
            self.help(&[
                "I'm ignoring this fraction specification, since I don't",
                "know whether a construction like `x \\over y \\over z'",
                "means `{x \\over y} \\over z' or `x \\over {y \\over z}'.",
            ]);
            self.error();
        } else {
            let inc = self.get_node(FRACTION_NOAD_SIZE);
            self.cur_list.aux_field.set_int(inc); // incompleat_noad
            self.set_type(inc, FRACTION_NOAD);
            self.set_subtype(inc, NORMAL);
            self.set_math_type(numerator(inc), SUB_MLIST);
            self.set_info(numerator(inc), self.link(self.cur_list.head_field));
            self.mem[denominator(inc)] = self.empty_field;
            self.mem[left_delimiter(inc)] = self.null_delimiter;
            self.mem[right_delimiter(inc)] = self.null_delimiter;
            self.set_link(self.cur_list.head_field, NULL);
            self.cur_list.tail_field = self.cur_list.head_field;
            // §1182 Use code c to distinguish between generalized fractions
            if c >= DELIMITED_CODE {
                self.scan_delimiter(left_delimiter(inc), false);
                self.scan_delimiter(right_delimiter(inc), false);
            }
            match c % DELIMITED_CODE {
                ABOVE_CODE => {
                    self.scan_dimen(false, false, false); // scan_normal_dimen
                    self.set_thickness(inc, self.cur_val);
                }
                OVER_CODE => self.set_thickness(inc, DEFAULT_CODE),
                ATOP_CODE => self.set_thickness(inc, 0),
                _ => {} // there are no other cases
            }
        }
    }

    /// §1184 `fin_mlist` — `function fin_mlist(p:pointer):pointer;`
    /// Finishes the current mlist (with `right_noad` `p` if not null),
    /// pops the nest and returns the mlist.
    /// Example: end of `{a\over b}` -> the fraction noad.
    pub fn fin_mlist(&mut self, p: i32) -> i32 {
        let q: i32; // the mlist to return
        let inc = self.cur_list.aux_field.int(); // incompleat_noad
        if inc != NULL {
            // §1185 Compleat the incompleat noad
            self.set_math_type(denominator(inc), SUB_MLIST);
            self.set_info(denominator(inc), self.link(self.cur_list.head_field));
            if p == NULL {
                q = inc;
            } else {
                q = self.info(numerator(inc));
                // etex.ch: `delim_ptr` (eTeX_aux) is the last `\left`/`\middle`
                let delim_ptr = self.cur_list.etex_aux_field;
                if (self.type_(q) != LEFT_NOAD) || (delim_ptr == NULL) {
                    self.confusion("right");
                }
                self.set_info(numerator(inc), self.link(delim_ptr));
                self.set_link(delim_ptr, inc);
                self.set_link(inc, p);
            }
        } else {
            self.set_link(self.cur_list.tail_field, p);
            q = self.link(self.cur_list.head_field);
        }
        self.pop_nest();
        q
    }

    /// §1191 (etex.ch) `math_left_right` — `procedure math_left_right;`
    /// Handles `\left` (opens a group), `\middle` (closes the group and
    /// opens a new one) and `\right` (closes it into an `inner_noad`).
    /// Example: `\left( x \middle| y \right)` -> inner noad around `( x | y )`.
    pub fn math_left_right(&mut self) {
        let t: i32; // left_noad or right_noad (or middle_noad)
        let p: i32; // new noad
        let q: i32; // resulting mlist
        t = self.cur_chr;
        if t != LEFT_NOAD && self.cur_group != MATH_LEFT_GROUP {
            // §1192 (etex.ch) Try to recover from mismatched \right
            if self.cur_group == MATH_SHIFT_GROUP {
                self.scan_delimiter(GARBAGE, false);
                self.print_err("Extra ");
                if t == MIDDLE_NOAD {
                    self.print_esc("middle");
                    self.help(&["I'm ignoring a \\middle that had no matching \\left."]);
                } else {
                    self.print_esc("right");
                    self.help(&["I'm ignoring a \\right that had no matching \\left."]);
                }
                self.error();
            } else {
                self.off_save();
            }
        } else {
            p = self.new_noad();
            self.set_type(p, t);
            self.scan_delimiter(delimiter(p), false);
            if t == MIDDLE_NOAD {
                self.set_type(p, RIGHT_NOAD);
                self.set_subtype(p, MIDDLE_NOAD);
            }
            if t == LEFT_NOAD {
                q = p;
            } else {
                q = self.fin_mlist(p);
                self.unsave(); // end of math_left_group
            }
            if t != RIGHT_NOAD {
                self.push_math(MATH_LEFT_GROUP);
                self.set_link(self.cur_list.head_field, q);
                self.cur_list.tail_field = p;
                self.cur_list.etex_aux_field = p; // etex.ch: delim_ptr:=p
            } else {
                let n = self.new_noad();
                self.tail_append(n);
                let tail = self.cur_list.tail_field;
                self.set_type(tail, INNER_NOAD);
                self.set_math_type(nucleus(tail), SUB_MLIST);
                self.set_info(nucleus(tail), q);
            }
        }
    }

    /// §1195 `@<Check that the necessary fonts for math symbols are
    /// present; if not, flush the current math lists and set
    /// |danger:=true|@>`, used twice by `after_math` (§1194).
    /// Example: `\textfont2=nullfont` -> error, `*danger=true`.
    fn after_math_check_fonts(&mut self, danger: &mut bool) {
        if self.font_params[self.fam_fnt(2 + TEXT_SIZE)] < TOTAL_MATHSY_PARAMS
            || self.font_params[self.fam_fnt(2 + SCRIPT_SIZE)] < TOTAL_MATHSY_PARAMS
            || self.font_params[self.fam_fnt(2 + SCRIPT_SCRIPT_SIZE)] < TOTAL_MATHSY_PARAMS
        {
            self.print_err("Math formula deleted: Insufficient symbol fonts");
            self.help(&[
                "Sorry, but I can't typeset math unless \\textfont 2",
                "and \\scriptfont 2 and \\scriptscriptfont 2 have all",
                "the \\fontdimen values needed in math symbol fonts.",
            ]);
            self.error();
            self.flush_math();
            *danger = true;
        } else if self.font_params[self.fam_fnt(3 + TEXT_SIZE)] < TOTAL_MATHEX_PARAMS
            || self.font_params[self.fam_fnt(3 + SCRIPT_SIZE)] < TOTAL_MATHEX_PARAMS
            || self.font_params[self.fam_fnt(3 + SCRIPT_SCRIPT_SIZE)] < TOTAL_MATHEX_PARAMS
        {
            self.print_err("Math formula deleted: Insufficient extension fonts");
            self.help(&[
                "Sorry, but I can't typeset math unless \\textfont 3",
                "and \\scriptfont 3 and \\scriptscriptfont 3 have all",
                "the \\fontdimen values needed in math extension fonts.",
            ]);
            self.error();
            self.flush_math();
            *danger = true;
        }
    }

    /// §1197 `@<Check that another \.\$ follows@>`, used by `after_math`
    /// (§1194).
    /// Example: `$$x$ ` -> error "Display math should end with $$".
    fn after_math_check_dollar(&mut self) {
        self.get_x_token();
        if self.cur_cmd != MATH_SHIFT {
            self.print_err("Display math should end with $$");
            self.help(&[
                "The `$' that I just saw supposedly matches a previous `$$'.",
                "So I shall assume that you typed `$$' both times.",
            ]);
            self.back_error();
        }
    }

    /// §1194 `after_math` — `procedure after_math;`
    /// Finishes a formula at its closing `$` (text) or `$$` (display,
    /// with optional equation number).
    /// Example: `$x$` -> math node, hlist of `x`, math node.
    pub fn after_math(&mut self) {
        let mut l: bool; // `\leqno` instead of `\eqno`
        let mut danger: bool; // not enough symbol fonts are present
        let mut m: i32; // mmode or -mmode
        let mut p: i32; // the formula
        let a: i32; // box containing equation number
        // §1198 Local variables for finishing a displayed formula
        let mut b: i32; // box containing the equation
        let mut w: i32; // width of the equation
        let z: i32; // width of the line
        let mut e: i32; // width of equation number
        let q: i32; // width of equation number plus space to separate from equation
        let mut d: i32; // displacement of equation in the line
        let mut s: i32; // move the line right this much
        let g1: i32; // glue parameter code for before
        let mut g2: i32; // glue parameter code for after
        let r: i32; // kern node used to position the display
        let t: i32; // tail of adjustment list
        let mut j: i32 = NULL; // prototype box (etex.ch)
        danger = false;
        // §1477 Retrieve the prototype box
        if self.cur_list.mode_field == MMODE {
            j = self.cur_list.etex_aux_field; // LR_box
        }
        self.after_math_check_fonts(&mut danger);
        m = self.cur_list.mode_field;
        l = false;
        p = self.fin_mlist(NULL); // this pops the nest
        if self.cur_list.mode_field == -m {
            // end of equation number
            self.after_math_check_dollar();
            self.cur_mlist = p;
            self.cur_style = TEXT_STYLE;
            self.mlist_penalties = false;
            self.mlist_to_hlist();
            a = self.hpack(self.link(TEMP_HEAD), 0, ADDITIONAL);
            self.set_box_lr(a, DLIST); // etex.ch
            self.unsave();
            self.save_ptr -= 1; // now cur_group=math_shift_group
            if self.saved(0) == 1 {
                l = true;
            }
            danger = false;
            // §1477 Retrieve the prototype box
            if self.cur_list.mode_field == MMODE {
                j = self.cur_list.etex_aux_field; // LR_box
            }
            self.after_math_check_fonts(&mut danger);
            m = self.cur_list.mode_field;
            p = self.fin_mlist(NULL);
        } else {
            a = NULL;
        }
        if m < 0 {
            // §1196 Finish math in text
            let n = self.new_math(self.math_surround(), BEFORE);
            self.tail_append(n);
            self.cur_mlist = p;
            self.cur_style = TEXT_STYLE;
            self.mlist_penalties = self.cur_list.mode_field > 0;
            self.mlist_to_hlist();
            self.set_link(self.cur_list.tail_field, self.link(TEMP_HEAD));
            while self.link(self.cur_list.tail_field) != NULL {
                self.cur_list.tail_field = self.link(self.cur_list.tail_field);
            }
            let n = self.new_math(self.math_surround(), AFTER);
            self.tail_append(n);
            self.cur_list.aux_field.set_lh(1000); // space_factor:=1000
            self.unsave();
        } else {
            if a == NULL {
                self.after_math_check_dollar();
            }
            // §1199 Finish displayed math
            self.cur_mlist = p;
            self.cur_style = DISPLAY_STYLE;
            self.mlist_penalties = false;
            self.mlist_to_hlist();
            p = self.link(TEMP_HEAD);
            self.adjust_tail = ADJUST_HEAD;
            b = self.hpack(p, 0, ADDITIONAL);
            p = self.list_ptr(b);
            t = self.adjust_tail;
            self.adjust_tail = NULL;
            w = self.width(b);
            z = self.display_width();
            s = self.display_indent();
            if self.pre_display_direction() < 0 {
                s = -s - z; // etex.ch
            }
            if a == NULL || danger {
                e = 0;
                q = 0;
            } else {
                e = self.width(a);
                q = e + self.math_quad(TEXT_SIZE);
            }
            if w + q > z {
                // §1201 Squeeze the equation as much as possible; if there is
                // an equation number that should go on a separate line by
                // itself, set e:=0
                if e != 0
                    && (w - self.total_shrink[NORMAL as usize] + q <= z
                        || self.total_shrink[FIL as usize] != 0
                        || self.total_shrink[FILL as usize] != 0
                        || self.total_shrink[FILLL as usize] != 0)
                {
                    self.free_node(b, BOX_NODE_SIZE);
                    b = self.hpack(p, z - q, EXACTLY);
                } else {
                    e = 0;
                    if w > z {
                        self.free_node(b, BOX_NODE_SIZE);
                        b = self.hpack(p, z, EXACTLY);
                    }
                }
                w = self.width(b);
            }
            // §1202 Determine the displacement, d, of the left edge of the
            // equation, with respect to the line size z, assuming that l=false
            self.set_box_lr(b, DLIST); // etex.ch
            d = self.half(z - w);
            if e > 0 && d < 2 * e {
                // too close
                d = self.half(z - w - e);
                if p != NULL && !self.is_char_node(p) && self.type_(p) == GLUE_NODE {
                    d = 0;
                }
            }
            // §1203 Append the glue or equation number preceding the display
            let n = self.new_penalty(self.pre_display_penalty());
            self.tail_append(n);
            if d + s <= self.pre_display_size() || l {
                // not enough clearance
                g1 = ABOVE_DISPLAY_SKIP_CODE;
                g2 = BELOW_DISPLAY_SKIP_CODE;
            } else {
                g1 = ABOVE_DISPLAY_SHORT_SKIP_CODE;
                g2 = BELOW_DISPLAY_SHORT_SKIP_CODE;
            }
            if l && e == 0 {
                // it follows that type(a)=hlist_node
                self.app_display(j, a, 0); // etex.ch
                let n = self.new_penalty(INF_PENALTY);
                self.tail_append(n);
            } else {
                let n = self.new_param_glue(g1);
                self.tail_append(n);
            }
            // §1204 Append the display and perhaps also the equation number
            if e != 0 {
                r = self.new_kern(z - w - e - d);
                if l {
                    self.set_link(a, r);
                    self.set_link(r, b);
                    b = a;
                    d = 0;
                } else {
                    self.set_link(b, r);
                    self.set_link(r, a);
                }
                b = self.hpack(b, 0, ADDITIONAL);
            }
            self.app_display(j, b, d); // etex.ch
            // §1205 Append the glue or equation number following the display
            if a != NULL && e == 0 && !l {
                let n = self.new_penalty(INF_PENALTY);
                self.tail_append(n);
                self.app_display(j, a, z - self.width(a)); // etex.ch
                g2 = 0;
            }
            if t != ADJUST_HEAD {
                // migrating material comes after equation number
                self.set_link(self.cur_list.tail_field, self.link(ADJUST_HEAD));
                self.cur_list.tail_field = t;
            }
            let n = self.new_penalty(self.post_display_penalty());
            self.tail_append(n);
            if g2 > 0 {
                let n = self.new_param_glue(g2);
                self.tail_append(n);
            }
            self.flush_node_list(j); // §1478 Flush the prototype box
            self.resume_after_display();
        }
    }

    /// §1200 `resume_after_display` — `procedure resume_after_display;`
    /// Returns to horizontal mode after a display, continuing the paragraph.
    /// Example: after `$$x$$` -> `prev_graf` advanced by 3, hmode.
    pub fn resume_after_display(&mut self) {
        if self.cur_group != MATH_SHIFT_GROUP {
            self.confusion("display");
        }
        self.unsave();
        self.cur_list.pg_field += 3;
        self.push_nest();
        self.cur_list.mode_field = HMODE;
        self.cur_list.aux_field.set_lh(1000); // space_factor:=1000
        self.set_cur_lang();
        self.cur_list.aux_field.set_rh(self.cur_lang); // clang:=cur_lang
        let lhm = self.norm_min(self.left_hyphen_min());
        let rhm = self.norm_min(self.right_hyphen_min());
        self.cur_list.pg_field = (lhm * 0o100 + rhm) * 0o200000 + self.cur_lang;
        // §443 Scan an optional space
        self.get_x_token();
        if self.cur_cmd != SPACER {
            self.back_input();
        }
        if self.nest_ptr == 1 {
            self.build_page();
        }
    }
}
