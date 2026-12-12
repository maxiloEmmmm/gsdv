//! [28] Conditional processing (tex.web §487–§510).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §487 (etex.ch) `unless_code=32`: amount added for `\unless` prefix
pub const UNLESS_CODE: i32 = 32;
/// §487 `if_case_code`: `.{ifcase}'
pub const IF_CASE_CODE: i32 = 16;
/// §487 `if_cat_code`: `.{ifcat}'
pub const IF_CAT_CODE: i32 = 1;
/// §487 `if_char_code`: `.{if}'
pub const IF_CHAR_CODE: i32 = 0;
/// §487 `if_dim_code`: `.{ifdim}'
pub const IF_DIM_CODE: i32 = 3;
/// §487 `if_eof_code`: `.{ifeof}'
pub const IF_EOF_CODE: i32 = 13;
/// §487 `if_false_code`: `.{iffalse}'
pub const IF_FALSE_CODE: i32 = 15;
/// §487 `if_hbox_code`: `.{ifhbox}'
pub const IF_HBOX_CODE: i32 = 10;
/// §487 `if_hmode_code`: `.{ifhmode}'
pub const IF_HMODE_CODE: i32 = 6;
/// §487 `if_inner_code`: `.{ifinner}'
pub const IF_INNER_CODE: i32 = 8;
/// §487 `if_int_code`: `.{ifnum}'
pub const IF_INT_CODE: i32 = 2;
/// §487 `if_mmode_code`: `.{ifmmode}'
pub const IF_MMODE_CODE: i32 = 7;
/// §487 `if_odd_code`: `.{ifodd}'
pub const IF_ODD_CODE: i32 = 4;
/// §487 `if_true_code`: `.{iftrue}'
pub const IF_TRUE_CODE: i32 = 14;
/// §487 `if_vbox_code`: `.{ifvbox}'
pub const IF_VBOX_CODE: i32 = 11;
/// §487 `if_vmode_code`: `.{ifvmode}'
pub const IF_VMODE_CODE: i32 = 5;
/// §487 `if_void_code`: `.{ifvoid}'
pub const IF_VOID_CODE: i32 = 9;
/// §487 `ifx_code`: `.{ifx}'
pub const IFX_CODE: i32 = 12;
/// §489 `else_code`: code for .{else}
pub const ELSE_CODE: i32 = 3;
/// §489 `fi_code`: code for .{fi}
pub const FI_CODE: i32 = 2;
/// §489 `if_code`: code for .{if...} being evaluated
pub const IF_CODE: i32 = 1;
/// §489 `if_node_size`: number of words in stack entry for conditionals
pub const IF_NODE_SIZE: i32 = 2;
/// §489 `or_code`: code for .{or}
pub const OR_CODE: i32 = 4;

impl Globals {
    /// §494 `pass_text`: skips text until an `\or`, `\else` or `\fi` at
    /// this nesting level (the `\fi` etc. is left in `cur_chr`).
    /// Example: `\iffalse a\if b\fi c\else` stops at `\else`.
    pub fn pass_text(&mut self) {
        let save_scanner_status = self.scanner_status;
        self.scanner_status = SKIPPING;
        let mut l = 0;
        self.skip_line = self.line;
        loop {
            self.get_next();
            if self.cur_cmd == FI_OR_ELSE {
                if l == 0 {
                    break;
                }
                if self.cur_chr == FI_CODE {
                    l -= 1;
                }
            } else if self.cur_cmd == IF_TEST {
                l += 1;
            }
        }
        self.scanner_status = save_scanner_status;
        if self.tracing_ifs() > 0 {
            self.show_cur_cmd_chr(); // etex.ch
        }
    }

    /// §497 `change_if_limit`: sets the `if_limit` of conditional `p` to `l`.
    /// Example: a true `\ifnum` waits for `else_code`.
    pub fn change_if_limit(&mut self, l: i32, p: i32) {
        if p == self.cond_ptr {
            self.if_limit = l; // that's the easy case
        } else {
            let mut q = self.cond_ptr;
            loop {
                if q == NULL {
                    self.confusion("if");
                }
                if self.link(q) == p {
                    self.set_type(q, l);
                    return;
                }
                q = self.link(q);
            }
        }
    }

