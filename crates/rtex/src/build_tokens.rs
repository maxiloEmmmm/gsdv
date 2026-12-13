//! [27] Building token lists (tex.web §464–§486).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §468 `font_name_code`: command code for .{fontname}
pub const FONT_NAME_CODE: i32 = 4;
/// §468 `job_name_code`: command code for .{jobname}
pub const JOB_NAME_CODE: i32 = PDFTEX_CONVERT_CODES;
/// §468 (etex.ch) `etex_convert_base=5`: base for e-TeX's command codes
pub const ETEX_CONVERT_BASE: i32 = 5;
/// §468 (etex.ch) `eTeX_revision_code=etex_convert_base`: command code for
/// `\eTeXrevision`
pub const ETEX_REVISION_CODE: i32 = ETEX_CONVERT_BASE;
/// §468 (etex.ch) `etex_convert_codes=etex_convert_base+1`: end of e-TeX's
/// command codes
pub const ETEX_CONVERT_CODES: i32 = ETEX_CONVERT_BASE + 1;
/// §468 `meaning_code`: command code for .{meaning}
pub const MEANING_CODE: i32 = 3;
/// §468 `number_code`: command code for .{number}
pub const NUMBER_CODE: i32 = 0;
/// §468 `roman_numeral_code`: command code for .{romannumeral}
pub const ROMAN_NUMERAL_CODE: i32 = 1;
/// §468 `string_code`: command code for .{string}
pub const STRING_CODE: i32 = 2;
/// §480 `closed`: not open, or at end of file
pub const CLOSED: i32 = 2;
/// §480 `just_open`: newly opened, first line not yet read
pub const JUST_OPEN: i32 = 1;

impl Globals {
    /// §464 `str_toks`: converts `str_pool[b..pool_ptr-1]` to a token list
    /// starting at `link(temp_head)`; returns its tail.
    /// Example: pool `"a b"` -> `other a`, `space`, `other b`.
    pub fn str_toks(&mut self, b: i32) -> i32 {
        self.str_room(1);
        let mut p = TEMP_HEAD;
        self.set_link(p, NULL);
        let mut k = b;
        while k < self.pool_ptr {
            let mut t = self.str_pool[k] as i32;
            if t == b' ' as i32 {
                t = SPACE_TOKEN;
            } else {
                t += OTHER_TOKEN;
            }
            p = self.fast_store_new_token(p, t);
            k += 1;
        }
        self.pool_ptr = b;
        p
    }

    /// §465 `the_toks`: implements `\the` (and etex.ch's `\unexpanded`,
    /// `\detokenize`, `\showtokens`: odd `cur_chr`), returning the tail of
    /// a token list at `link(temp_head)`.
    /// Example: `\the\count0` with `\count0=12` -> `12`.
    pub fn the_toks(&mut self) -> i32 {
        // §1419 Handle \unexpanded or \detokenize and return
        if odd(self.cur_chr) {
            let c = self.cur_chr;
            self.scan_general_text();
            if c == 1 {
                return self.cur_val;
            } else {
                let old_setting = self.selector;
                self.selector = NEW_STRING;
                let b = self.pool_ptr;
                let p = self.get_avail();
                self.set_link(p, self.link(TEMP_HEAD));
                self.token_show(p);
                self.flush_list(p);
                self.selector = old_setting;
                return self.str_toks(b);
            }
        }
        self.get_x_token();
        self.scan_something_internal(TOK_VAL, false);
        if self.cur_val_level >= IDENT_VAL {
            // §466 Copy the token list
            let mut p = TEMP_HEAD;
            self.set_link(p, NULL);
            if self.cur_val_level == IDENT_VAL {
                p = self.store_new_token(p, CS_TOKEN_FLAG + self.cur_val);
            } else if self.cur_val != NULL {
                let mut r = self.link(self.cur_val); // do not copy the reference count
                while r != NULL {
                    p = self.fast_store_new_token(p, self.info(r));
                    r = self.link(r);
                }
            }
            p
        } else {
            let old_setting = self.selector;
            self.selector = NEW_STRING;
            let b = self.pool_ptr;
            match self.cur_val_level {
                INT_VAL => self.print_int(self.cur_val),
                DIMEN_VAL => {
                    self.print_scaled(self.cur_val);
                    self.print("pt");
                }
                GLUE_VAL => {
                    self.print_spec(self.cur_val, "pt");
                    self.delete_glue_ref(self.cur_val);
                }
                _ => {
                    self.print_spec(self.cur_val, "mu");
                    self.delete_glue_ref(self.cur_val);
                }
            } // there are no other cases
            self.selector = old_setting;
            self.str_toks(b)
        }
    }

