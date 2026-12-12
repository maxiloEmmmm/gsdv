//! [26] Basic scanning subroutines (tex.web §402–§463).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §410 `dimen_val`: dimension values
pub const DIMEN_VAL: i32 = 1;
/// §410 `glue_val`: glue specifications
pub const GLUE_VAL: i32 = 2;
/// §410 `ident_val`: font identifier
pub const IDENT_VAL: i32 = 4;
/// §410 `int_val`: integer values
pub const INT_VAL: i32 = 0;
/// §410 `mu_val`: math glue specifications
pub const MU_VAL: i32 = 3;
/// §410 `tok_val`: token lists
pub const TOK_VAL: i32 = 5;
/// §416 `badness_code`: code for .{badness}
pub const BADNESS_CODE: i32 = INPUT_LINE_NO_CODE + 1;
/// §416 (etex.ch) `last_node_type_code=glue_val+1`: code for `\lastnodetype`
pub const LAST_NODE_TYPE_CODE: i32 = GLUE_VAL + 1;
/// §416 (etex.ch) `eTeX_int=badness_code+1`: first of e-TeX codes for
/// integers. pdftex.web §442 puts pdfTeX's `last_item` codes in between:
/// `eTeX_int=pdftex_last_item_codes+1`.
pub const ETEX_INT: i32 = PDFTEX_LAST_ITEM_CODES + 1;
/// §416 (etex.ch) `eTeX_dim=eTeX_int+8`: first of e-TeX codes for dimensions
pub const ETEX_DIM: i32 = ETEX_INT + 8;
/// §416 (etex.ch) `eTeX_glue=eTeX_dim+9`: first of e-TeX codes for glue
pub const ETEX_GLUE: i32 = ETEX_DIM + 9;
/// §416 (etex.ch) `eTeX_mu=eTeX_glue+1`: first of e-TeX codes for muglue
pub const ETEX_MU: i32 = ETEX_GLUE + 1;
/// §416 (etex.ch) `eTeX_expr=eTeX_mu+1`: first of e-TeX codes for
/// expressions
pub const ETEX_EXPR: i32 = ETEX_MU + 1;
/// §416 `input_line_no_code`: code for .{inputlineno}
pub const INPUT_LINE_NO_CODE: i32 = GLUE_VAL + 2;
/// §421 `max_dimen`: 2^{30}-1
pub const MAX_DIMEN: i32 = 0o7777777777;
/// §438 `alpha_token`: reverse apostrophe, precedes alpha constants
pub const ALPHA_TOKEN: i32 = OTHER_TOKEN + (b'`' as i32);
/// §438 `continental_point_token`: decimal point, Eurostyle
pub const CONTINENTAL_POINT_TOKEN: i32 = OTHER_TOKEN + (b',' as i32);
/// §438 `hex_token`: double quote, indicates a hex constant
pub const HEX_TOKEN: i32 = OTHER_TOKEN + b'"' as i32;
/// §438 `octal_token`: apostrophe, indicates an octal constant
pub const OCTAL_TOKEN: i32 = OTHER_TOKEN + (b'\'' as i32);
/// §438 `point_token`: decimal point
pub const POINT_TOKEN: i32 = OTHER_TOKEN + (b'.' as i32);
/// §445 `A_token`: the smallest special hex digit
pub const A_TOKEN: i32 = LETTER_TOKEN + (b'A' as i32);
/// §445 `infinity`: the largest positive value that TeX knows
pub const INFINITY: i32 = 0o17777777777;
/// §445 `other_A_token`: special hex digit of type `other_char`
pub const OTHER_A_TOKEN: i32 = OTHER_TOKEN + (b'A' as i32);
/// §445 `zero_token`: zero, the smallest digit
pub const ZERO_TOKEN: i32 = OTHER_TOKEN + (b'0' as i32);
/// §463 `default_rule`: 0.4thinspace pt
pub const DEFAULT_RULE: i32 = 26214;

impl Globals {
    /// §403 `scan_left_brace`: reads a mandatory `left_brace`.
    /// Example: `\hbox x` -> `! Missing { inserted.`
    pub fn scan_left_brace(&mut self) {
        self.get_next_nonblank_nonrelax_noncall();
        if self.cur_cmd != LEFT_BRACE {
            self.print_err("Missing { inserted");
            self.help(&[
                "A left brace was mandatory here, so I've put one in.",
                "You might want to delete and/or insert some corrections",
                "so that I will find a matching right brace soon.",
                "(If you're confused by all this, try typing `I}' now.)",
            ]);
            self.back_error();
            self.cur_tok = LEFT_BRACE_TOKEN + b'{' as i32;
            self.cur_cmd = LEFT_BRACE;
            self.cur_chr = b'{' as i32;
            self.align_state += 1;
        }
    }

    /// §405 `scan_optional_equals`: looks for an optional `=` sign.
    /// Example: `\count0 = 5` and `\count0 5` both work.
    pub fn scan_optional_equals(&mut self) {
        self.get_next_nonblank_noncall();
        if self.cur_tok != OTHER_TOKEN + b'=' as i32 {
            self.back_input();
        }
    }

    /// §407 `scan_keyword`: looks for the given string (case-insensitive
    /// in its letters), backing up if it is not present.
    /// Example: input `PT` -> `scan_keyword("pt") = true`.
    pub fn scan_keyword(&mut self, s: impl Into<PStr>) -> bool {
        let chars: Vec<i32> = match s.into() {
            PStr::Lit(t) => t.bytes().map(|b| b as i32).collect(),
            PStr::Num(s) if s < 256 => vec![s],
            PStr::Num(s) => (self.str_start[s]..self.str_start[s + 1])
                .map(|k| self.str_pool[k] as i32)
                .collect(),
        };
        let mut p = BACKUP_HEAD;
        self.set_link(p, NULL);
        let mut k = 0;
        while k < chars.len() {
            self.get_x_token(); // recursion is possible here
            let c = chars[k];
            if self.cur_cs == 0
                && (self.cur_chr == c || self.cur_chr == c - b'a' as i32 + b'A' as i32)
            {
                p = self.store_new_token(p, self.cur_tok);
                k += 1;
            } else if self.cur_cmd != SPACER || p != BACKUP_HEAD {
                self.back_input();
                if p != BACKUP_HEAD {
                    self.back_list(self.link(BACKUP_HEAD));
                }
                return false;
            }
        }
        self.flush_list(self.link(BACKUP_HEAD));
        true
    }

