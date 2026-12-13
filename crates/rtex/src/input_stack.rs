//! [22] Input stacks and states (tex.web §300–§320).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §303 `mid_line`: `state` code when scanning a line of characters
pub const MID_LINE: i32 = 1;
/// §303 `new_line`: `state` code at start of line
pub const NEW_LINE: i32 = 3 + MAX_CHAR_CODE + MAX_CHAR_CODE;
/// §303 `skip_blanks`: `state` code when ignoring blanks
pub const SKIP_BLANKS: i32 = 2 + MAX_CHAR_CODE;
/// §305 `absorbing`: `scanner_status` when reading a balanced text
pub const ABSORBING: i32 = 5;
/// §305 `aligning`: `scanner_status` when reading an alignment preamble
pub const ALIGNING: i32 = 4;
/// §305 `defining`: `scanner_status` when reading a macro definition
pub const DEFINING: i32 = 2;
/// §305 `matching`: `scanner_status` when reading macro arguments
pub const MATCHING: i32 = 3;
/// §305 `skipping`: `scanner_status` when passing conditional text
pub const SKIPPING: i32 = 1;
/// §307 `backed_up`: `token_type` code for text to be reread
pub const BACKED_UP: i32 = 3;
/// §307 `every_cr_text`: `token_type` code for .{everycr}
pub const EVERY_CR_TEXT: i32 = 13;
/// §307 `every_display_text`: `token_type` code for .{everydisplay}
pub const EVERY_DISPLAY_TEXT: i32 = 9;
/// §307 `every_hbox_text`: `token_type` code for .{everyhbox}
pub const EVERY_HBOX_TEXT: i32 = 10;
/// §307 `every_job_text`: `token_type` code for .{everyjob}
pub const EVERY_JOB_TEXT: i32 = 12;
/// §307 `every_math_text`: `token_type` code for .{everymath}
pub const EVERY_MATH_TEXT: i32 = 8;
/// §307 `every_par_text`: `token_type` code for .{everypar}
pub const EVERY_PAR_TEXT: i32 = 7;
/// §307 `every_vbox_text`: `token_type` code for .{everyvbox}
pub const EVERY_VBOX_TEXT: i32 = 11;
/// §307 `inserted`: `token_type` code for inserted texts
pub const INSERTED: i32 = 4;
/// §307 `macro`: `token_type` code for defined control sequences
pub const MACRO: i32 = 5;
/// §307 `mark_text`: `token_type` code for .{topmark}, etc.
pub const MARK_TEXT: i32 = 14;
/// §307 `output_text`: `token_type` code for output routines
pub const OUTPUT_TEXT: i32 = 6;
/// §307 `parameter`: `token_type` code for parameter
pub const PARAMETER: i32 = 0;
/// §307 `token_list`: `state` code when scanning a token list
pub const TOKEN_LIST: i32 = 0;
/// §307 `u_template`: `token_type` code for <u_j> template
pub const U_TEMPLATE: i32 = 1;
/// §307 `v_template`: `token_type` code for <v_j> template
pub const V_TEMPLATE: i32 = 2;
/// §307 `write_text`: `token_type` code for .{write}
pub const WRITE_TEXT: i32 = TOKS_BASE - ETEX_TEXT_OFFSET;
/// §307 (etex.ch) `eTeX_text_offset=output_routine_loc-output_text`:
/// e-TeX's token list parameters precede `toks_base`, so their token types
/// precede `write_text`
pub const ETEX_TEXT_OFFSET: i32 = OUTPUT_ROUTINE_LOC - OUTPUT_TEXT;
/// §307 (etex.ch) `every_eof_text=every_eof_loc-eTeX_text_offset`:
/// `token_type` code for `\everyeof`
pub const EVERY_EOF_TEXT: i32 = EVERY_EOF_LOC - ETEX_TEXT_OFFSET;