    /// §467 `ins_the_toks`: inserts the result of `\the` into the input.
    pub fn ins_the_toks(&mut self) {
        let t = self.the_toks();
        self.set_link(GARBAGE, t);
        self.ins_list(self.link(TEMP_HEAD));
    }

    /// §470 `conv_toks`: implements `\number`, `\romannumeral`, `\string`,
    /// `\meaning`, `\fontname`, `\jobname`, etex.ch's `\eTeXrevision` and
    /// pdfTeX's `\expanded`, `\pdfstrcmp` and `\pdffilesize` (pdftex.web
    /// §496–§498, whose `u` saves a string under construction while their
    /// arguments are scanned).
    /// Example: `\romannumeral 1984` -> `mcmlxxxiv`.
    pub fn conv_toks(&mut self) {
        let c = self.cur_chr;
        let mut u = 0; // pdftex.web §496: saved current string
        // §471 Scan the argument for command c
        match c {
            ETEX_REVISION_CODE => {} // etex.ch: do_nothing
            EXPANDED_CODE => {
                // pdftex.web §497
                let save_scanner_status = self.scanner_status;
                let save_warning_index = self.warning_index;
                let save_def_ref = self.def_ref;
                if self.str_start[self.str_ptr] < self.pool_ptr {
                    u = self.make_string(); // save_cur_string
                }
                self.scan_pdf_ext_toks();
                self.warning_index = save_warning_index;
                self.scanner_status = save_scanner_status;
                self.ins_list(self.link(self.def_ref));
                self.free_avail(self.def_ref);
                self.def_ref = save_def_ref;
                if u != 0 {
                    self.str_ptr -= 1; // restore_cur_string
                }
                return;
            }
            PDF_STRCMP_CODE => {
                // pdftex.web §497
                let save_scanner_status = self.scanner_status;
                let save_warning_index = self.warning_index;
                let save_def_ref = self.def_ref;
                if self.str_start[self.str_ptr] < self.pool_ptr {
                    u = self.make_string(); // save_cur_string
                }
                self.compare_strings();
                self.def_ref = save_def_ref;
                self.warning_index = save_warning_index;
                self.scanner_status = save_scanner_status;
                if u != 0 {
                    self.str_ptr -= 1; // restore_cur_string
                }
            }
            PDF_FILE_SIZE_CODE => {
                // pdftex.web §497
                self.conv_pdf_file_size();
                return;
            }
            NUMBER_CODE | ROMAN_NUMERAL_CODE => self.scan_int(),
            STRING_CODE | MEANING_CODE => {
                let save_scanner_status = self.scanner_status;
                self.scanner_status = NORMAL;
                self.get_token();
                self.scanner_status = save_scanner_status;
            }
            FONT_NAME_CODE => self.scan_font_ident(),
            _ => {
                if self.job_name == 0 {
                    self.open_log_file();
                }
            }
        } // there are no other cases
        let old_setting = self.selector;
        self.selector = NEW_STRING;
        let b = self.pool_ptr;
        // §472 Print the result of command c
        match c {
            NUMBER_CODE => self.print_int(self.cur_val),
            ROMAN_NUMERAL_CODE => self.print_roman_int(self.cur_val),
            STRING_CODE => {
                if self.cur_cs != 0 {
                    self.sprint_cs(self.cur_cs);
                } else {
                    self.print_char(self.cur_chr);
                }
            }
            MEANING_CODE => self.print_meaning(),
            FONT_NAME_CODE => {
                self.print(self.font_name[self.cur_val]);
                if self.font_size[self.cur_val] != self.font_dsize[self.cur_val] {
                    self.print(" at ");
                    self.print_scaled(self.font_size[self.cur_val]);
                    self.print("pt");
                }
            }
            ETEX_REVISION_CODE => self.print(ETEX_REVISION), // etex.ch
            PDF_STRCMP_CODE => self.print_int(self.cur_val), // pdftex.web §498
            _ => self.print(self.job_name),
        } // there are no other cases
        self.selector = old_setting;
        let t = self.str_toks(b);
        self.set_link(GARBAGE, t);
        self.ins_list(self.link(TEMP_HEAD));
    }