    /// §408 `mu_error`: mu and non-mu units were mixed.
    pub fn mu_error(&mut self) {
        self.print_err("Incompatible glue units");
        self.help(&["I'm going to assume that 1mu=1pt when they're mixed."]);
        self.error();
    }

    /// §413 `scan_something_internal`: fetches an internal quantity of at
    /// most `level`, negated if `negative`.
    /// Example: `\count0` -> `cur_val=count(0)`, `int_val`.
    pub fn scan_something_internal(&mut self, level: i32, negative: bool) {
        let mut m = self.cur_chr;
        match self.cur_cmd {
            DEF_CODE => {
                // §414 Fetch a character code from some table
                self.scan_char_num();
                if m == MATH_CODE_BASE {
                    self.scanned_result(ho(self.math_code(self.cur_val)), INT_VAL);
                } else if m < MATH_CODE_BASE {
                    self.scanned_result(self.equiv(m + self.cur_val), INT_VAL);
                } else {
                    self.scanned_result(self.eqtb[m + self.cur_val].int(), INT_VAL);
                }
            }
            TOKS_REGISTER | ASSIGN_TOKS | DEF_FAMILY | SET_FONT | DEF_FONT => {
                // §415 Fetch a token list or font identifier, provided that level=tok_val
                if level != TOK_VAL {
                    self.print_err("Missing number, treated as zero");
                    self.help(&[
                        "A number should have been here; I inserted `0'.",
                        "(If you can't figure out why I needed to see a number,",
                        "look up `weird error' in the index to The TeXbook.)",
                    ]);
                    self.back_error();
                    self.scanned_result(0, DIMEN_VAL);
                } else if self.cur_cmd <= ASSIGN_TOKS {
                    if self.cur_cmd < ASSIGN_TOKS {
                        // cur_cmd=toks_register
                        if m == MEM_BOT {
                            self.scan_register_num();
                            if self.cur_val < 256 {
                                self.cur_val = self.equiv(TOKS_BASE + self.cur_val);
                            } else {
                                self.find_sa_element(TOK_VAL, self.cur_val, false);
                                if self.cur_ptr == NULL {
                                    self.cur_val = NULL;
                                } else {
                                    self.cur_val = self.sa_ptr(self.cur_ptr);
                                }
                            }
                        } else {
                            self.cur_val = self.sa_ptr(m);
                        }
                    } else {
                        self.cur_val = self.equiv(m);
                    }
                    self.cur_val_level = TOK_VAL;
                } else {
                    self.back_input();
                    self.scan_font_ident();
                    self.scanned_result(FONT_ID_BASE + self.cur_val, IDENT_VAL);
                }
            }
            ASSIGN_INT => self.scanned_result(self.eqtb[m].int(), INT_VAL),
            ASSIGN_DIMEN => self.scanned_result(self.eqtb[m].sc(), DIMEN_VAL),
            ASSIGN_GLUE => self.scanned_result(self.equiv(m), GLUE_VAL),
            ASSIGN_MU_GLUE => self.scanned_result(self.equiv(m), MU_VAL),
            SET_AUX => {
                // §418 Fetch the space_factor or the prev_depth
                if self.cur_list.mode_field.abs() != m {
                    self.print_err("Improper ");
                    self.print_cmd_chr(SET_AUX, m);
                    self.help(&[
                        "You can refer to \\spacefactor only in horizontal mode;",
                        "you can refer to \\prevdepth only in vertical mode; and",
                        "neither of these is meaningful inside \\write. So",
                        "I'm forgetting what you said and using zero instead.",
                    ]);
                    self.error();
                    if level != TOK_VAL {
                        self.scanned_result(0, DIMEN_VAL);
                    } else {
                        self.scanned_result(0, INT_VAL);
                    }
                } else if m == VMODE {
                    self.scanned_result(self.cur_list.aux_field.sc(), DIMEN_VAL); // prev_depth
                } else {
                    self.scanned_result(self.cur_list.aux_field.lh(), INT_VAL); // space_factor
                }
            }
            SET_PREV_GRAF => {
                // §422 Fetch the prev_graf
                if self.cur_list.mode_field == 0 {
                    self.scanned_result(0, INT_VAL); // prev_graf=0 within \write
                } else {
                    self.nest[self.nest_ptr] = self.cur_list;
                    let mut p = self.nest_ptr;
                    while self.nest[p].mode_field.abs() != VMODE {
                        p -= 1;
                    }
                    self.scanned_result(self.nest[p].pg_field, INT_VAL);
                }
            }
            SET_PAGE_INT => {
                // §419 Fetch the dead_cycles or the insert_penalties
                if m == 0 {
                    self.cur_val = self.dead_cycles;
                } else if m == 2 {
                    // §1425 Cases for `Fetch the dead_cycles or the insert_penalties'
                    self.cur_val = self.interaction;
                } else {
                    self.cur_val = self.insert_penalties;
                }
                self.cur_val_level = INT_VAL;
            }
            SET_PAGE_DIMEN => {
                // §421 Fetch something on the page_so_far
                if self.page_contents == EMPTY && !self.output_active {
                    if m == 0 {
                        self.cur_val = MAX_DIMEN;
                    } else {
                        self.cur_val = 0;
                    }
                } else {
                    self.cur_val = self.page_so_far[m as usize];
                }
                self.cur_val_level = DIMEN_VAL;
            }
            SET_SHAPE => {
                // §423 Fetch the par_shape size
                if m > PAR_SHAPE_LOC {
                    // §1601 Fetch a penalties array element
                    self.scan_int();
                    if self.equiv(m) == NULL || self.cur_val < 0 {
                        self.cur_val = 0;
                    } else {
                        if self.cur_val > self.penalty(self.equiv(m)) {
                            self.cur_val = self.penalty(self.equiv(m));
                        }
                        self.cur_val = self.penalty(self.equiv(m) + self.cur_val);
                    }
                } else if self.par_shape_ptr() == NULL {
                    self.cur_val = 0;
                } else {
                    self.cur_val = self.info(self.par_shape_ptr());
                }
                self.cur_val_level = INT_VAL;
            }
            SET_BOX_DIMEN => {
                // §420 Fetch a box dimension
                self.scan_register_num();
                let q = self.fetch_box();
                if q == NULL {
                    self.cur_val = 0;
                } else {
                    self.cur_val = self.mem[q + m].sc();
                }
                self.cur_val_level = DIMEN_VAL;
            }
            CHAR_GIVEN | MATH_GIVEN => self.scanned_result(self.cur_chr, INT_VAL),
            ASSIGN_FONT_DIMEN => {
                // §425 Fetch a font dimension
                self.find_font_dimen(false);
                self.font_info[self.fmem_ptr].set_sc(0);
                self.scanned_result(self.font_info[self.cur_val].sc(), DIMEN_VAL);
            }
            ASSIGN_FONT_INT => {
                // §426 Fetch a font integer
                self.scan_font_ident();
                if m == 0 {
                    self.scanned_result(self.hyphen_char[self.cur_val], INT_VAL);
                } else {
                    self.scanned_result(self.skew_char[self.cur_val], INT_VAL);
                }
            }
            REGISTER => {
                // §427 Fetch a register
                if m < MEM_BOT || m > LO_MEM_STAT_MAX {
                    // a sparse array element (from \countdef etc.)
                    self.cur_val_level = self.sa_type(m);
                    if self.cur_val_level < GLUE_VAL {
                        self.cur_val = self.sa_int(m);
                    } else {
                        self.cur_val = self.sa_ptr(m);
                    }
                } else {
                    self.scan_register_num();
                    self.cur_val_level = m - MEM_BOT;
                    if self.cur_val > 255 {
                        self.find_sa_element(self.cur_val_level, self.cur_val, false);
                        if self.cur_ptr == NULL {
                            if self.cur_val_level < GLUE_VAL {
                                self.cur_val = 0;
                            } else {
                                self.cur_val = ZERO_GLUE;
                            }
                        } else if self.cur_val_level < GLUE_VAL {
                            self.cur_val = self.sa_int(self.cur_ptr);
                        } else {
                            self.cur_val = self.sa_ptr(self.cur_ptr);
                        }
                    } else {
                        match self.cur_val_level {
                            INT_VAL => self.cur_val = self.count(self.cur_val),
                            DIMEN_VAL => self.cur_val = self.dimen(self.cur_val),
                            GLUE_VAL => self.cur_val = self.skip(self.cur_val),
                            _ => self.cur_val = self.mu_skip(self.cur_val),
                        } // there are no other cases
                    }
                }
            }
            LAST_ITEM => {
                // §424 Fetch an item in the current node, if appropriate
                if m >= INPUT_LINE_NO_CODE {
                    if m >= ETEX_GLUE {
                        // §1515 Process an expression and return
                        if m < ETEX_MU {
                            match m {
                                // §1542 Cases for fetching a glue value
                                MU_TO_GLUE_CODE => self.scan_mu_glue(),
                                _ => {} // there are no other cases
                            }
                            self.cur_val_level = GLUE_VAL;
                        } else if m < ETEX_EXPR {
                            match m {
                                // §1543 Cases for fetching a mu value
                                GLUE_TO_MU_CODE => self.scan_normal_glue(),
                                _ => {} // there are no other cases
                            }
                            self.cur_val_level = MU_VAL;
                        } else {
                            self.cur_val_level = m - ETEX_EXPR + INT_VAL;
                            self.scan_expr();
                        }
                        while self.cur_val_level > level {
                            if self.cur_val_level == GLUE_VAL {
                                m = self.cur_val;
                                self.cur_val = self.width(m);
                                self.delete_glue_ref(m);
                            } else if self.cur_val_level == MU_VAL {
                                self.mu_error();
                            }
                            self.cur_val_level -= 1;
                        }
                        if negative {
                            if self.cur_val_level >= GLUE_VAL {
                                m = self.cur_val;
                                self.cur_val = self.new_spec(m);
                                self.delete_glue_ref(m);
                                // §431 Negate all three glue components of cur_val
                                self.set_width(self.cur_val, -self.width(self.cur_val));
                                self.set_stretch(self.cur_val, -self.stretch(self.cur_val));
                                self.set_shrink(self.cur_val, -self.shrink(self.cur_val));
                            } else {
                                self.cur_val = self.cur_val.wrapping_neg();
                            }
                        }
                        return;
                    } else if m >= ETEX_DIM {
                        match m {
                            // §1402 Cases for fetching a dimension value
                            FONT_CHAR_WD_CODE | FONT_CHAR_HT_CODE | FONT_CHAR_DP_CODE
                            | FONT_CHAR_IC_CODE => {
                                self.scan_font_ident();
                                let q = self.cur_val;
                                self.scan_char_num();
                                if self.font_bc[q] <= self.cur_val
                                    && self.font_ec[q] >= self.cur_val
                                {
                                    let i = self.char_info(q, qi(self.cur_val));
                                    match m {
                                        FONT_CHAR_WD_CODE => self.cur_val = self.char_width(q, i),
                                        FONT_CHAR_HT_CODE => {
                                            self.cur_val = self.char_height(q, height_depth(i))
                                        }
                                        FONT_CHAR_DP_CODE => {
                                            self.cur_val = self.char_depth(q, height_depth(i))
                                        }
                                        _ => self.cur_val = self.char_italic(q, i),
                                    } // there are no other cases
                                } else {
                                    self.cur_val = 0;
                                }
                            }
                            // §1405
                            PAR_SHAPE_LENGTH_CODE
                            | PAR_SHAPE_INDENT_CODE
                            | PAR_SHAPE_DIMEN_CODE => {
                                let mut q = self.cur_chr - PAR_SHAPE_LENGTH_CODE;
                                self.scan_int();
                                if self.par_shape_ptr() == NULL || self.cur_val <= 0 {
                                    self.cur_val = 0;
                                } else {
                                    if q == 2 {
                                        q = self.cur_val % 2;
                                        self.cur_val = (self.cur_val + q) / 2;
                                    }
                                    if self.cur_val > self.info(self.par_shape_ptr()) {
                                        self.cur_val = self.info(self.par_shape_ptr());
                                    }
                                    self.cur_val =
                                        self.mem[self.par_shape_ptr() + 2 * self.cur_val - q].sc();
                                }
                                self.cur_val_level = DIMEN_VAL;
                            }
                            // §1539
                            GLUE_STRETCH_CODE | GLUE_SHRINK_CODE => {
                                self.scan_normal_glue();
                                let q = self.cur_val;
                                if m == GLUE_STRETCH_CODE {
                                    self.cur_val = self.stretch(q);
                                } else {
                                    self.cur_val = self.shrink(q);
                                }
                                self.delete_glue_ref(q);
                            }
                            _ => {} // there are no other cases
                        }
                        self.cur_val_level = DIMEN_VAL;
                    } else {
                        match m {
                            INPUT_LINE_NO_CODE => self.cur_val = self.line,
                            BADNESS_CODE => self.cur_val = self.last_badness,
                            // pdftex.web §450
                            ELAPSED_TIME_CODE => self.cur_val = self.get_microinterval(),
                            // pdftex.web §450: `shellenabledp` is false in
                            // rtex (`\write18` is never executed)
                            PDF_SHELL_ESCAPE_CODE => self.cur_val = 0,
                            // §1382 Cases for fetching an integer value
                            ETEX_VERSION_CODE => self.cur_val = ETEX_VERSION,
                            // §1396
                            CURRENT_GROUP_LEVEL_CODE => self.cur_val = self.cur_level - LEVEL_ONE,
                            CURRENT_GROUP_TYPE_CODE => self.cur_val = self.cur_group,
                            // §1399
                            CURRENT_IF_LEVEL_CODE => {
                                let mut q = self.cond_ptr;
                                self.cur_val = 0;
                                while q != NULL {
                                    self.cur_val += 1;
                                    q = self.link(q);
                                }
                            }
                            CURRENT_IF_TYPE_CODE => {
                                if self.cond_ptr == NULL {
                                    self.cur_val = 0;
                                } else if self.cur_if < UNLESS_CODE {
                                    self.cur_val = self.cur_if + 1;
                                } else {
                                    self.cur_val = -(self.cur_if - UNLESS_CODE + 1);
                                }
                            }
                            CURRENT_IF_BRANCH_CODE => {
                                if self.if_limit == OR_CODE || self.if_limit == ELSE_CODE {
                                    self.cur_val = 1;
                                } else if self.if_limit == FI_CODE {
                                    self.cur_val = -1;
                                } else {
                                    self.cur_val = 0;
                                }
                            }
                            // §1538
                            GLUE_STRETCH_ORDER_CODE | GLUE_SHRINK_ORDER_CODE => {
                                self.scan_normal_glue();
                                let q = self.cur_val;
                                if m == GLUE_STRETCH_ORDER_CODE {
                                    self.cur_val = self.stretch_order(q);
                                } else {
                                    self.cur_val = self.shrink_order(q);
                                }
                                self.delete_glue_ref(q);
                            }
                            _ => {} // there are no other cases
                        }
                        self.cur_val_level = INT_VAL;
                    }
                } else {
                    if self.cur_chr == GLUE_VAL {
                        self.cur_val = ZERO_GLUE;
                    } else {
                        self.cur_val = 0;
                    }
                    // etex.ch §424 find_effective_tail: tx is the last
                    // non-\endM node of the current list
                    let tx = self.find_effective_tail();
                    if self.cur_chr == LAST_NODE_TYPE_CODE {
                        self.cur_val_level = INT_VAL;
                        if tx == self.cur_list.head_field || self.cur_list.mode_field == 0 {
                            self.cur_val = -1;
                        }
                    } else {
                        self.cur_val_level = self.cur_chr;
                    }
                    if !self.is_char_node(tx) && self.cur_list.mode_field != 0 {
                        match self.cur_chr {
                            INT_VAL => {
                                if self.type_(tx) == PENALTY_NODE {
                                    self.cur_val = self.penalty(tx);
                                }
                            }
                            DIMEN_VAL => {
                                if self.type_(tx) == KERN_NODE {
                                    self.cur_val = self.width(tx);
                                }
                            }
                            GLUE_VAL => {
                                if self.type_(tx) == GLUE_NODE {
                                    self.cur_val = self.glue_ptr(tx);
                                    if self.subtype(tx) == MU_GLUE {
                                        self.cur_val_level = MU_VAL;
                                    }
                                }
                            }
                            LAST_NODE_TYPE_CODE => {
                                if self.type_(tx) <= UNSET_NODE {
                                    self.cur_val = self.type_(tx) + 1;
                                } else {
                                    self.cur_val = UNSET_NODE + 2;
                                }
                            }
                            _ => {} // there are no other cases
                        }
                    } else if self.cur_list.mode_field == VMODE && tx == self.cur_list.head_field {
                        match self.cur_chr {
                            INT_VAL => self.cur_val = self.last_penalty,
                            DIMEN_VAL => self.cur_val = self.last_kern,
                            GLUE_VAL => {
                                if self.last_glue != MAX_HALFWORD {
                                    self.cur_val = self.last_glue;
                                }
                            }
                            LAST_NODE_TYPE_CODE => self.cur_val = self.last_node_type,
                            _ => {} // there are no other cases
                        }
                    }
                }
            }
            _ => {
                // §428 Complain that \the can't do this; give zero result
                self.print_err("You can't use `");
                self.print_cmd_chr(self.cur_cmd, self.cur_chr);
                self.print("' after ");
                self.print_esc("the");
                self.help(&["I'm forgetting what you said and using zero instead."]);
                self.error();
                if level != TOK_VAL {
                    self.scanned_result(0, DIMEN_VAL);
                } else {
                    self.scanned_result(0, INT_VAL);
                }
            }
        }
        while self.cur_val_level > level {
            // §429 Convert cur_val to a lower level
            if self.cur_val_level == GLUE_VAL {
                self.cur_val = self.width(self.cur_val);
            } else if self.cur_val_level == MU_VAL {
                self.mu_error();
            }
            self.cur_val_level -= 1;
        }
        // §430 Fix the reference count, if any, and negate cur_val if negative
        if negative {
            if self.cur_val_level >= GLUE_VAL {
                self.cur_val = self.new_spec(self.cur_val);
                // §431 Negate all three glue components of cur_val
                self.set_width(self.cur_val, -self.width(self.cur_val));
                self.set_stretch(self.cur_val, -self.stretch(self.cur_val));
                self.set_shrink(self.cur_val, -self.shrink(self.cur_val));
            } else {
                self.cur_val = self.cur_val.wrapping_neg();
            }
        } else if self.cur_val_level >= GLUE_VAL && self.cur_val_level <= MU_VAL {
            self.add_glue_ref(self.cur_val);
        }
    }

