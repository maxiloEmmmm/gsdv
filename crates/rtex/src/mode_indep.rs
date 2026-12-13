//! [49] Mode-independent processing (tex.web §1208–§1298).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1222 `char_def_code`: `shorthand_def` for .{chardef}
pub const CHAR_DEF_CODE: i32 = 0;
/// §1222 `count_def_code`: `shorthand_def` for .{countdef}
pub const COUNT_DEF_CODE: i32 = 2;
/// §1222 `dimen_def_code`: `shorthand_def` for .{dimendef}
pub const DIMEN_DEF_CODE: i32 = 3;
/// §1222 `math_char_def_code`: `shorthand_def` for .{mathchardef}
pub const MATH_CHAR_DEF_CODE: i32 = 1;
/// §1222 `mu_skip_def_code`: `shorthand_def` for .{muskipdef}
pub const MU_SKIP_DEF_CODE: i32 = 5;
/// §1222 `skip_def_code`: `shorthand_def` for .{skipdef}
pub const SKIP_DEF_CODE: i32 = 4;
/// §1222 `toks_def_code`: `shorthand_def` for .{toksdef}
pub const TOKS_DEF_CODE: i32 = 6;
/// §1291 `show_box_code`: .{showbox}
pub const SHOW_BOX_CODE: i32 = 1;
/// §1291 `show_code`: .{show}
pub const SHOW_CODE: i32 = 0;
/// §1291 `show_lists_code`: .{showlists}
pub const SHOW_LISTS_CODE: i32 = 3;
/// §1291 `show_the_code`: .{showthe}
pub const SHOW_THE_CODE: i32 = 2;