    /// §473 `scan_toks`: builds the token list of a `\def` (`macro_def`)
    /// or of a balanced text, expanding it if `xpand`; returns its tail,
    /// with `def_ref` pointing to the reference count.
    /// Example: `\def\a#1#2{#2#1}` -> `match match end_match out_param…`.
    pub fn scan_toks(&mut self, macro_def: bool, xpand: bool) -> i32 {
        if macro_def {
            self.scanner_status = DEFINING;
        } else {
            self.scanner_status = ABSORBING;
        }
        self.warning_index = self.cur_cs;
        self.def_ref = self.get_avail();
        self.set_token_ref_count(self.def_ref, NULL);
        let mut p = self.def_ref;
        let mut hash_brace = 0;
        let mut t = ZERO_TOKEN;
        'found: {
            if macro_def {
                // §474 Scan and build the parameter part of the macro definition
                'done: {
                    'done1: loop {
                        // continue:
                        self.get_token(); // set cur_cmd, cur_chr, cur_tok
                        if self.cur_tok < RIGHT_BRACE_LIMIT {
                            break 'done1;
                        }
                        if self.cur_cmd == MAC_PARAM {
                            // §476 If the next character is a parameter number, make
                            // cur_tok a match token; but if it is a left brace, store
                            // `left_brace, end_match', set hash_brace, and goto done
                            let s = MATCH_TOKEN + self.cur_chr;
                            self.get_token();
                            if self.cur_tok < LEFT_BRACE_LIMIT {
                                hash_brace = self.cur_tok;
                                p = self.store_new_token(p, self.cur_tok);
                                p = self.store_new_token(p, END_MATCH_TOKEN);
                                break 'done;
                            }
                            if t == ZERO_TOKEN + 9 {
                                self.print_err("You already have nine parameters");
                                self.help(&[
                                    "I'm going to ignore the # sign you just used,",
                                    "as well as the token that followed it.",
                                ]);
                                self.error();
                                continue 'done1;
                            } else {
                                t += 1;
                                if self.cur_tok != t {
                                    self.print_err("Parameters must be numbered consecutively");
                                    self.help(&[
                                        "I've inserted the digit you should have used after the #.",
                                        "Type `1' to delete what you did use.",
                                    ]);
                                    self.back_error();
                                }
                                self.cur_tok = s;
                            }
                        }
                        p = self.store_new_token(p, self.cur_tok);
                    }
                    // done1:
                    p = self.store_new_token(p, END_MATCH_TOKEN);
                    if self.cur_cmd == RIGHT_BRACE {
                        // §475 Express shock at the missing left brace; goto found
                        self.print_err("Missing { inserted");
                        self.align_state += 1;
                        self.help(&[
                            "Where was the left brace? You said something like `\\def\\a}',",
                            "which I'm going to interpret as `\\def\\a{}'.",
                        ]);
                        self.error();
                        break 'found;
                    }
                }
                // done:
            } else {
                self.scan_left_brace(); // remove the compulsory left brace
            }
            // §477 Scan and build the body of the token list; goto found when finished
            let mut unbalance = 1;
            loop {
                if xpand {
                    // §478 Expand the next part of the input
                    loop {
                        self.get_next();
                        if self.cur_cmd >= CALL
                            && self.info(self.link(self.cur_chr)) == PROTECTED_TOKEN
                        {
                            // etex.ch: protected macros are not expanded
                            self.cur_cmd = RELAX;
                            self.cur_chr = NO_EXPAND_FLAG;
                        }
                        if self.cur_cmd <= MAX_COMMAND {
                            break;
                        }
                        if self.cur_cmd != THE {
                            self.expand();
                        } else {
                            let q = self.the_toks();
                            if self.link(TEMP_HEAD) != NULL {
                                self.set_link(p, self.link(TEMP_HEAD));
                                p = q;
                            }
                        }
                    }
                    // done2:
                    self.x_token();
                } else {
                    self.get_token();
                }
                if self.cur_tok < RIGHT_BRACE_LIMIT {
                    if self.cur_cmd < RIGHT_BRACE {
                        unbalance += 1;
                    } else {
                        unbalance -= 1;
                        if unbalance == 0 {
                            break 'found;
                        }
                    }
                } else if self.cur_cmd == MAC_PARAM && macro_def {
                    // §479 Look for parameter number or ##
                    let s = self.cur_tok;
                    if xpand {
                        self.get_x_token();
                    } else {
                        self.get_token();
                    }
                    if self.cur_cmd != MAC_PARAM {
                        if self.cur_tok <= ZERO_TOKEN || self.cur_tok > t {
                            self.print_err("Illegal parameter number in definition of ");
                            self.sprint_cs(self.warning_index);
                            self.help(&[
                                "You meant to type ## instead of #, right?",
                                "Or maybe a } was forgotten somewhere earlier, and things",
                                "are all screwed up? I'm going to assume that you meant ##.",
                            ]);
                            self.back_error();
                            self.cur_tok = s;
                        } else {
                            self.cur_tok = OUT_PARAM_TOKEN - b'0' as i32 + self.cur_chr;
                        }
                    }
                }
                p = self.store_new_token(p, self.cur_tok);
            }
        }
        // found:
        self.scanner_status = NORMAL;
        if hash_brace != 0 {
            p = self.store_new_token(p, hash_brace);
        }
        p
    }

    /// §482 `read_toks`: implements `\read n to r` (etex.ch: `\readline`
    /// when `j=1`), leaving the token list (with reference count) in
    /// `cur_val`.
    /// Example: `\read16 to\x` prompts `\x=` on the terminal.
    pub fn read_toks(&mut self, mut n: i32, r: i32, j: i32) {
        self.scanner_status = DEFINING;
        self.warning_index = r;
        self.def_ref = self.get_avail();
        self.set_token_ref_count(self.def_ref, NULL);
        let mut p = self.def_ref; // the reference count
        p = self.store_new_token(p, END_MATCH_TOKEN);
        let m = if !(0..=15).contains(&n) { 16 } else { n };
        let s = self.align_state;
        self.align_state = 1000000; // disable tab marks, etc.
        loop {
            // §483 Input and store tokens from the next line of the file
            self.begin_file_reading();
            self.cur_input.name_field = m + 1;
            if self.read_open[m as usize] == CLOSED {
                // §484 Input for \read from the terminal
                if self.interaction > NONSTOP_MODE {
                    if n < 0 {
                        self.prompt_input("");
                    } else {
                        self.print_ln();
                        self.sprint_cs(r);
                        self.prompt_input("=");
                        n = -1;
                    }
                } else {
                    self.fatal_error("*** (cannot \\read from terminal in nonstop modes)");
                }
            } else if self.read_open[m as usize] == JUST_OPEN {
                // §485 Input the first line of read_file[m]
                if self.input_ln(InFile::Read(m), false) {
                    self.read_open[m as usize] = NORMAL;
                } else {
                    self.fs.a_close(&mut self.read_file[m]);
                    self.read_open[m as usize] = CLOSED;
                }
            } else {
                // §486 Input the next line of read_file[m]
                if !self.input_ln(InFile::Read(m), true) {
                    self.fs.a_close(&mut self.read_file[m]);
                    self.read_open[m as usize] = CLOSED;
                    if self.align_state != 1000000 {
                        self.runaway();
                        self.print_err("File ended within ");
                        self.print_esc("read");
                        self.help(&["This \\read has unbalanced braces."]);
                        self.align_state = 1000000;
                        self.cur_input.limit_field = 0;
                        self.error();
                    }
                }
            }
            self.cur_input.limit_field = self.last;
            if self.end_line_char_inactive() {
                self.cur_input.limit_field -= 1;
            } else {
                self.buffer[self.cur_input.limit_field] = self.end_line_char();
            }
            self.first = self.cur_input.limit_field + 1;
            self.cur_input.loc_field = self.cur_input.start_field;
            self.cur_input.state_field = NEW_LINE;
            // §1496 Handle \readline and goto done
            if j == 1 {
                while self.cur_input.loc_field <= self.cur_input.limit_field {
                    // current line not yet finished
                    self.cur_chr = self.buffer[self.cur_input.loc_field];
                    self.cur_input.loc_field += 1;
                    if self.cur_chr == b' ' as i32 {
                        self.cur_tok = SPACE_TOKEN;
                    } else {
                        self.cur_tok = self.cur_chr + OTHER_TOKEN;
                    }
                    p = self.store_new_token(p, self.cur_tok);
                }
            }
            loop {
                if j == 1 {
                    break; // goto done
                }
                self.get_token();
                if self.cur_tok == 0 {
                    break; // cur_cmd=cur_chr=0 will occur at the end of the line
                }
                if self.align_state < 1000000 {
                    // unmatched `}' aborts the line
                    loop {
                        self.get_token();
                        if self.cur_tok == 0 {
                            break;
                        }
                    }
                    self.align_state = 1000000;
                    break;
                }
                p = self.store_new_token(p, self.cur_tok);
            }
            // done:
            self.end_file_reading();
            if self.align_state == 1000000 {
                break;
            }
        }
        self.cur_val = self.def_ref;
        self.scanner_status = NORMAL;
        self.align_state = s;
    }
}