    /// §424 (etex.ch) `find_effective_tail_eTeX`: the last non-`\endM`
    /// node of the current list (`tx`); equals `tail` unless TeX--XeT has
    /// appended an `\endM` math node.
    /// Example: list `… kern, \endM` -> the kern node.
    pub fn find_effective_tail(&self) -> i32 {
        let mut tx = self.cur_list.tail_field;
        if !self.is_char_node(tx) && self.type_(tx) == MATH_NODE && self.subtype(tx) == END_M_CODE {
            let mut r = self.cur_list.head_field;
            let mut q;
            loop {
                q = r;
                r = self.link(q);
                if r == tx {
                    break;
                }
            }
            tx = q;
        }
        tx
    }

    /// §1546 `scan_register_num`: scans a register number, at most 255 in
    /// compatibility mode and 32767 in extended mode (`max_reg_num`).
    /// Example: compatibility mode `\count256` -> `! Bad register code`.
    pub fn scan_register_num(&mut self) {
        self.scan_int();
        if self.cur_val < 0 || self.cur_val > self.max_reg_num {
            self.print_err("Bad register code");
            self.help(&[self.max_reg_help_line, "I changed this one to zero."]);
            self.int_error(self.cur_val);
            self.cur_val = 0;
        }
    }

    /// §433 `scan_eight_bit_int`: a register number `0..255`.
    pub fn scan_eight_bit_int(&mut self) {
        self.scan_int();
        if self.cur_val < 0 || self.cur_val > 255 {
            self.print_err("Bad register code");
            self.help(&[
                "A register number must be between 0 and 255.",
                "I changed this one to zero.",
            ]);
            self.int_error(self.cur_val);
            self.cur_val = 0;
        }
    }