impl Globals {
    /// §1211 `prefixed_command`: performs an assignment, after any
    /// `\global`, `\long`, `\outer` prefixes.
    /// Example: `\global\advance\count0 by 2`.
    pub fn prefixed_command(&mut self) {
        let mut a: i32 = 0;
        while self.cur_cmd == PREFIX {
            if !odd(a / self.cur_chr) {
                a += self.cur_chr;
            }
            self.get_next_nonblank_nonrelax_noncall();
            if self.cur_cmd <= MAX_NON_PREFIXED_COMMAND {
                // §1212 Discard erroneous prefixes and return
                self.print_err("You can't use a prefix with `");
                self.print_cmd_chr(self.cur_cmd, self.cur_chr);
                self.print_char(b'\'' as i32);
                self.help(&["I'll pretend you didn't say \\long or \\outer or \\global."]);
                if self.etex_ex() {
                    self.help_line[0] =
                        "I'll pretend you didn't say \\long or \\outer or \\global or \\protected.";
                }
                self.back_error();
                return;
            }
            if self.tracing_commands() > 2 && self.etex_ex() {
                self.show_cur_cmd_chr(); // etex.ch
            }
        }
        // §1213 Discard the prefixes \long and \outer if they are irrelevant
        let j; // etex.ch: protected_token or 0
        if a >= 8 {
            j = PROTECTED_TOKEN;
            a -= 8;
        } else {
            j = 0;
        }
        if self.cur_cmd != DEF && (a % 4 != 0 || j != 0) {
            self.print_err("You can't use `");
            self.print_esc("long");
            self.print("' or `");
            self.print_esc("outer");
            self.help(&["I'll pretend you didn't say \\long or \\outer here."]);
            if self.etex_ex() {
                self.help_line[0] =
                    "I'll pretend you didn't say \\long or \\outer or \\protected here.";
                self.print("' or `");
                self.print_esc("protected");
            }
            self.print("' with `");
            self.print_cmd_chr(self.cur_cmd, self.cur_chr);
            self.print_char(b'\'' as i32);
            self.error();
        }
        // §1214 Adjust for the setting of \globaldefs
        if self.global_defs() != 0 {
            if self.global_defs() < 0 {
                if a >= 4 {
                    a -= 4;
                }
            } else if a < 4 {
                a += 4;
            }
        }
        'done: {
            match self.cur_cmd {
                // §1217 Assignments
                SET_FONT => self.define(a, CUR_FONT_LOC, DATA, self.cur_chr),
                DEF => {
                    // §1218
                    if odd(self.cur_chr) && a < 4 && self.global_defs() >= 0 {
                        a += 4;
                    }
                    let e = self.cur_chr >= 2;
                    self.get_r_token();
                    let p = self.cur_cs;
                    let _q = self.scan_toks(true, e);
                    if j != 0 {
                        // etex.ch: a \protected macro starts with protected_token
                        let q = self.get_avail();
                        self.set_info(q, j);
                        self.set_link(q, self.link(self.def_ref));
                        self.set_link(self.def_ref, q);
                    }
                    self.define(a, p, CALL + (a % 4), self.def_ref);
                }
                LET => {
                    // §1221
                    let n = self.cur_chr;
                    self.get_r_token();
                    let p = self.cur_cs;
                    if n == NORMAL {
                        loop {
                            self.get_token();
                            if self.cur_cmd != SPACER {
                                break;
                            }
                        }
                        if self.cur_tok == OTHER_TOKEN + b'=' as i32 {
                            self.get_token();
                            if self.cur_cmd == SPACER {
                                self.get_token();
                            }
                        }
                    } else {
                        self.get_token();
                        let q = self.cur_tok;
                        self.get_token();
                        self.back_input();
                        self.cur_tok = q;
                        self.back_input(); // look ahead, then back up
                    } // note that back_input doesn't affect cur_cmd, cur_chr
                    if self.cur_cmd >= CALL {
                        self.add_token_ref(self.cur_chr);
                    } else if (self.cur_cmd == REGISTER || self.cur_cmd == TOKS_REGISTER)
                        && (self.cur_chr < MEM_BOT || self.cur_chr > LO_MEM_STAT_MAX)
                    {
                        self.add_sa_ref(self.cur_chr); // etex.ch
                    }
                    self.define(a, p, self.cur_cmd, self.cur_chr);
                }
                SHORTHAND_DEF => {
                    // §1224
                    let n = self.cur_chr;
                    self.get_r_token();
                    let p = self.cur_cs;
                    self.define(a, p, RELAX, 256);
                    self.scan_optional_equals();
                    match n {
                        CHAR_DEF_CODE => {
                            self.scan_char_num();
                            self.define(a, p, CHAR_GIVEN, self.cur_val);
                        }
                        MATH_CHAR_DEF_CODE => {
                            self.scan_fifteen_bit_int();
                            self.define(a, p, MATH_GIVEN, self.cur_val);
                        }
                        _ => {
                            self.scan_register_num();
                            if self.cur_val > 255 {
                                // etex.ch: a sparse array element
                                let mut j = n - COUNT_DEF_CODE; // int_val..box_val
                                if j > MU_VAL {
                                    j = TOK_VAL; // int_val..mu_val or tok_val
                                }
                                self.find_sa_element(j, self.cur_val, true);
                                self.add_sa_ref(self.cur_ptr);
                                if j == TOK_VAL {
                                    j = TOKS_REGISTER;
                                } else {
                                    j = REGISTER;
                                }
                                self.define(a, p, j, self.cur_ptr);
                            } else {
                                match n {
                                    COUNT_DEF_CODE => {
                                        self.define(a, p, ASSIGN_INT, COUNT_BASE + self.cur_val)
                                    }
                                    DIMEN_DEF_CODE => {
                                        self.define(a, p, ASSIGN_DIMEN, SCALED_BASE + self.cur_val)
                                    }
                                    SKIP_DEF_CODE => {
                                        self.define(a, p, ASSIGN_GLUE, SKIP_BASE + self.cur_val)
                                    }
                                    MU_SKIP_DEF_CODE => self.define(
                                        a,
                                        p,
                                        ASSIGN_MU_GLUE,
                                        MU_SKIP_BASE + self.cur_val,
                                    ),
                                    _ => self.define(a, p, ASSIGN_TOKS, TOKS_BASE + self.cur_val),
                                } // there are no other cases
                            }
                        }
                    }
                }
                READ_TO_CS => {
                    // §1225
                    let j = self.cur_chr; // etex.ch: \read or \readline
                    self.scan_int();
                    let n = self.cur_val;
                    if !self.scan_keyword("to") {
                        self.print_err("Missing `to' inserted");
                        self.help(&[
                            "You should have said `\\read<number> to \\cs'.",
                            "I'm going to look for the \\cs now.",
                        ]);
                        self.error();
                    }
                    self.get_r_token();
                    let p = self.cur_cs;
                    self.read_toks(n, p, j);
                    self.define(a, p, CALL, self.cur_val);
                }
                TOKS_REGISTER | ASSIGN_TOKS => {
                    // §1226
                    let mut q = self.cur_cs;
                    let mut e = false; // just in case, will be set true for sparse array elements
                    if self.cur_cmd == TOKS_REGISTER {
                        if self.cur_chr == MEM_BOT {
                            self.scan_register_num();
                            if self.cur_val > 255 {
                                self.find_sa_element(TOK_VAL, self.cur_val, true);
                                self.cur_chr = self.cur_ptr;
                                e = true;
                            } else {
                                self.cur_chr = TOKS_BASE + self.cur_val;
                            }
                        } else {
                            e = true;
                        }
                    }
                    let p = self.cur_chr; // p=every_par_loc or output_routine_loc or ...
                    self.scan_optional_equals();
                    self.get_next_nonblank_nonrelax_noncall();
                    if self.cur_cmd != LEFT_BRACE {
                        // §1227 If the right-hand side is a token parameter or token
                        // register, finish the assignment and goto done
                        if self.cur_cmd == TOKS_REGISTER || self.cur_cmd == ASSIGN_TOKS {
                            if self.cur_cmd == TOKS_REGISTER {
                                if self.cur_chr == MEM_BOT {
                                    self.scan_register_num();
                                    if self.cur_val < 256 {
                                        q = self.equiv(TOKS_BASE + self.cur_val);
                                    } else {
                                        self.find_sa_element(TOK_VAL, self.cur_val, false);
                                        if self.cur_ptr == NULL {
                                            q = NULL;
                                        } else {
                                            q = self.sa_ptr(self.cur_ptr);
                                        }
                                    }
                                } else {
                                    q = self.sa_ptr(self.cur_chr);
                                }
                            } else {
                                q = self.equiv(self.cur_chr);
                            }
                            if q == NULL {
                                self.sa_define(a, e, p, UNDEFINED_CS, NULL);
                            } else {
                                self.add_token_ref(q);
                                self.sa_define(a, e, p, CALL, q);
                            }
                            break 'done;
                        }
                    }
                    self.back_input();
                    self.cur_cs = q;
                    q = self.scan_toks(false, false);
                    if self.link(self.def_ref) == NULL {
                        // empty list: revert to the default
                        self.sa_define(a, e, p, UNDEFINED_CS, NULL);
                        self.free_avail(self.def_ref);
                    } else {
                        if p == OUTPUT_ROUTINE_LOC && !e {
                            // enclose in curlies
                            let r = self.get_avail();
                            self.set_link(q, r);
                            q = r;
                            self.set_info(q, RIGHT_BRACE_TOKEN + b'}' as i32);
                            q = self.get_avail();
                            self.set_info(q, LEFT_BRACE_TOKEN + b'{' as i32);
                            self.set_link(q, self.link(self.def_ref));
                            self.set_link(self.def_ref, q);
                        }
                        self.sa_define(a, e, p, CALL, self.def_ref);
                    }
                }
                ASSIGN_INT => {
                    // §1228
                    let p = self.cur_chr;
                    self.scan_optional_equals();
                    self.scan_int();
                    self.word_define(a, p, self.cur_val);
                }
                ASSIGN_DIMEN => {
                    let p = self.cur_chr;
                    self.scan_optional_equals();
                    self.scan_normal_dimen();
                    self.word_define(a, p, self.cur_val);
                }
                ASSIGN_GLUE | ASSIGN_MU_GLUE => {
                    let p = self.cur_chr;
                    let n = self.cur_cmd;
                    self.scan_optional_equals();
                    if n == ASSIGN_MU_GLUE {
                        self.scan_glue(MU_VAL);
                    } else {
                        self.scan_glue(GLUE_VAL);
                    }
                    self.trap_zero_glue();
                    self.define(a, p, GLUE_REF, self.cur_val);
                }
                DEF_CODE => {
                    // §1232
                    // §1233 Let n be the largest legal code value, based on cur_chr
                    let n = if self.cur_chr == CAT_CODE_BASE {
                        MAX_CHAR_CODE
                    } else if self.cur_chr == MATH_CODE_BASE {
                        0o100000
                    } else if self.cur_chr == SF_CODE_BASE {
                        0o77777
                    } else if self.cur_chr == DEL_CODE_BASE {
                        0o77777777
                    } else {
                        255
                    };
                    let mut p = self.cur_chr;
                    self.scan_char_num();
                    p += self.cur_val;
                    self.scan_optional_equals();
                    self.scan_int();
                    if (self.cur_val < 0 && p < DEL_CODE_BASE) || self.cur_val > n {
                        self.print_err("Invalid code (");
                        self.print_int(self.cur_val);
                        if p < DEL_CODE_BASE {
                            self.print("), should be in the range 0..");
                        } else {
                            self.print("), should be at most ");
                        }
                        self.print_int(n);
                        self.help(&["I'm going to use 0 instead of that illegal code value."]);
                        self.error();
                        self.cur_val = 0;
                    }
                    if p < MATH_CODE_BASE {
                        self.define(a, p, DATA, self.cur_val);
                    } else if p < DEL_CODE_BASE {
                        self.define(a, p, DATA, hi(self.cur_val));
                    } else {
                        self.word_define(a, p, self.cur_val);
                    }
                }
                DEF_FAMILY => {
                    // §1234
                    let mut p = self.cur_chr;
                    self.scan_four_bit_int();
                    p += self.cur_val;
                    self.scan_optional_equals();
                    self.scan_font_ident();
                    self.define(a, p, DATA, self.cur_val);
                }
                REGISTER | ADVANCE | MULTIPLY | DIVIDE => self.do_register_command(a), // §1235
                SET_BOX => {
                    // §1241 (etex.ch)
                    self.scan_register_num();
                    let n = if a >= 4 {
                        GLOBAL_BOX_FLAG + self.cur_val
                    } else {
                        BOX_FLAG + self.cur_val
                    };
                    self.scan_optional_equals();
                    if self.set_box_allowed {
                        self.scan_box(n);
                    } else {
                        self.print_err("Improper ");
                        self.print_esc("setbox");
                        self.help(&[
                            "Sorry, \\setbox is not allowed after \\halign in a display,",
                            "or between \\accent and an accented character.",
                        ]);
                        self.error();
                    }
                }
                // §1242
                SET_AUX => self.alter_aux(),
                SET_PREV_GRAF => self.alter_prev_graf(),
                SET_PAGE_DIMEN => self.alter_page_so_far(),
                SET_PAGE_INT => self.alter_integer(),
                SET_BOX_DIMEN => self.alter_box_dimen(),
                SET_SHAPE => {
                    // §1248
                    let q = self.cur_chr; // etex.ch: \parshape or a penalties array
                    self.scan_optional_equals();
                    self.scan_int();
                    let mut n = self.cur_val;
                    let p;
                    if n <= 0 {
                        p = NULL;
                    } else if q > PAR_SHAPE_LOC {
                        // etex.ch: \interlinepenalties etc.
                        n = (self.cur_val / 2) + 1;
                        p = self.get_node(2 * n + 1);
                        self.set_info(p, n);
                        n = self.cur_val;
                        self.mem[p + 1].set_int(n); // number of penalties
                        for j in p + 2..=p + n + 1 {
                            self.scan_int();
                            self.mem[j].set_int(self.cur_val); // penalty values
                        }
                        if !odd(n) {
                            self.mem[p + n + 2].set_int(0); // unused
                        }
                    } else {
                        p = self.get_node(2 * n + 1);
                        self.set_info(p, n);
                        for j in 1..=n {
                            self.scan_normal_dimen();
                            self.mem[p + 2 * j - 1].set_sc(self.cur_val); // indentation
                            self.scan_normal_dimen();
                            self.mem[p + 2 * j].set_sc(self.cur_val); // width
                        }
                    }
                    self.define(a, q, SHAPE_REF, p);
                }
                HYPH_DATA => {
                    // §1252
                    if self.cur_chr == 1 {
                        self.new_patterns(); // INITEX
                        break 'done;
                    } else {
                        self.new_hyph_exceptions();
                        break 'done;
                    }
                }
                ASSIGN_FONT_DIMEN => {
                    // §1253
                    self.find_font_dimen(true);
                    let k = self.cur_val;
                    self.scan_optional_equals();
                    self.scan_normal_dimen();
                    self.font_info[k].set_sc(self.cur_val);
                }
                ASSIGN_FONT_INT => {
                    let n = self.cur_chr;
                    self.scan_font_ident();
                    let f = self.cur_val;
                    self.scan_optional_equals();
                    self.scan_int();
                    if n == 0 {
                        self.hyphen_char[f] = self.cur_val;
                    } else {
                        self.skew_char[f] = self.cur_val;
                    }
                }
                DEF_FONT => self.new_font(a),              // §1256
                SET_INTERACTION => self.new_interaction(), // §1264
                _ => self.confusion("prefix"),
            }
        }
        // done: §1269 Insert a token saved by \afterassignment, if any
        if self.after_token != 0 {
            self.cur_tok = self.after_token;
            self.back_input();
            self.after_token = 0;
        }
    }

    /// §1215 `get_r_token`: gets a redefinable control sequence into `cur_cs`.
    /// Example: `\def x{}` -> `! Missing control sequence inserted.`
    pub fn get_r_token(&mut self) {
        loop {
            // restart:
            loop {
                self.get_token();
                if self.cur_tok != SPACE_TOKEN {
                    break;
                }
            }
            if self.cur_cs == 0 || self.cur_cs > FROZEN_CONTROL_SEQUENCE {
                self.print_err("Missing control sequence inserted");
                self.help(&[
                    "Please don't say `\\def cs{...}', say `\\def\\cs{...}'.",
                    "I've inserted an inaccessible control sequence so that your",
                    "definition will be completed without mixing me up too badly.",
                    "You can recover graciously from this error, if you're",
                    "careful; see exercise 27.2 in The TeXbook.",
                ]);
                if self.cur_cs == 0 {
                    self.back_input();
                }
                self.cur_tok = CS_TOKEN_FLAG + FROZEN_PROTECTION;
                self.ins_error();
                continue;
            }
            return;
        }
    }

    /// §1229 `trap_zero_glue`: makes a zero glue value point to `zero_glue`.
    pub fn trap_zero_glue(&mut self) {
        if self.width(self.cur_val) == 0
            && self.stretch(self.cur_val) == 0
            && self.shrink(self.cur_val) == 0
        {
            self.add_glue_ref(ZERO_GLUE);
            self.delete_glue_ref(self.cur_val);
            self.cur_val = ZERO_GLUE;
        }
    }

    /// §1236 `do_register_command`: `\count`…, `\advance`, `\multiply`,
    /// `\divide` with prefix `a`.
    /// Example: `\multiply\count0 by 3`; overflow -> `! Arithmetic overflow.`
    pub fn do_register_command(&mut self, a: i32) {
        let q = self.cur_cmd;
        let l;
        let p;
        let mut e = false; // does l refer to a sparse array element?
        let mut w = 0; // integer or dimen value of l
        let mut s = NULL; // glue value of l
        // §1237 Compute the register location l and its type p; but return if invalid
        'found: {
            if q != REGISTER {
                self.get_x_token();
                if self.cur_cmd >= ASSIGN_INT && self.cur_cmd <= ASSIGN_MU_GLUE {
                    l = self.cur_chr;
                    p = self.cur_cmd - ASSIGN_INT;
                    break 'found;
                }
                if self.cur_cmd != REGISTER {
                    self.print_err("You can't use `");
                    self.print_cmd_chr(self.cur_cmd, self.cur_chr);
                    self.print("' after ");
                    self.print_cmd_chr(q, 0);
                    self.help(&["I'm forgetting what you said and not changing anything."]);
                    self.error();
                    return;
                }
            }
            if self.cur_chr < MEM_BOT || self.cur_chr > LO_MEM_STAT_MAX {
                l = self.cur_chr;
                p = self.sa_type(l);
                e = true;
            } else {
                p = self.cur_chr - MEM_BOT;
                self.scan_register_num();
                if self.cur_val > 255 {
                    self.find_sa_element(p, self.cur_val, true);
                    l = self.cur_ptr;
                    e = true;
                } else {
                    l = match p {
                        INT_VAL => self.cur_val + COUNT_BASE,
                        DIMEN_VAL => self.cur_val + SCALED_BASE,
                        GLUE_VAL => self.cur_val + SKIP_BASE,
                        _ => self.cur_val + MU_SKIP_BASE,
                    }; // there are no other cases
                }
            }
        }
        // found:
        if p < GLUE_VAL {
            if e {
                w = self.sa_int(l);
            } else {
                w = self.eqtb[l].int();
            }
        } else if e {
            s = self.sa_ptr(l);
        } else {
            s = self.equiv(l);
        }
        if q == REGISTER {
            self.scan_optional_equals();
        } else if self.scan_keyword("by") {
            // optional `by'
        }
        self.arith_error = false;
        if q < MULTIPLY {
            // §1238 Compute result of register or advance, put it in cur_val
            if p < GLUE_VAL {
                if p == INT_VAL {
                    self.scan_int();
                } else {
                    self.scan_normal_dimen();
                }
                if q == ADVANCE {
                    self.cur_val = self.cur_val.wrapping_add(w);
                }
            } else {
                self.scan_glue(p);
                if q == ADVANCE {
                    // §1239 Compute the sum of two glue specs
                    let q = self.new_spec(self.cur_val);
                    let r = s;
                    self.delete_glue_ref(self.cur_val);
                    self.set_width(q, self.width(q) + self.width(r));
                    if self.stretch(q) == 0 {
                        self.set_stretch_order(q, NORMAL);
                    }
                    if self.stretch_order(q) == self.stretch_order(r) {
                        self.set_stretch(q, self.stretch(q) + self.stretch(r));
                    } else if self.stretch_order(q) < self.stretch_order(r) && self.stretch(r) != 0
                    {
                        self.set_stretch(q, self.stretch(r));
                        self.set_stretch_order(q, self.stretch_order(r));
                    }
                    if self.shrink(q) == 0 {
                        self.set_shrink_order(q, NORMAL);
                    }
                    if self.shrink_order(q) == self.shrink_order(r) {
                        self.set_shrink(q, self.shrink(q) + self.shrink(r));
                    } else if self.shrink_order(q) < self.shrink_order(r) && self.shrink(r) != 0 {
                        self.set_shrink(q, self.shrink(r));
                        self.set_shrink_order(q, self.shrink_order(r));
                    }
                    self.cur_val = q;
                }
            }
        } else {
            // §1240 Compute result of multiply or divide, put it in cur_val
            self.scan_int();
            if p < GLUE_VAL {
                if q == MULTIPLY {
                    if p == INT_VAL {
                        self.cur_val = self.mult_integers(w, self.cur_val);
                    } else {
                        self.cur_val = self.nx_plus_y(w, self.cur_val, 0);
                    }
                } else {
                    self.cur_val = self.x_over_n(w, self.cur_val);
                }
            } else {
                let r = self.new_spec(s);
                if q == MULTIPLY {
                    let v = self.nx_plus_y(self.width(s), self.cur_val, 0);
                    self.set_width(r, v);
                    let v = self.nx_plus_y(self.stretch(s), self.cur_val, 0);
                    self.set_stretch(r, v);
                    let v = self.nx_plus_y(self.shrink(s), self.cur_val, 0);
                    self.set_shrink(r, v);
                } else {
                    let v = self.x_over_n(self.width(s), self.cur_val);
                    self.set_width(r, v);
                    let v = self.x_over_n(self.stretch(s), self.cur_val);
                    self.set_stretch(r, v);
                    let v = self.x_over_n(self.shrink(s), self.cur_val);
                    self.set_shrink(r, v);
                }
                self.cur_val = r;
            }
        }
        if self.arith_error {
            self.print_err("Arithmetic overflow");
            self.help(&[
                "I can't carry out that multiplication or division,",
                "since the result is out of range.",
            ]);
            if p >= GLUE_VAL {
                self.delete_glue_ref(self.cur_val);
            }
            self.error();
            return;
        }
        if p < GLUE_VAL {
            self.sa_word_define(a, e, l, self.cur_val);
        } else {
            self.trap_zero_glue();
            self.sa_define(a, e, l, GLUE_REF, self.cur_val);
        }
    }

    /// §1243 `alter_aux`: `\spacefactor` or `\prevdepth` assignment.
    pub fn alter_aux(&mut self) {
        if self.cur_chr != self.cur_list.mode_field.abs() {
            self.report_illegal_case();
        } else {
            let c = self.cur_chr;
            self.scan_optional_equals();
            if c == VMODE {
                self.scan_normal_dimen();
                self.cur_list.aux_field.set_sc(self.cur_val); // prev_depth
            } else {
                self.scan_int();
                if self.cur_val <= 0 || self.cur_val > 32767 {
                    self.print_err("Bad space factor");
                    self.help(&["I allow only values in the range 1..32767 here."]);
                    self.int_error(self.cur_val);
                } else {
                    self.cur_list.aux_field.set_lh(self.cur_val); // space_factor
                }
            }
        }
    }

    /// §1244 `alter_prev_graf`: `\prevgraf` assignment.
    pub fn alter_prev_graf(&mut self) {
        self.nest[self.nest_ptr] = self.cur_list;
        let mut p = self.nest_ptr;
        while self.nest[p].mode_field.abs() != VMODE {
            p -= 1;
        }
        self.scan_optional_equals();
        self.scan_int();
        if self.cur_val < 0 {
            self.print_err("Bad ");
            self.print_esc("prevgraf");
            self.help(&["I allow only nonnegative values here."]);
            self.int_error(self.cur_val);
        } else {
            self.nest[p].pg_field = self.cur_val;
            self.cur_list = self.nest[self.nest_ptr];
        }
    }

    /// §1245 `alter_page_so_far`: `\pagegoal` etc. assignment.
    pub fn alter_page_so_far(&mut self) {
        let c = self.cur_chr;
        self.scan_optional_equals();
        self.scan_normal_dimen();
        self.page_so_far[c as usize] = self.cur_val;
    }

    /// §1246 `alter_integer`: `\deadcycles` or `\insertpenalties` assignment.
    pub fn alter_integer(&mut self) {
        let c = self.cur_chr;
        self.scan_optional_equals();
        self.scan_int();
        if c == 0 {
            self.dead_cycles = self.cur_val;
        } else if c == 2 {
            // §1427 Cases for alter_integer
            if self.cur_val < BATCH_MODE || self.cur_val > ERROR_STOP_MODE {
                self.print_err("Bad interaction mode");
                self.help(&[
                    "Modes are 0=batch, 1=nonstop, 2=scroll, and",
                    "3=errorstop. Proceed, and I'll ignore this case.",
                ]);
                self.int_error(self.cur_val);
            } else {
                self.cur_chr = self.cur_val;
                self.new_interaction();
            }
        } else {
            self.insert_penalties = self.cur_val;
        }
    }

    /// §1247 (etex.ch) `alter_box_dimen`: `\wd`, `\ht`, `\dp` assignment.
    /// Example: `\wd300=5pt` changes the width of box 300 if not void.
    pub fn alter_box_dimen(&mut self) {
        let c = self.cur_chr;
        // etex.ch: b is the box register itself
        self.scan_register_num();
        let b = self.fetch_box();
        self.scan_optional_equals();
        self.scan_normal_dimen();
        if b != NULL {
            self.mem[b + c].set_sc(self.cur_val);
        }
    }

    /// §1257 `new_font`: `\font\cs=name at size` (with prefix `a`).
    /// Example: `\font\x=cmr10 at 12pt`.
    pub fn new_font(&mut self, a: i32) {
        if self.job_name == 0 {
            self.open_log_file(); // avoid confusing texput with the font name
        }
        self.get_r_token();
        let u = self.cur_cs;
        let t;
        if u >= HASH_BASE {
            t = self.text(u);
        } else if u >= SINGLE_BASE {
            if u == NULL_CS {
                t = self.s("FONT");
            } else {
                t = u - SINGLE_BASE;
            }
        } else {
            let old_setting = self.selector;
            self.selector = NEW_STRING;
            self.print("FONT");
            self.print(u - ACTIVE_BASE);
            self.selector = old_setting;
            self.str_room(1);
            t = self.make_string();
        }
        self.define(a, u, SET_FONT, NULL_FONT);
        self.scan_optional_equals();
        self.scan_file_name();
        // §1258 Scan the font size specification
        self.name_in_progress = true; // this keeps cur_name from being changed
        let mut s: i32;
        if self.scan_keyword("at") {
            // §1259 Put the (positive) `at' size into s
            self.scan_normal_dimen();
            s = self.cur_val;
            if s <= 0 || s >= 0o1000000000 {
                self.print_err("Improper `at' size (");
                self.print_scaled(s);
                self.print("pt), replaced by 10pt");
                self.help(&[
                    "I can only handle fonts at positive sizes that are",
                    "less than 2048pt, so I've changed what you said to 10pt.",
                ]);
                self.error();
                s = 10 * UNITY;
            }
        } else if self.scan_keyword("scaled") {
            self.scan_int();
            s = -self.cur_val;
            if self.cur_val <= 0 || self.cur_val > 32768 {
                self.print_err("Illegal magnification has been changed to 1000");
                self.help(&["The magnification ratio must be between 1 and 32768."]);
                self.int_error(self.cur_val);
                s = -1000;
            }
        } else {
            s = -1000;
        }
        self.name_in_progress = false;
        // §1260 If this font has already been loaded, set f to the internal font
        // number and goto common_ending
        let mut f;
        'common_ending: {
            let flushable_string = self.str_ptr - 1;
            f = FONT_BASE + 1;
            while f <= self.font_ptr {
                if self.str_eq_str(self.font_name[f], self.cur_name)
                    && self.str_eq_str(self.font_area[f], self.cur_area)
                {
                    if self.cur_name == flushable_string {
                        self.flush_string();
                        self.cur_name = self.font_name[f];
                    }
                    if s > 0 {
                        if s == self.font_size[f] {
                            break 'common_ending;
                        }
                    } else if self.font_size[f] == self.xn_over_d(self.font_dsize[f], -s, 1000) {
                        break 'common_ending;
                    }
                }
                f += 1;
            }
            f = self.read_font_info(u, self.cur_name, self.cur_area, s);
        }
        // common_ending:
        self.define(a, u, SET_FONT, f); // etex.ch: traced by \tracingassigns
        self.eqtb[FONT_ID_BASE + f] = self.eqtb[u];
        self.set_font_id_text(f, t);
    }

    /// §1265 `new_interaction`: `\batchmode` … `\errorstopmode`.
    pub fn new_interaction(&mut self) {
        self.print_ln();
        self.interaction = self.cur_chr;
        // §75 Initialize the print selector based on interaction
        if self.interaction == BATCH_MODE {
            self.selector = NO_PRINT;
        } else {
            self.selector = TERM_ONLY;
        }
        if self.log_opened {
            self.selector += 2;
        }
    }

    /// §1270 `do_assignments`: performs assignments until a non-assignment
    /// command appears.
    pub fn do_assignments(&mut self) {
        loop {
            self.get_next_nonblank_nonrelax_noncall();
            if self.cur_cmd <= MAX_NON_PREFIXED_COMMAND {
                return;
            }
            self.set_box_allowed = false;
            self.prefixed_command();
            self.set_box_allowed = true;
        }
    }

    /// §1275 `open_or_close_in`: `\openin` / `\closein`.
    /// Example: `\openin3=data` opens `data.tex` for `\read3`.
    pub fn open_or_close_in(&mut self) {
        let c = self.cur_chr;
        self.scan_four_bit_int();
        let n = self.cur_val;
        if self.read_open[n as usize] != CLOSED {
            self.fs.a_close(&mut self.read_file[n]);
            self.read_open[n as usize] = CLOSED;
        }
        if c != 0 {
            self.scan_optional_equals();
            self.scan_file_name();
            if self.cur_ext == self.s("") {
                self.cur_ext = self.s(".tex");
            }
            self.pack_cur_name();
            let path = self.name_of_file_path();
            if self.fs.a_open_in(&mut self.read_file[n], &path) {
                self.read_open[n as usize] = JUST_OPEN;
            }
        }
    }

    /// §1279 `issue_message`: `\message` and `\errmessage`.
    /// Example: `\message{hi}` prints `hi` on the terminal and log.
    pub fn issue_message(&mut self) {
        let c = self.cur_chr;
        let t = self.scan_toks(false, true);
        self.set_link(GARBAGE, t);
        let old_setting = self.selector;
        self.selector = NEW_STRING;
        self.token_show(self.def_ref);
        self.selector = old_setting;
        self.flush_list(self.def_ref);
        self.str_room(1);
        let s = self.make_string();
        if c == 0 {
            // §1280 Print string s on the terminal
            if self.term_offset + self.length(s) > MAX_PRINT_LINE - 2 {
                self.print_ln();
            } else if self.term_offset > 0 || self.file_offset > 0 {
                self.print_char(b' ' as i32);
            }
            self.slow_print(s);
            self.update_terminal();
        } else {
            // §1283 Print string s as an error message
            self.print_err("");
            self.slow_print(s);
            if self.err_help() != NULL {
                self.use_err_help = true;
            } else if self.long_help_seen {
                self.help(&["(That was another \\errmessage.)"]);
            } else {
                if self.interaction < ERROR_STOP_MODE {
                    self.long_help_seen = true;
                }
                self.help(&[
                    "This error message was generated by an \\errmessage",
                    "command, so I can't give any explicit help.",
                    "Pretend that you're Hercule Poirot: Examine all clues,",
                    "and deduce the truth by order and method.",
                ]);
            }
            self.error();
            self.use_err_help = false;
        }
        self.flush_string();
    }

    /// §1284 `give_err_help`: shows the `\errhelp` tokens.
    pub fn give_err_help(&mut self) {
        self.token_show(self.err_help());
    }

    /// §1288 `shift_case`: `\uppercase` / `\lowercase`.
    /// Example: `\uppercase{ab}` -> `AB`.
    pub fn shift_case(&mut self) {
        let b = self.cur_chr;
        let _ = self.scan_toks(false, false);
        let mut p = self.link(self.def_ref);
        while p != NULL {
            // §1289 Change the case of the token in p, if a change is appropriate
            let t = self.info(p);
            if t < CS_TOKEN_FLAG + SINGLE_BASE {
                let c = t % 256;
                if self.equiv(b + c) != 0 {
                    self.set_info(p, t - c + self.equiv(b + c));
                }
            }
            p = self.link(p);
        }
        self.back_list(self.link(self.def_ref));
        self.free_avail(self.def_ref); // omit reference count
    }

    /// §1293 `show_whatever`: `\show`, `\showbox`, `\showthe`, `\showlists`
    /// (etex.ch: also `\showgroups`, `\showifs`).
    /// Example: `\showthe\count0` -> `> 0.`
    pub fn show_whatever(&mut self) {
        'common_ending: {
            match self.cur_chr {
                SHOW_LISTS_CODE => {
                    self.begin_diagnostic();
                    self.show_activities();
                }
                // §1408 Cases for show_whatever (etex.ch)
                SHOW_GROUPS => {
                    self.begin_diagnostic();
                    self.show_save_groups();
                }
                // §1422 Cases for show_whatever (etex.ch)
                SHOW_IFS => {
                    self.begin_diagnostic();
                    self.print_nl("");
                    self.print_ln();
                    if self.cond_ptr == NULL {
                        self.print_nl("### ");
                        self.print("no active conditionals");
                    } else {
                        let mut p = self.cond_ptr;
                        let mut n = 0; // level of \if...\fi nesting
                        loop {
                            n += 1;
                            p = self.link(p);
                            if p == NULL {
                                break;
                            }
                        }
                        p = self.cond_ptr;
                        let mut t = self.cur_if; // type of conditional being shown
                        let mut l = self.if_line; // line where that conditional began
                        let mut m = self.if_limit; // upper bound on fi_or_else codes
                        loop {
                            self.print_nl("### level ");
                            self.print_int(n);
                            self.print(": ");
                            self.print_cmd_chr(IF_TEST, t);
                            if m == FI_CODE {
                                self.print_esc("else");
                            }
                            self.print_if_line(l);
                            n -= 1;
                            t = self.subtype(p);
                            l = self.if_line_field(p);
                            m = self.type_(p);
                            p = self.link(p);
                            if p == NULL {
                                break;
                            }
                        }
                    }
                }
                SHOW_BOX_CODE => {
                    // §1296 (etex.ch) Show the current contents of a box
                    self.scan_register_num();
                    let p = self.fetch_box();
                    self.begin_diagnostic();
                    self.print_nl("> \\box");
                    self.print_int(self.cur_val);
                    self.print_char(b'=' as i32);
                    if p == NULL {
                        self.print("void");
                    } else {
                        self.show_box(p);
                    }
                }
                SHOW_CODE => {
                    // §1294 Show the current meaning of a token, then goto common_ending
                    self.get_token();
                    self.print_nl("> ");
                    if self.cur_cs != 0 {
                        self.sprint_cs(self.cur_cs);
                        self.print_char(b'=' as i32);
                    }
                    self.print_meaning();
                    break 'common_ending;
                }
                _ => {
                    // §1297 Show the current value of some parameter or register,
                    // then goto common_ending
                    let _p = self.the_toks();
                    self.print_nl("> ");
                    self.token_show(TEMP_HEAD);
                    self.flush_list(self.link(TEMP_HEAD));
                    break 'common_ending;
                }
            }
            // §1298 Complete a potentially long \show command
            self.end_diagnostic(true);
            self.print_err("OK");
            if self.selector == TERM_AND_LOG && self.tracing_online() <= 0 {
                self.selector = TERM_ONLY;
                self.print(" (see the transcript file)");
                self.selector = TERM_AND_LOG;
            }
        }
        // common_ending:
        if self.interaction < ERROR_STOP_MODE {
            self.help(&[]);
            self.error_count -= 1;
        } else if self.tracing_online() > 0 {
            self.help(&[
                "This isn't an error message; I'm just \\showing something.",
                "Type `I\\show...' to show more (e.g., \\show\\cs,",
                "\\showthe\\count10, \\showbox255, \\showlists).",
            ]);
        } else {
            self.help(&[
                "This isn't an error message; I'm just \\showing something.",
                "Type `I\\show...' to show more (e.g., \\show\\cs,",
                "\\showthe\\count10, \\showbox255, \\showlists).",
                "And type `I\\tracingonline=1\\show...' to show boxes and",
                "lists on your terminal as well as in the transcript file.",
            ]);
        }
        self.error();
    }

    /// §1214 `define(#)`: `geq_define` if `global`, else `eq_define`.
    #[inline]
    pub fn define(&mut self, a: i32, p: i32, t: i32, e: i32) {
        if a >= 4 {
            self.geq_define(p, t, e);
        } else {
            self.eq_define(p, t, e);
        }
    }

    /// §1214 `word_define(#)`: `geq_word_define` if `global`, else `eq_word_define`.
    #[inline]
    pub fn word_define(&mut self, a: i32, p: i32, w: i32) {
        if a >= 4 {
            self.geq_word_define(p, w);
        } else {
            self.eq_word_define(p, w);
        }
    }
}
