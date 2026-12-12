//! [25] Expanding the next token (tex.web §366–§401).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §382 `bot_mark_code`: the mark in effect at the current page break
pub const BOT_MARK_CODE: i32 = 2;
/// §382 `first_mark_code`: the first mark between `top_mark` and `bot_mark`
pub const FIRST_MARK_CODE: i32 = 1;
/// §382 `split_bot_mark_code`: the last mark found by .{vsplit}
pub const SPLIT_BOT_MARK_CODE: i32 = 4;
/// §382 `split_first_mark_code`: the first mark found by .{vsplit}
pub const SPLIT_FIRST_MARK_CODE: i32 = 3;
/// §382 `top_mark_code`: the mark in effect at the previous page break
pub const TOP_MARK_CODE: i32 = 0;
/// §382 (etex.ch) `marks_code==5`: add this for `\topmarks` etc.
pub const MARKS_CODE: i32 = 5;

impl Globals {
    /// §366 `expand`: expands the current (expandable) command `cur_cmd`,
    /// preserving `cur_val`, `cur_val_level`, `radix`, `cur_order` and
    /// `link(backup_head)` across the expansion.
    /// Example: `\expandafter\a\b` expands `\b` before `\a`.
    pub fn expand(&mut self) {
        let cv_backup = self.cur_val;
        let cvl_backup = self.cur_val_level;
        let radix_backup = self.radix;
        let co_backup = self.cur_order;
        let backup_backup = self.link(BACKUP_HEAD);
        // etex.ch: `reswitch`, the target of \unless
        'reswitch: loop {
            if self.cur_cmd < CALL {
                // §367 Expand a nonmacro
                if self.tracing_commands() > 1 {
                    self.show_cur_cmd_chr();
                }
                match self.cur_cmd {
                    TOP_BOT_MARK => {
                        // §386 (etex.ch) Insert the appropriate mark text into
                        // the scanner
                        let t = self.cur_chr % MARKS_CODE;
                        if self.cur_chr >= MARKS_CODE {
                            self.scan_register_num();
                        } else {
                            self.cur_val = 0;
                        }
                        if self.cur_val == 0 {
                            self.cur_ptr = self.cur_mark[t as usize];
                        } else {
                            // §1559 Compute the mark pointer for mark type t
                            // and class cur_val
                            self.find_sa_element(MARK_VAL, self.cur_val, false);
                            if self.cur_ptr != NULL {
                                self.cur_ptr = if t % 2 == 1 {
                                    self.link(self.cur_ptr + (t / 2) + 1)
                                } else {
                                    self.info(self.cur_ptr + (t / 2) + 1)
                                };
                            }
                        }
                        if self.cur_ptr != NULL {
                            self.begin_token_list(self.cur_ptr, MARK_TEXT);
                        }
                    }
                    EXPAND_AFTER if self.cur_chr != 0 => {
                        // §1500 Negate a boolean conditional and goto reswitch
                        self.get_token();
                        if self.cur_cmd == IF_TEST && self.cur_chr != IF_CASE_CODE {
                            self.cur_chr += UNLESS_CODE;
                            continue 'reswitch;
                        }
                        self.print_err("You can't use `");
                        self.print_esc("unless");
                        self.print("' before `");
                        self.print_cmd_chr(self.cur_cmd, self.cur_chr);
                        self.print_char(b'\'' as i32);
                        self.help(&["Continue, and I'll forget that it ever happened."]);
                        self.back_error();
                    }
                    EXPAND_AFTER => {
                        // §368 Expand the token after the next token
                        self.get_token();
                        let t = self.cur_tok;
                        self.get_token();
                        if self.cur_cmd > MAX_COMMAND {
                            self.expand();
                        } else {
                            self.back_input();
                        }
                        self.cur_tok = t;
                        self.back_input();
                    }
                    NO_EXPAND => {
                        // §369 Suppress expansion of the next token
                        let save_scanner_status = self.scanner_status;
                        self.scanner_status = NORMAL;
                        self.get_token();
                        self.scanner_status = save_scanner_status;
                        let t = self.cur_tok;
                        self.back_input(); // now start and loc point to the backed-up token t
                        if t >= CS_TOKEN_FLAG {
                            let p = self.get_avail();
                            self.set_info(p, CS_TOKEN_FLAG + FROZEN_DONT_EXPAND);
                            self.set_link(p, self.cur_input.loc_field);
                            self.cur_input.start_field = p;
                            self.cur_input.loc_field = p;
                        }
                    }
                    CS_NAME => {
                        // §372 Manufacture a control sequence name
                        let r = self.get_avail();
                        let mut p = r; // head of the list of characters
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
                        // §374 Look up the characters of list r in the hash table,
                        // and set cur_cs
                        let mut j = self.first;
                        p = self.link(r);
                        while p != NULL {
                            if j >= self.max_buf_stack {
                                self.max_buf_stack = j + 1;
                                if self.max_buf_stack == BUF_SIZE {
                                    self.overflow("buffer size", BUF_SIZE);
                                }
                            }
                            self.buffer[j] = self.info(p) % 0o400;
                            j += 1;
                            p = self.link(p);
                        }
                        if j > self.first + 1 {
                            self.no_new_control_sequence = false;
                            self.cur_cs = self.id_lookup(self.first, j - self.first);
                            self.no_new_control_sequence = true;
                        } else if j == self.first {
                            self.cur_cs = NULL_CS; // the list is empty
                        } else {
                            self.cur_cs = SINGLE_BASE + self.buffer[self.first]; // the list has length one
                        }
                        self.flush_list(r);
                        if self.eq_type(self.cur_cs) == UNDEFINED_CS {
                            self.eq_define(self.cur_cs, RELAX, 256); // N.B.: The save_stack might change
                        } // the control sequence will now match `\relax'
                        self.cur_tok = self.cur_cs + CS_TOKEN_FLAG;
                        self.back_input();
                    }
                    CONVERT => self.conv_toks(), // this procedure is discussed in Part 27 below
                    THE => self.ins_the_toks(),  // this procedure is discussed in Part 27 below
                    IF_TEST => self.conditional(), // this procedure is discussed in Part 28 below
                    FI_OR_ELSE => {
                        // §510 Terminate the current conditional and skip to \fi
                        if self.tracing_ifs() > 0 && self.tracing_commands() <= 1 {
                            self.show_cur_cmd_chr(); // etex.ch
                        }
                        if self.cur_chr > self.if_limit {
                            if self.if_limit == IF_CODE {
                                self.insert_relax(); // condition not yet evaluated
                            } else {
                                self.print_err("Extra ");
                                self.print_cmd_chr(FI_OR_ELSE, self.cur_chr);
                                self.help(&["I'm ignoring this; it doesn't match any \\if."]);
                                self.error();
                            }
                        } else {
                            while self.cur_chr != FI_CODE {
                                self.pass_text(); // skip to \fi
                            }
                            self.pop_condition_stack();
                        }
                    }
                    INPUT => {
                        // §378 Initiate or terminate input from a file
                        if self.cur_chr == 1 {
                            self.force_eof = true;
                        } else if self.cur_chr == 2 {
                            // §1484 Cases for input
                            self.pseudo_start();
                        } else if self.name_in_progress {
                            self.insert_relax();
                        } else {
                            self.start_input();
                        }
                    }
                    _ => {
                        // §370 Complain about an undefined macro
                        self.print_err("Undefined control sequence");
                        self.help(&[
                            "The control sequence at the end of the top line",
                            "of your error message was never \\def'ed. If you have",
                            "misspelled it (e.g., `\\hobx'), type `I' and the correct",
                            "spelling (e.g., `I\\hbox'). Otherwise just continue,",
                            "and I'll forget about whatever was undefined.",
                        ]);
                        self.error();
                    }
                }
            } else if self.cur_cmd < END_TEMPLATE {
                self.macro_call();
            } else {
                // §375 Insert a token containing frozen_endv
                self.cur_tok = CS_TOKEN_FLAG + FROZEN_ENDV;
                self.back_input();
            }
            break;
        }
        self.cur_val = cv_backup;
        self.cur_val_level = cvl_backup;
        self.radix = radix_backup;
        self.cur_order = co_backup;
        self.set_link(BACKUP_HEAD, backup_backup);
    }

    /// §379 `insert_relax`: back up `cur_cs` and put a `\relax` before it.
    /// Example: `\input` while a file name is being scanned.
    pub fn insert_relax(&mut self) {
        self.cur_tok = CS_TOKEN_FLAG + self.cur_cs;
        self.back_input();
        self.cur_tok = CS_TOKEN_FLAG + FROZEN_RELAX;
        self.back_input();
        self.cur_input.index_field = INSERTED;
    }

    /// §380 `get_x_token`: sets `cur_cmd`, `cur_chr`, `cur_tok`, and
    /// expands macros.
    /// Example: `\def\a{b}\a` -> letter `b`.
    pub fn get_x_token(&mut self) {
        loop {
            // restart:
            self.get_next();
            if self.cur_cmd <= MAX_COMMAND {
                break;
            }
            if self.cur_cmd >= CALL {
                if self.cur_cmd < END_TEMPLATE {
                    self.macro_call();
                } else {
                    self.cur_cs = FROZEN_ENDV;
                    self.cur_cmd = ENDV;
                    break; // cur_chr=null_list
                }
            } else {
                self.expand();
            }
        }
        // done:
        if self.cur_cs == 0 {
            self.cur_tok = (self.cur_cmd * 0o400) + self.cur_chr;
        } else {
            self.cur_tok = CS_TOKEN_FLAG + self.cur_cs;
        }
    }

    /// §381 `x_token`: `get_x_token` without the initial `get_next`.
    /// Example: after `get_next` found a macro, `x_token` expands it.
    pub fn x_token(&mut self) {
        while self.cur_cmd > MAX_COMMAND {
            self.expand();
            self.get_next();
        }
        if self.cur_cs == 0 {
            self.cur_tok = (self.cur_cmd * 0o400) + self.cur_chr;
        } else {
            self.cur_tok = CS_TOKEN_FLAG + self.cur_cs;
        }
    }

    /// §389 `macro_call`: invokes a user-defined control sequence,
    /// scanning its arguments (§391–§400) and feeding its body (§390).
    /// Example: `\def\a#1.{[#1]}\a x.` -> `[x]`.
    pub fn macro_call(&mut self) {
        let save_scanner_status = self.scanner_status;
        let save_warning_index = self.warning_index;
        self.macro_call_body();
        // exit:
        self.scanner_status = save_scanner_status;
        self.warning_index = save_warning_index;
    }

    /// §371 `store_new_token(#)`: appends token `t` after `p`; returns the
    /// new tail (`link(p)` is `null`).
    /// Example: `p = store_new_token(p, letter_token + 'a')`.
    #[inline]
    pub fn store_new_token(&mut self, p: i32, t: i32) -> i32 {
        let q = self.get_avail();
        self.set_link(p, q);
        self.set_info(q, t);
        q
    }

    /// §371 `fast_store_new_token(#)`: `store_new_token` with `fast_get_avail`.
    #[inline]
    pub fn fast_store_new_token(&mut self, p: i32, t: i32) -> i32 {
        let q = self.fast_get_avail();
        self.set_link(p, q);
        self.set_info(q, t);
        q
    }

    /// §389 the body of `macro_call` up to `exit:`; `return` is `goto exit`.
    fn macro_call_body(&mut self) {
        self.warning_index = self.cur_cs;
        let ref_count = self.cur_chr;
        let mut r = self.link(ref_count);
        let mut n: i32 = 0;
        if self.tracing_macros() > 0 {
            // §401 Show the text of the macro being expanded
            self.begin_diagnostic();
            self.print_ln();
            self.print_cs(self.warning_index);
            self.token_show(ref_count);
            self.end_diagnostic(false);
        }
        if self.info(r) == PROTECTED_TOKEN {
            r = self.link(r); // etex.ch
        }
        if self.info(r) != END_MATCH_TOKEN {
            // §391 Scan the parameters and make link(r) point to the macro body;
            // but return if an illegal \par is detected
            self.scanner_status = MATCHING;
            let mut unbalance: i32 = 0;
            self.long_state = self.eq_type(self.cur_cs);
            if self.long_state >= OUTER_CALL {
                self.long_state -= 2;
            }
            let mut m: i32 = 0;
            let mut p: i32 = TEMP_HEAD;
            let mut rbrace_ptr: i32 = NULL;
            let mut match_chr: i32 = 0;
            loop {
                self.set_link(TEMP_HEAD, NULL);
                let s;
                if self.info(r) > MATCH_TOKEN + 255 || self.info(r) < MATCH_TOKEN {
                    s = NULL;
                } else {
                    match_chr = self.info(r) - MATCH_TOKEN;
                    s = self.link(r);
                    r = s;
                    p = TEMP_HEAD;
                    m = 0;
                }
                // §392 Scan a parameter until its delimiter string has been
                // found; or, if s=null, simply scan the delimiter string
                'continue_: loop {
                    self.get_token(); // set cur_tok to the next token of input
                    if self.cur_tok == self.info(r) {
                        // §394 Advance r; goto found if the parameter delimiter has
                        // been fully matched, otherwise goto continue
                        r = self.link(r);
                        if self.info(r) >= MATCH_TOKEN && self.info(r) <= END_MATCH_TOKEN {
                            if self.cur_tok < LEFT_BRACE_LIMIT {
                                self.align_state -= 1;
                            }
                            break 'continue_; // goto found
                        } else {
                            continue 'continue_;
                        }
                    }
                    // §397 Contribute the recently matched tokens to the current
                    // parameter, and goto continue if a partial match is still in
                    // effect; but abort if s=null
                    if s != r {
                        if s == NULL {
                            // §398 Report an improper use of the macro and abort
                            self.print_err("Use of ");
                            self.sprint_cs(self.warning_index);
                            self.print(" doesn't match its definition");
                            self.help(&[
                                "If you say, e.g., `\\def\\a1{...}', then you must always",
                                "put `1' after `\\a', since control sequence names are",
                                "made up of letters only. The macro here has not been",
                                "followed by the required stuff, so I'm ignoring it.",
                            ]);
                            self.error();
                            return;
                        } else {
                            let mut t = s;
                            loop {
                                p = self.store_new_token(p, self.info(t));
                                m += 1;
                                let mut u = self.link(t);
                                let mut v = s;
                                loop {
                                    if u == r {
                                        if self.cur_tok != self.info(v) {
                                            break; // goto done
                                        } else {
                                            r = self.link(v);
                                            continue 'continue_;
                                        }
                                    }
                                    if self.info(u) != self.info(v) {
                                        break; // goto done
                                    }
                                    u = self.link(u);
                                    v = self.link(v);
                                }
                                // done:
                                t = self.link(t);
                                if t == r {
                                    break;
                                }
                            }
                            r = s; // at this point, no tokens are recently matched
                        }
                    }
                    if self.cur_tok == self.par_token && self.long_state != LONG_CALL {
                        self.report_runaway_argument(n, unbalance);
                        return;
                    }
                    if self.cur_tok < RIGHT_BRACE_LIMIT {
                        if self.cur_tok < LEFT_BRACE_LIMIT {
                            // §399 Contribute an entire group to the current parameter
                            unbalance = 1;
                            loop {
                                p = self.fast_store_new_token(p, self.cur_tok);
                                self.get_token();
                                if self.cur_tok == self.par_token && self.long_state != LONG_CALL {
                                    self.report_runaway_argument(n, unbalance);
                                    return;
                                }
                                if self.cur_tok < RIGHT_BRACE_LIMIT {
                                    if self.cur_tok < LEFT_BRACE_LIMIT {
                                        unbalance += 1;
                                    } else {
                                        unbalance -= 1;
                                        if unbalance == 0 {
                                            break;
                                        }
                                    }
                                }
                            }
                            // done1:
                            rbrace_ptr = p;
                            p = self.store_new_token(p, self.cur_tok);
                        } else {
                            // §395 Report an extra right brace and goto continue
                            self.back_input();
                            self.print_err("Argument of ");
                            self.sprint_cs(self.warning_index);
                            self.print(" has an extra }");
                            self.help(&[
                                "I've run across a `}' that doesn't seem to match anything.",
                                "For example, `\\def\\a#1{...}' and `\\a}' would produce",
                                "this error. If you simply proceed now, the `\\par' that",
                                "I've just inserted will cause me to report a runaway",
                                "argument that might be the root of the problem. But if",
                                "your `}' was spurious, just type `2' and it will go away.",
                            ]);
                            self.align_state += 1;
                            self.long_state = CALL;
                            self.cur_tok = self.par_token;
                            self.ins_error();
                            continue 'continue_;
                        } // a white lie; the \par won't always trigger a runaway
                    } else {
                        // §393 Store the current token, but goto continue if it is a
                        // blank space that would become an undelimited parameter
                        if self.cur_tok == SPACE_TOKEN
                            && self.info(r) <= END_MATCH_TOKEN
                            && self.info(r) >= MATCH_TOKEN
                        {
                            continue 'continue_;
                        }
                        p = self.store_new_token(p, self.cur_tok);
                    }
                    m += 1;
                    if self.info(r) > END_MATCH_TOKEN {
                        continue 'continue_;
                    }
                    if self.info(r) < MATCH_TOKEN {
                        continue 'continue_;
                    }
                    break; // found
                }
                // found:
                if s != NULL {
                    // §400 Tidy up the parameter just scanned, and tuck it away
                    if m == 1 && self.info(p) < RIGHT_BRACE_LIMIT {
                        self.set_link(rbrace_ptr, NULL);
                        self.free_avail(p);
                        p = self.link(TEMP_HEAD);
                        self.pstack[n as usize] = self.link(p);
                        self.free_avail(p);
                    } else {
                        self.pstack[n as usize] = self.link(TEMP_HEAD);
                    }
                    n += 1;
                    if self.tracing_macros() > 0 {
                        self.begin_diagnostic();
                        self.print_nl(match_chr);
                        self.print_int(n);
                        self.print("<-");
                        self.show_token_list(self.pstack[n as usize - 1], NULL, 1000);
                        self.end_diagnostic(false);
                    }
                }
                // now info(r) is a token whose command code is either match or end_match
                if self.info(r) == END_MATCH_TOKEN {
                    break;
                }
            }
        }
        // §390 Feed the macro body and its parameters to the scanner
        while self.cur_input.state_field == TOKEN_LIST
            && self.cur_input.loc_field == NULL
            && self.cur_input.index_field != V_TEMPLATE
        {
            self.end_token_list(); // conserve stack space
        }
        self.begin_token_list(ref_count, MACRO);
        self.cur_input.name_field = self.warning_index;
        self.cur_input.loc_field = self.link(r);
        if n > 0 {
            if self.param_ptr + n > self.max_param_stack {
                self.max_param_stack = self.param_ptr + n;
                if self.max_param_stack > PARAM_SIZE {
                    self.overflow("parameter stack size", PARAM_SIZE);
                }
            }
            for m in 0..n {
                self.param_stack[self.param_ptr + m] = self.pstack[m as usize];
            }
            self.param_ptr += n;
        }
    }

    /// §396 Report a runaway argument and abort (the caller returns).
    fn report_runaway_argument(&mut self, n: i32, unbalance: i32) {
        if self.long_state == CALL {
            self.runaway();
            self.print_err("Paragraph ended before ");
            self.sprint_cs(self.warning_index);
            self.print(" was complete");
            self.help(&[
                "I suspect you've forgotten a `}', causing me to apply this",
                "control sequence to too much text. How can we recover?",
                "My plan is to forget the whole thing and hope for the best.",
            ]);
            self.back_error();
        }
        self.pstack[n as usize] = self.link(TEMP_HEAD);
        self.align_state -= unbalance;
        for m in 0..=n {
            self.flush_list(self.pstack[m as usize]);
        }
    }
}