    /// §434 `scan_char_num`: a character code `0..255`.
    pub fn scan_char_num(&mut self) {
        self.scan_int();
        if self.cur_val < 0 || self.cur_val > 255 {
            self.print_err("Bad character code");
            self.help(&[
                "A character number must be between 0 and 255.",
                "I changed this one to zero.",
            ]);
            self.int_error(self.cur_val);
            self.cur_val = 0;
        }
    }

    /// §435 `scan_four_bit_int`: a number `0..15`.
    pub fn scan_four_bit_int(&mut self) {
        self.scan_int();
        if self.cur_val < 0 || self.cur_val > 15 {
            self.print_err("Bad number");
            self.help(&[
                "Since I expected to read a number between 0 and 15,",
                "I changed this one to zero.",
            ]);
            self.int_error(self.cur_val);
            self.cur_val = 0;
        }
    }

    /// §436 `scan_fifteen_bit_int`: a mathchar `0..32767`.
    pub fn scan_fifteen_bit_int(&mut self) {
        self.scan_int();
        if self.cur_val < 0 || self.cur_val > 0o77777 {
            self.print_err("Bad mathchar");
            self.help(&[
                "A mathchar number must be between 0 and 32767.",
                "I changed this one to zero.",
            ]);
            self.int_error(self.cur_val);
            self.cur_val = 0;
        }
    }