    /// §498 `conditional`: begins a conditional (`\if…`), evaluates it and
    /// skips the false branch.
    /// Example: `\ifnum1<2 a\else b\fi` -> `a`.
    pub fn conditional(&mut self) {
        if self.tracing_ifs() > 0 && self.tracing_commands() <= 1 {
            self.show_cur_cmd_chr(); // etex.ch
        }
        // §495 Push the condition stack
        let p = self.get_node(IF_NODE_SIZE);
        self.set_link(p, self.cond_ptr);
        self.set_type(p, self.if_limit);
        self.set_subtype(p, self.cur_if);
        self.set_if_line_field(p, self.if_line);
        self.cond_ptr = p;
        self.cur_if = self.cur_chr;
        self.if_limit = IF_CODE;
        self.if_line = self.line;
        let save_cond_ptr = self.cond_ptr;
        let is_unless = self.cur_chr >= UNLESS_CODE; // etex.ch: was this if preceded by \unless?
        let this_if = self.cur_chr % UNLESS_CODE;
        // §501 Either process \ifcase or set b to the value of a boolean condition
        let mut b: bool;
        'common_ending: {
            match this_if {
                IF_CHAR_CODE | IF_CAT_CODE => {
                    // §506 Test if two characters match
                    let (m, n);
                    self.get_x_token_or_active_char();
                    if self.cur_cmd > ACTIVE_CHAR || self.cur_chr > 255 {
                        // not a character
                        m = RELAX;
                        n = 256;
                    } else {
                        m = self.cur_cmd;
                        n = self.cur_chr;
                    }
                    self.get_x_token_or_active_char();
                    if self.cur_cmd > ACTIVE_CHAR || self.cur_chr > 255 {
                        self.cur_cmd = RELAX;
                        self.cur_chr = 256;
                    }
                    if this_if == IF_CHAR_CODE {
                        b = n == self.cur_chr;
                    } else {
                        b = m == self.cur_cmd;
                    }
                }
                IF_INT_CODE | IF_DIM_CODE => {
                    // §503 Test relation between integers or dimensions
                    if this_if == IF_INT_CODE {
                        self.scan_int();
                    } else {
                        self.scan_normal_dimen();
                    }
                    let n = self.cur_val;
                    // §406 Get the next non-blank non-call token
                    loop {
                        self.get_x_token();
                        if self.cur_cmd != SPACER {
                            break;
                        }
                    }
                    let r;
                    if self.cur_tok >= OTHER_TOKEN + b'<' as i32
                        && self.cur_tok <= OTHER_TOKEN + b'>' as i32
                    {
                        r = self.cur_tok - OTHER_TOKEN;
                    } else {
                        self.print_err("Missing = inserted for ");
                        self.print_cmd_chr(IF_TEST, this_if);
                        self.help(&["I was expecting to see `<', `=', or `>'. Didn't."]);
                        self.back_error();
                        r = b'=' as i32;
                    }
                    if this_if == IF_INT_CODE {
                        self.scan_int();
                    } else {
                        self.scan_normal_dimen();
                    }
                    b = match r as u8 {
                        b'<' => n < self.cur_val,
                        b'=' => n == self.cur_val,
                        _ => n > self.cur_val,
                    };
                }
                IF_ODD_CODE => {
                    // §504 Test if an integer is odd
                    self.scan_int();
                    b = odd(self.cur_val);
                }
                IF_VMODE_CODE => b = self.cur_list.mode_field.abs() == VMODE,
                IF_HMODE_CODE => b = self.cur_list.mode_field.abs() == HMODE,
                IF_MMODE_CODE => b = self.cur_list.mode_field.abs() == MMODE,
                IF_INNER_CODE => b = self.cur_list.mode_field < 0,
                IF_VOID_CODE | IF_HBOX_CODE | IF_VBOX_CODE => {
                    // §505 (etex.ch) Test box register status
                    self.scan_register_num();
                    let p = self.fetch_box();
                    b = if this_if == IF_VOID_CODE {
                        p == NULL
                    } else if p == NULL {
                        false
                    } else if this_if == IF_HBOX_CODE {
                        self.type_(p) == HLIST_NODE
                    } else {
                        self.type_(p) == VLIST_NODE
                    };
                }
                IFX_CODE => {
                    // §507 Test if two tokens match
                    let save_scanner_status = self.scanner_status;
                    self.scanner_status = NORMAL;
                    self.get_next();
                    let n = self.cur_cs;
                    let p = self.cur_cmd;
                    let q = self.cur_chr;
                    self.get_next();
                    if self.cur_cmd != p {
                        b = false;
                    } else if self.cur_cmd < CALL {
                        b = self.cur_chr == q;
                    } else {
                        // §508 Test if two macro texts match
                        let mut p = self.link(self.cur_chr);
                        let mut q = self.link(self.equiv(n)); // omit reference counts
                        if p == q {
                            b = true;
                        } else {
                            while p != NULL && q != NULL {
                                if self.info(p) != self.info(q) {
                                    p = NULL;
                                } else {
                                    p = self.link(p);
                                    q = self.link(q);
                                }
                            }
                            b = p == NULL && q == NULL;
                        }
                    }
                    self.scanner_status = save_scanner_status;
                }
                IF_EOF_CODE => {
                    self.scan_four_bit_int();
                    b = self.read_open[self.cur_val as usize] == CLOSED;
                }
                IF_TRUE_CODE => b = true,
                IF_FALSE_CODE => b = false,
                // Cases for conditional: §1501
                IF_DEF_CODE => {
                    let save_scanner_status = self.scanner_status;
                    self.scanner_status = NORMAL;
                    self.get_next();
                    b = self.cur_cmd != UNDEFINED_CS;
                    self.scanner_status = save_scanner_status;
                }
                // §1502
                IF_CS_CODE => {
                    let n = self.get_avail();
                    let mut p = n; // head of the list of characters
                    loop {
                        self.get_x_token();
                        if self.cur_cs == 0 {
                            p = self.store_new_token(p, self.cur_tok);
                        }
                        if self.cur_cs != 0 {
                            break;
                        }
                    }
                    if self.cur_cmd != END_CS_NAME {
                        // §373 Complain about missing \endcsname
                        self.print_err("Missing ");
                        self.print_esc("endcsname");
                        self.print(" inserted");
                        self.help(&[
                            "The control sequence marked <to be read again> should",
                            "not appear between \\csname and \\endcsname.",
                        ]);
                        self.back_error();
                    }
                    // §1503 Look up the characters of list n in the hash table,
                    // and set cur_cs
                    let mut m = self.first;
                    p = self.link(n);
                    while p != NULL {
                        if m >= self.max_buf_stack {
                            self.max_buf_stack = m + 1;
                            if self.max_buf_stack == BUF_SIZE {
                                self.overflow("buffer size", BUF_SIZE);
                            }
                        }
                        self.buffer[m] = self.info(p) % 0o400;
                        m += 1;
                        p = self.link(p);
                    }
                    if m > self.first + 1 {
                        self.cur_cs = self.id_lookup(self.first, m - self.first); // no_new_control_sequence is true
                    } else if m == self.first {
                        self.cur_cs = NULL_CS; // the list is empty
                    } else {
                        self.cur_cs = SINGLE_BASE + self.buffer[self.first]; // the list has length one
                    }
                    self.flush_list(n);
                    b = self.eq_type(self.cur_cs) != UNDEFINED_CS;
                }
                // §1504
                IF_FONT_CHAR_CODE => {
                    self.scan_font_ident();
                    let n = self.cur_val;
                    self.scan_char_num();
                    if self.font_bc[n] <= self.cur_val && self.font_ec[n] >= self.cur_val {
                        b = char_exists(self.char_info(n, qi(self.cur_val)));
                    } else {
                        b = false;
                    }
                }
                _ => {
                    // if_case_code: §509 Select the appropriate case and return or
                    // goto common_ending
                    self.scan_int();
                    let mut n = self.cur_val; // n is the number of cases to pass
                    if self.tracing_commands() > 1 {
                        self.begin_diagnostic();
                        self.print("{case ");
                        self.print_int(n);
                        self.print_char(b'}' as i32);
                        self.end_diagnostic(false);
                    }
                    while n != 0 {
                        self.pass_text();
                        if self.cond_ptr == save_cond_ptr {
                            if self.cur_chr == OR_CODE {
                                n -= 1;
                            } else {
                                break 'common_ending;
                            }
                        } else if self.cur_chr == FI_CODE {
                            self.pop_condition_stack();
                        }
                    }
                    self.change_if_limit(OR_CODE, save_cond_ptr);
                    return; // wait for \or, \else, or \fi
                }
            } // there are no other cases
            if is_unless {
                b = !b; // etex.ch
            }
            if self.tracing_commands() > 1 {
                // §502 Display the value of b
                self.begin_diagnostic();
                if b {
                    self.print("{true}");
                } else {
                    self.print("{false}");
                }
                self.end_diagnostic(false);
            }
            if b {
                self.change_if_limit(ELSE_CODE, save_cond_ptr);
                return; // wait for \else or \fi
            }
            // §500 Skip to \else or \fi, then goto common_ending
            loop {
                self.pass_text();
                if self.cond_ptr == save_cond_ptr {
                    if self.cur_chr != OR_CODE {
                        break 'common_ending;
                    }
                    self.print_err("Extra ");
                    self.print_esc("or");
                    self.help(&["I'm ignoring this; it doesn't match any \\if."]);
                    self.error();
                } else if self.cur_chr == FI_CODE {
                    self.pop_condition_stack();
                }
            }
        }
        // common_ending:
        if self.cur_chr == FI_CODE {
            self.pop_condition_stack();
        } else {
            self.if_limit = FI_CODE; // wait for \fi
        }
    }

    /// §496 Pop the condition stack.
    pub fn pop_condition_stack(&mut self) {
        if self.if_stack[self.in_open] == self.cond_ptr {
            self.if_warning(); // etex.ch: conditionals possibly not properly nested with files
        }
        let p = self.cond_ptr;
        self.if_line = self.if_line_field(p);
        self.cur_if = self.subtype(p);
        self.if_limit = self.type_(p);
        self.cond_ptr = self.link(p);
        self.free_node(p, IF_NODE_SIZE);
    }

    /// §506 `get_x_token_or_active_char`.
    fn get_x_token_or_active_char(&mut self) {
        self.get_x_token();
        if self.cur_cmd == RELAX && self.cur_chr == NO_EXPAND_FLAG {
            self.cur_cmd = ACTIVE_CHAR;
            self.cur_chr = self.cur_tok - CS_TOKEN_FLAG - ACTIVE_BASE;
        }
    }
}

impl Globals {
    crate::mem_field!(
        /// §489 `if_line_field(#)==mem[#+1].int`: line where a conditional began.
        if_line_field, set_if_line_field, int, set_int, 1
    );
}