impl Globals {
    /// §306 `runaway`: warns about an unfinished definition, argument,
    /// preamble or text, showing its tokens.
    /// Example: `! File ended while scanning definition` is preceded by
    /// `Runaway definition?` and the tokens so far.
    pub fn runaway(&mut self) {
        if self.scanner_status > SKIPPING {
            self.print_nl("Runaway ");
            let p = match self.scanner_status {
                DEFINING => {
                    self.print("definition");
                    self.def_ref
                }
                MATCHING => {
                    self.print("argument");
                    TEMP_HEAD
                }
                ALIGNING => {
                    self.print("preamble");
                    HOLD_HEAD
                }
                _ => {
                    // absorbing
                    self.print("text");
                    self.def_ref
                }
            }; // there are no other cases
            self.print_char(b'?' as i32);
            self.print_ln();
            self.show_token_list(self.link(p), NULL, ERROR_LINE - 10);
        }
    }

    /// §311 `show_context`: prints where the scanner is, one two-line
    /// context per input level.
    /// Example: `l.3 \foo` / `            bar` after an error.
    pub fn show_context(&mut self) {
        self.end_error_record(false); // host: a message without error() ends here
        self.base_ptr = self.input_ptr;
        self.input_stack[self.base_ptr] = self.cur_input; // store current state
        let mut nn: i32 = -1;
        let mut bottom_line = false;
        loop {
            self.cur_input = self.input_stack[self.base_ptr]; // enter into the context
            if self.cur_input.state_field != TOKEN_LIST
                && (self.cur_input.name_field > 19 || self.base_ptr == 0)
            {
                bottom_line = true;
            }
            if self.base_ptr == self.input_ptr || bottom_line || nn < self.error_context_lines() {
                // §312 Display the current context
                if self.base_ptr == self.input_ptr
                    || self.cur_input.state_field != TOKEN_LIST
                    || self.cur_input.index_field != BACKED_UP
                    || self.cur_input.loc_field != NULL
                {
                    // we omit backed-up token lists that have already been read
                    self.tally = 0; // get ready to count characters
                    let old_setting = self.selector;
                    let l;
                    if self.cur_input.state_field != TOKEN_LIST {
                        // §313 Print location of current line
                        if self.cur_input.name_field <= 17 {
                            if self.terminal_input() {
                                if self.base_ptr == 0 {
                                    self.print_nl("<*>");
                                } else {
                                    self.print_nl("<insert> ");
                                }
                            } else {
                                self.print_nl("<read ");
                                if self.cur_input.name_field == 17 {
                                    self.print_char(b'*' as i32);
                                } else {
                                    self.print_int(self.cur_input.name_field - 1);
                                }
                                self.print_char(b'>' as i32);
                            }
                        } else {
                            self.print_nl("l.");
                            if self.cur_input.index_field == self.in_open {
                                self.print_int(self.line);
                            } else {
                                // etex.ch: input from a pseudo file
                                self.print_int(self.line_stack[self.cur_input.index_field + 1]);
                            }
                        }
                        self.print_char(b' ' as i32);
                        // §318 Pseudoprint the line
                        l = self.begin_pseudoprint();
                        let j = if self.buffer[self.cur_input.limit_field] == self.end_line_char() {
                            self.cur_input.limit_field
                        } else {
                            self.cur_input.limit_field + 1
                        }; // determine the effective end of the line
                        if j > 0 {
                            for i in self.cur_input.start_field..j {
                                if i == self.cur_input.loc_field {
                                    self.set_trick_count();
                                }
                                self.print(self.buffer[i]);
                            }
                        }
                    } else {
                        // §314 Print type of token list
                        match self.cur_input.index_field {
                            PARAMETER => self.print_nl("<argument> "),
                            U_TEMPLATE | V_TEMPLATE => self.print_nl("<template> "),
                            BACKED_UP => {
                                if self.cur_input.loc_field == NULL {
                                    self.print_nl("<recently read> ");
                                } else {
                                    self.print_nl("<to be read again> ");
                                }
                            }
                            INSERTED => self.print_nl("<inserted text> "),
                            MACRO => {
                                self.print_ln();
                                self.print_cs(self.cur_input.name_field);
                            }
                            OUTPUT_TEXT => self.print_nl("<output> "),
                            EVERY_PAR_TEXT => self.print_nl("<everypar> "),
                            EVERY_MATH_TEXT => self.print_nl("<everymath> "),
                            EVERY_DISPLAY_TEXT => self.print_nl("<everydisplay> "),
                            EVERY_HBOX_TEXT => self.print_nl("<everyhbox> "),
                            EVERY_VBOX_TEXT => self.print_nl("<everyvbox> "),
                            EVERY_JOB_TEXT => self.print_nl("<everyjob> "),
                            EVERY_CR_TEXT => self.print_nl("<everycr> "),
                            MARK_TEXT => self.print_nl("<mark> "),
                            EVERY_EOF_TEXT => self.print_nl("<everyeof> "),
                            WRITE_TEXT => self.print_nl("<write> "),
                            _ => self.print_nl("?"), // this should never happen
                        }
                        // §319 Pseudoprint the token list
                        l = self.begin_pseudoprint();
                        if self.cur_input.index_field < MACRO {
                            self.show_token_list(
                                self.cur_input.start_field,
                                self.cur_input.loc_field,
                                100000,
                            );
                        } else {
                            self.show_token_list(
                                self.link(self.cur_input.start_field),
                                self.cur_input.loc_field,
                                100000,
                            ); // avoid reference count
                        }
                    }
                    self.selector = old_setting; // stop pseudoprinting
                    // §317 Print two lines using the tricky pseudoprinted information
                    if self.trick_count == 1000000 {
                        self.set_trick_count(); // set_trick_count must be performed
                    }
                    let m = if self.tally < self.trick_count {
                        self.tally - self.first_count
                    } else {
                        self.trick_count - self.first_count
                    }; // context on line 2
                    let (p, n) = if l + self.first_count <= HALF_ERROR_LINE {
                        (0, l + self.first_count)
                    } else {
                        self.print("...");
                        (l + self.first_count - HALF_ERROR_LINE + 3, HALF_ERROR_LINE)
                    };
                    for q in p..self.first_count {
                        self.print_char(self.trick_buf[q % ERROR_LINE]);
                    }
                    self.print_ln();
                    for _ in 1..=n {
                        self.print_char(b' ' as i32); // print n spaces to begin line 2
                    }
                    let p = if m + n <= ERROR_LINE {
                        self.first_count + m
                    } else {
                        self.first_count + (ERROR_LINE - n - 3)
                    };
                    for q in self.first_count..p {
                        self.print_char(self.trick_buf[q % ERROR_LINE]);
                    }
                    if m + n > ERROR_LINE {
                        self.print("...");
                    }
                    nn += 1;
                }
            } else if nn == self.error_context_lines() {
                self.print_nl("...");
                nn += 1; // omitted if error_context_lines<0
            }
            if bottom_line {
                break;
            }
            self.base_ptr -= 1;
        }
        self.cur_input = self.input_stack[self.input_ptr]; // restore original state
    }

    /// §304 `terminal_input==(name=0)`: are we reading from the terminal?
    #[inline]
    pub fn terminal_input(&self) -> bool {
        self.cur_input.name_field == 0
    }

    /// §316 `set_trick_count`: remember where line 2 of a context starts.
    #[inline]
    pub fn set_trick_count(&mut self) {
        self.first_count = self.tally;
        self.trick_count = self.tally + 1 + ERROR_LINE - HALF_ERROR_LINE;
        if self.trick_count < ERROR_LINE {
            self.trick_count = ERROR_LINE;
        }
    }

    /// §316 `begin_pseudoprint`: returns `l`, the length of line 1 so far.
    #[inline]
    fn begin_pseudoprint(&mut self) -> i32 {
        let l = self.tally;
        self.tally = 0;
        self.selector = PSEUDO;
        self.trick_count = 1000000;
        l
    }
}