    /// §437 `scan_twenty_seven_bit_int`: a delimiter code `0..2^27-1`.
    pub fn scan_twenty_seven_bit_int(&mut self) {
        self.scan_int();
        if self.cur_val < 0 || self.cur_val > 0o777777777 {
            self.print_err("Bad delimiter code");
            self.help(&[
                "A numeric delimiter code must be between 0 and 2^{27}-1.",
                "I changed this one to zero.",
            ]);
            self.int_error(self.cur_val);
            self.cur_val = 0;
        }
    }

    /// §440 `scan_int`: sets `cur_val` to an integer.
    /// Example: `"7FF ` -> `2047`, `` `A `` -> `65`, `'17` -> `15`.
    pub fn scan_int(&mut self) {
        self.radix = 0;
        let mut ok_so_far = true;
        let negative = self.get_next_nonblank_nonsign();
        if self.cur_tok == ALPHA_TOKEN {
            // §442 Scan an alphabetic character code into cur_val
            self.get_token(); // suppress macro expansion
            if self.cur_tok < CS_TOKEN_FLAG {
                self.cur_val = self.cur_chr;
                if self.cur_cmd <= RIGHT_BRACE {
                    if self.cur_cmd == RIGHT_BRACE {
                        self.align_state += 1;
                    } else {
                        self.align_state -= 1;
                    }
                }
            } else if self.cur_tok < CS_TOKEN_FLAG + SINGLE_BASE {
                self.cur_val = self.cur_tok - CS_TOKEN_FLAG - ACTIVE_BASE;
            } else {
                self.cur_val = self.cur_tok - CS_TOKEN_FLAG - SINGLE_BASE;
            }
            if self.cur_val > 255 {
                self.print_err("Improper alphabetic constant");
                self.help(&[
                    "A one-character control sequence belongs after a ` mark.",
                    "So I'm essentially inserting \\0 here.",
                ]);
                self.cur_val = b'0' as i32;
                self.back_error();
            } else {
                self.scan_optional_space();
            }
        } else if self.cur_cmd >= MIN_INTERNAL && self.cur_cmd <= MAX_INTERNAL {
            self.scan_something_internal(INT_VAL, false);
        } else {
            // §444 Scan a numeric constant
            self.radix = 10;
            let mut m = 214748364;
            if self.cur_tok == OCTAL_TOKEN {
                self.radix = 8;
                m = 0o2000000000;
                self.get_x_token();
            } else if self.cur_tok == HEX_TOKEN {
                self.radix = 16;
                m = 0o1000000000;
                self.get_x_token();
            }
            let mut vacuous = true;
            self.cur_val = 0;
            // §445 Accumulate the constant until cur_tok is not a suitable digit
            loop {
                let d;
                if self.cur_tok < ZERO_TOKEN + self.radix
                    && self.cur_tok >= ZERO_TOKEN
                    && self.cur_tok <= ZERO_TOKEN + 9
                {
                    d = self.cur_tok - ZERO_TOKEN;
                } else if self.radix == 16 {
                    if self.cur_tok <= A_TOKEN + 5 && self.cur_tok >= A_TOKEN {
                        d = self.cur_tok - A_TOKEN + 10;
                    } else if self.cur_tok <= OTHER_A_TOKEN + 5 && self.cur_tok >= OTHER_A_TOKEN {
                        d = self.cur_tok - OTHER_A_TOKEN + 10;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
                vacuous = false;
                if self.cur_val >= m && (self.cur_val > m || d > 7 || self.radix != 10) {
                    if ok_so_far {
                        self.print_err("Number too big");
                        self.help(&[
                            "I can only go up to 2147483647='17777777777=\"7FFFFFFF,",
                            "so I'm using that number instead of yours.",
                        ]);
                        self.error();
                        self.cur_val = INFINITY;
                        ok_so_far = false;
                    }
                } else {
                    self.cur_val = self.cur_val * self.radix + d;
                }
                self.get_x_token();
            }
            // done:
            if vacuous {
                // §446 Express astonishment that no number was here
                self.print_err("Missing number, treated as zero");
                self.help(&[
                    "A number should have been here; I inserted `0'.",
                    "(If you can't figure out why I needed to see a number,",
                    "look up `weird error' in the index to The TeXbook.)",
                ]);
                self.back_error();
            } else if self.cur_cmd != SPACER {
                self.back_input();
            }
        }
        if negative {
            self.cur_val = self.cur_val.wrapping_neg();
        }
    }

    /// §448 `scan_dimen`: sets `cur_val` to a dimension; `mu` for math
    /// units, `inf` to allow `fil` units, `shortcut` if `cur_val` already
    /// holds the integer part.
    /// Example: `3.5pt` -> `229376`; `1in` -> `4736286`.
    pub fn scan_dimen(&mut self, mu: bool, inf: bool, shortcut: bool) {
        let mut f: i32 = 0;
        self.arith_error = false;
        self.cur_order = NORMAL;
        let mut negative = false;
        'attach_sign: {
            if !shortcut {
                negative = self.get_next_nonblank_nonsign();
                if self.cur_cmd >= MIN_INTERNAL && self.cur_cmd <= MAX_INTERNAL {
                    // §449 Fetch an internal dimension and goto attach_sign, or
                    // fetch an internal integer
                    if mu {
                        self.scan_something_internal(MU_VAL, false);
                        self.coerce_glue();
                        if self.cur_val_level == MU_VAL {
                            break 'attach_sign;
                        }
                        if self.cur_val_level != INT_VAL {
                            self.mu_error();
                        }
                    } else {
                        self.scan_something_internal(DIMEN_VAL, false);
                        if self.cur_val_level == DIMEN_VAL {
                            break 'attach_sign;
                        }
                    }
                } else {
                    self.back_input();
                    if self.cur_tok == CONTINENTAL_POINT_TOKEN {
                        self.cur_tok = POINT_TOKEN;
                    }
                    if self.cur_tok != POINT_TOKEN {
                        self.scan_int();
                    } else {
                        self.radix = 10;
                        self.cur_val = 0;
                    }
                    if self.cur_tok == CONTINENTAL_POINT_TOKEN {
                        self.cur_tok = POINT_TOKEN;
                    }
                    if self.radix == 10 && self.cur_tok == POINT_TOKEN {
                        // §452 Scan decimal fraction
                        let mut k: i32 = 0;
                        let mut p = NULL;
                        self.get_token(); // point_token is being re-scanned
                        loop {
                            self.get_x_token();
                            if self.cur_tok > ZERO_TOKEN + 9 || self.cur_tok < ZERO_TOKEN {
                                break;
                            }
                            if k < 17 {
                                // digits for k>=17 cannot affect the result
                                let q = self.get_avail();
                                self.set_link(q, p);
                                self.set_info(q, self.cur_tok - ZERO_TOKEN);
                                p = q;
                                k += 1;
                            }
                        }
                        // done1:
                        let mut kk = k;
                        while kk >= 1 {
                            self.dig[kk as usize - 1] = self.info(p);
                            let q = p;
                            p = self.link(p);
                            self.free_avail(q);
                            kk -= 1;
                        }
                        f = self.round_decimals(k);
                        if self.cur_cmd != SPACER {
                            self.back_input();
                        }
                    }
                }
            }
            if self.cur_val < 0 {
                // in this case f=0
                negative = !negative;
                self.cur_val = self.cur_val.wrapping_neg();
            }
            // §453 Scan units and set cur_val to x*(cur_val+f/2^16), where there
            // are x sp per unit; goto attach_sign if the units are internal
            'done: {
                'attach_fraction: {
                    if inf {
                        // §454 Scan for fil units; goto attach_fraction if found
                        if self.scan_keyword("fil") {
                            self.cur_order = FIL;
                            while self.scan_keyword("l") {
                                if self.cur_order == FILLL {
                                    self.print_err("Illegal unit of measure (");
                                    self.print("replaced by filll)");
                                    self.help(&["I dddon't go any higher than filll."]);
                                    self.error();
                                } else {
                                    self.cur_order += 1;
                                }
                            }
                            break 'attach_fraction;
                        }
                    }
                    // §455 Scan for units that are internal dimensions; goto
                    // attach_sign with cur_val set if found
                    let save_cur_val = self.cur_val;
                    self.get_next_nonblank_noncall();
                    let v;
                    'not_found: {
                        'found: {
                            if self.cur_cmd < MIN_INTERNAL || self.cur_cmd > MAX_INTERNAL {
                                self.back_input();
                            } else {
                                if mu {
                                    self.scan_something_internal(MU_VAL, false);
                                    self.coerce_glue();
                                    if self.cur_val_level != MU_VAL {
                                        self.mu_error();
                                    }
                                } else {
                                    self.scan_something_internal(DIMEN_VAL, false);
                                }
                                v = self.cur_val;
                                break 'found;
                            }
                            if mu {
                                break 'not_found;
                            }
                            if self.scan_keyword("em") {
                                v = self.quad(self.cur_font()); // §558 The em width for cur_font
                                self.get_x_token(); // §443 Scan an optional space
                                if self.cur_cmd != SPACER {
                                    self.back_input();
                                }
                            } else if self.scan_keyword("ex") {
                                v = self.x_height(self.cur_font()); // §559 The x-height for cur_font
                                self.get_x_token(); // §443 Scan an optional space
                                if self.cur_cmd != SPACER {
                                    self.back_input();
                                }
                            } else {
                                break 'not_found;
                            }
                        }
                        // found:
                        let x = self.xn_over_d(v, f, 0o200000);
                        self.cur_val = self.nx_plus_y(save_cur_val, v, x);
                        break 'attach_sign;
                    }
                    // not_found:
                    if mu {
                        // §456 Scan for mu units and goto attach_fraction
                        if !self.scan_keyword("mu") {
                            self.print_err("Illegal unit of measure (");
                            self.print("mu inserted)");
                            self.help(&[
                                "The unit of measurement in math glue must be mu.",
                                "To recover gracefully from this error, it's best to",
                                "delete the erroneous units; e.g., type `2' to delete",
                                "two letters. (See Chapter 27 of The TeXbook.)",
                            ]);
                            self.error();
                        }
                        break 'attach_fraction;
                    }
                    if self.scan_keyword("true") {
                        // §457 Adjust for the magnification ratio
                        self.prepare_mag();
                        if self.mag() != 1000 {
                            self.cur_val = self.xn_over_d(self.cur_val, 1000, self.mag());
                            f = (1000 * f + 0o200000 * self.remainder) / self.mag();
                            self.cur_val += f / 0o200000;
                            f %= 0o200000;
                        }
                    }
                    if self.scan_keyword("pt") {
                        break 'attach_fraction; // the easy case
                    }
                    // §458 Scan for all other units and adjust cur_val and f
                    // accordingly; goto done in the case of scaled points
                    let (num, denom);
                    'done2: {
                        if self.scan_keyword("in") {
                            (num, denom) = (7227, 100);
                        } else if self.scan_keyword("pc") {
                            (num, denom) = (12, 1);
                        } else if self.scan_keyword("cm") {
                            (num, denom) = (7227, 254);
                        } else if self.scan_keyword("mm") {
                            (num, denom) = (7227, 2540);
                        } else if self.scan_keyword("bp") {
                            (num, denom) = (7227, 7200);
                        } else if self.scan_keyword("dd") {
                            (num, denom) = (1238, 1157);
                        } else if self.scan_keyword("cc") {
                            (num, denom) = (14856, 1157);
                        } else if self.scan_keyword("sp") {
                            break 'done;
                        } else {
                            // §459 Complain about unknown unit and goto done2
                            self.print_err("Illegal unit of measure (");
                            self.print("pt inserted)");
                            self.help(&[
                                "Dimensions can be in units of em, ex, in, pt, pc,",
                                "cm, mm, dd, cc, bp, or sp; but yours is a new one!",
                                "I'll assume that you meant to say pt, for printer's points.",
                                "To recover gracefully from this error, it's best to",
                                "delete the erroneous units; e.g., type `2' to delete",
                                "two letters. (See Chapter 27 of The TeXbook.)",
                            ]);
                            self.error();
                            break 'done2;
                        }
                        self.cur_val = self.xn_over_d(self.cur_val, num, denom);
                        f = (num * f + 0o200000 * self.remainder) / denom;
                        self.cur_val += f / 0o200000;
                        f %= 0o200000;
                    }
                    // done2:
                }
                // attach_fraction:
                if self.cur_val >= 0o40000 {
                    self.arith_error = true;
                } else {
                    self.cur_val = self.cur_val * UNITY + f;
                }
            }
            // done:
            self.scan_optional_space();
        }
        // attach_sign:
        if self.arith_error || self.cur_val.abs() >= 0o10000000000 {
            // §460 Report that this dimension is out of range
            self.print_err("Dimension too large");
            self.help(&[
                "I can't work with sizes bigger than about 19 feet.",
                "Continue and I'll use the largest value I can.",
            ]);
            self.error();
            self.cur_val = MAX_DIMEN;
            self.arith_error = false;
        }
        if negative {
            self.cur_val = self.cur_val.wrapping_neg();
        }
    }

    /// §461 `scan_glue`: sets `cur_val` to a glue spec pointer of `level`
    /// (`glue_val` or `mu_val`).
    /// Example: `3pt plus 1fil minus 2pt`.
    pub fn scan_glue(&mut self, level: i32) {
        let mu = level == MU_VAL;
        let negative = self.get_next_nonblank_nonsign();
        if self.cur_cmd >= MIN_INTERNAL && self.cur_cmd <= MAX_INTERNAL {
            self.scan_something_internal(level, negative);
            if self.cur_val_level >= GLUE_VAL {
                if self.cur_val_level != level {
                    self.mu_error();
                }
                return;
            }
            if self.cur_val_level == INT_VAL {
                self.scan_dimen(mu, false, true);
            } else if level == MU_VAL {
                self.mu_error();
            }
        } else {
            self.back_input();
            self.scan_dimen(mu, false, false);
            if negative {
                self.cur_val = self.cur_val.wrapping_neg();
            }
        }
        // §462 Create a new glue specification whose width is cur_val; scan for
        // its stretch and shrink components
        let q = self.new_spec(ZERO_GLUE);
        self.set_width(q, self.cur_val);
        if self.scan_keyword("plus") {
            self.scan_dimen(mu, true, false);
            self.set_stretch(q, self.cur_val);
            self.set_stretch_order(q, self.cur_order);
        }
        if self.scan_keyword("minus") {
            self.scan_dimen(mu, true, false);
            self.set_shrink(q, self.cur_val);
            self.set_shrink_order(q, self.cur_order);
        }
        self.cur_val = q;
    }

    /// §463 `scan_rule_spec`: returns a rule node with the scanned
    /// `width`/`height`/`depth` keywords.
    /// Example: `\vrule width 2pt` -> width 2pt, running height/depth.
    pub fn scan_rule_spec(&mut self) -> i32 {
        let q = self.new_rule(); // width, depth, and height all equal null_flag now
        if self.cur_cmd == VRULE {
            self.set_width(q, DEFAULT_RULE);
        } else {
            self.set_height(q, DEFAULT_RULE);
            self.set_depth(q, 0);
        }
        loop {
            // reswitch:
            if self.scan_keyword("width") {
                self.scan_normal_dimen();
                self.set_width(q, self.cur_val);
                continue;
            }
            if self.scan_keyword("height") {
                self.scan_normal_dimen();
                self.set_height(q, self.cur_val);
                continue;
            }
            if self.scan_keyword("depth") {
                self.scan_normal_dimen();
                self.set_depth(q, self.cur_val);
                continue;
            }
            break;
        }
        q
    }

    /// §404 Get the next non-blank non-relax non-call token.
    #[inline]
    pub fn get_next_nonblank_nonrelax_noncall(&mut self) {
        loop {
            self.get_x_token();
            if self.cur_cmd != SPACER && self.cur_cmd != RELAX {
                break;
            }
        }
    }

    /// §406 Get the next non-blank non-call token.
    #[inline]
    pub fn get_next_nonblank_noncall(&mut self) {
        loop {
            self.get_x_token();
            if self.cur_cmd != SPACER {
                break;
            }
        }
    }

    /// §443 Scan an optional space.
    #[inline]
    pub fn scan_optional_space(&mut self) {
        self.get_x_token();
        if self.cur_cmd != SPACER {
            self.back_input();
        }
    }

    /// §413 `scanned_result(v)(l)`: `cur_val:=v; cur_val_level:=l`.
    #[inline]
    fn scanned_result(&mut self, v: i32, l: i32) {
        self.cur_val = v;
        self.cur_val_level = l;
    }

    /// §441 Get the next non-blank non-sign token; returns `negative`.
    fn get_next_nonblank_nonsign(&mut self) -> bool {
        let mut negative = false;
        loop {
            self.get_next_nonblank_noncall();
            if self.cur_tok == OTHER_TOKEN + b'-' as i32 {
                negative = !negative;
                self.cur_tok = OTHER_TOKEN + b'+' as i32;
            }
            if self.cur_tok != OTHER_TOKEN + b'+' as i32 {
                break;
            }
        }
        negative
    }

    /// §448 `scan_normal_dimen==scan_dimen(false,false,false)`.
    #[inline]
    pub fn scan_normal_dimen(&mut self) {
        self.scan_dimen(false, false, false);
    }

    /// §451 Coerce glue to a dimension.
    #[inline]
    fn coerce_glue(&mut self) {
        if self.cur_val_level >= GLUE_VAL {
            let v = self.width(self.cur_val);
            self.delete_glue_ref(self.cur_val);
            self.cur_val = v;
        }
    }
}
