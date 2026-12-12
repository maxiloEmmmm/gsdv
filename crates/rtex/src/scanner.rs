//! [24] Getting the next token (tex.web §332–§365).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §358 `no_expand_flag`: this characterizes a special variant of `relax`
pub const NO_EXPAND_FLAG: i32 = 257;

/// §352 `is_hex(#)`: is `c` a lowercase hexadecimal digit?
/// Example: `is_hex('a') -> true`, `is_hex('A') -> false`.
#[inline]
pub fn is_hex(c: i32) -> bool {
    (c >= b'0' as i32 && c <= b'9' as i32) || (c >= b'a' as i32 && c <= b'f' as i32)
}

/// §352 `hex_to_cur_chr`: the value of the hex digits `c`,`cc`.
/// Example: `('4','1') -> 0x41`.
#[inline]
fn hex_value(c: i32, cc: i32) -> i32 {
    let hi = if c <= b'9' as i32 {
        c - b'0' as i32
    } else {
        c - b'a' as i32 + 10
    };
    if cc <= b'9' as i32 {
        16 * hi + cc - b'0' as i32
    } else {
        16 * hi + cc - b'a' as i32 + 10
    }
}

impl Globals {
    /// §336 `check_outer_validity`: an `\outer` control sequence or end of
    /// file appeared where it is forbidden; complain and recover.
    /// Example: `\def\a{\b` at end of file -> `! File ended while scanning
    /// definition of \a.`
    pub fn check_outer_validity(&mut self) {
        if self.scanner_status != NORMAL {
            self.deletions_allowed = false;
            // §337 Back up an outer control sequence so that it can be reread
            if self.cur_cs != 0 {
                if self.cur_input.state_field == TOKEN_LIST
                    || self.cur_input.name_field < 1
                    || self.cur_input.name_field > 17
                {
                    let p = self.get_avail();
                    self.set_info(p, CS_TOKEN_FLAG + self.cur_cs);
                    self.back_list(p); // prepare to read the control sequence again
                }
                self.cur_cmd = SPACER;
                self.cur_chr = b' ' as i32; // replace it by a space
            }
            if self.scanner_status > SKIPPING {
                // §338 Tell the user what has run away and try to recover
                self.runaway(); // print a definition, argument, or preamble
                if self.cur_cs == 0 {
                    self.print_err("File ended");
                } else {
                    self.cur_cs = 0;
                    self.print_err("Forbidden control sequence found");
                }
                self.print(" while scanning ");
                // §339 Print either `definition' or `use' or `preamble' or `text',
                // and insert tokens that should lead to recovery
                let mut p = self.get_avail();
                match self.scanner_status {
                    DEFINING => {
                        self.print("definition");
                        self.set_info(p, RIGHT_BRACE_TOKEN + b'}' as i32);
                    }
                    MATCHING => {
                        self.print("use");
                        self.set_info(p, self.par_token);
                        self.long_state = OUTER_CALL;
                    }
                    ALIGNING => {
                        self.print("preamble");
                        self.set_info(p, RIGHT_BRACE_TOKEN + b'}' as i32);
                        let q = p;
                        p = self.get_avail();
                        self.set_link(p, q);
                        self.set_info(p, CS_TOKEN_FLAG + FROZEN_CR);
                        self.align_state = -1000000;
                    }
                    ABSORBING => {
                        self.print("text");
                        self.set_info(p, RIGHT_BRACE_TOKEN + b'}' as i32);
                    }
                    _ => {} // there are no other cases
                }
                self.ins_list(p);
                self.print(" of ");
                self.sprint_cs(self.warning_index);
                self.help(&[
                    "I suspect you have forgotten a `}', causing me",
                    "to read past where you wanted me to stop.",
                    "I'll try to recover; but if the error is serious,",
                    "you'd better type `E' or `X' now and fix your file.",
                ]);
                self.error();
            } else {
                self.print_err("Incomplete ");
                self.print_cmd_chr(IF_TEST, self.cur_if);
                self.print("; all text was ignored after line ");
                self.print_int(self.skip_line);
                self.help(&[
                    "A forbidden control sequence occurred in skipped text.",
                    "This kind of error happens when you say `\\if...' and forget",
                    "the matching `\\fi'. I've inserted a `\\fi'; this might work.",
                ]);
                if self.cur_cs != 0 {
                    self.cur_cs = 0;
                } else {
                    self.help_line[2] = "The file ended while I was skipping conditional text.";
                }
                self.cur_tok = CS_TOKEN_FLAG + FROZEN_FI;
                self.ins_error();
            }
            self.deletions_allowed = true;
        }
    }

    /// §341 `get_next`: sets `cur_cmd`, `cur_chr`, `cur_cs` to the next
    /// token, running the catcode state machine of §343–§356 on file
    /// input and reading token lists per §357.
    /// Example: input `\par x` -> `cur_cs=par_loc`, then `letter`/`x`.
    pub fn get_next(&mut self) {
        'restart: loop {
            self.cur_cs = 0;
            if self.cur_input.state_field != TOKEN_LIST {
                // §343 Input from external file, goto restart if no input found
                'switch: loop {
                    if self.cur_input.loc_field <= self.cur_input.limit_field {
                        // current line not yet finished
                        self.cur_chr = self.buffer[self.cur_input.loc_field];
                        self.cur_input.loc_field += 1;
                        'reswitch: loop {
                            self.cur_cmd = self.cat_code(self.cur_chr);
                            // §344 Change state if necessary, and goto switch if the
                            // current character should be ignored, or goto reswitch
                            // if the current character changes to another
                            let state = self.cur_input.state_field;
                            let cmd = self.cur_cmd;
                            match cmd {
                                IGNORE => continue 'switch,                      // §345
                                SPACER if state != MID_LINE => continue 'switch, // §345
                                ESCAPE => {
                                    // §354 Scan a control sequence and set
                                    // state:=skip_blanks or mid_line
                                    self.scan_control_sequence();
                                }
                                ACTIVE_CHAR => {
                                    // §353 Process an active-character control
                                    // sequence and set state:=mid_line
                                    self.cur_cs = self.cur_chr + ACTIVE_BASE;
                                    self.cur_cmd = self.eq_type(self.cur_cs);
                                    self.cur_chr = self.equiv(self.cur_cs);
                                    self.cur_input.state_field = MID_LINE;
                                    if self.cur_cmd >= OUTER_CALL {
                                        self.check_outer_validity();
                                    }
                                }
                                SUP_MARK => {
                                    // §352 If this sup_mark starts an expanded character
                                    // like ^^A or ^^df, then goto reswitch, otherwise set
                                    // state:=mid_line
                                    let loc = self.cur_input.loc_field;
                                    if self.cur_chr == self.buffer[loc]
                                        && loc < self.cur_input.limit_field
                                    {
                                        let c = self.buffer[loc + 1];
                                        if c < 0o200 {
                                            // yes we have an expanded char
                                            self.cur_input.loc_field = loc + 2;
                                            if is_hex(c)
                                                && self.cur_input.loc_field
                                                    <= self.cur_input.limit_field
                                            {
                                                let cc = self.buffer[self.cur_input.loc_field];
                                                if is_hex(cc) {
                                                    self.cur_input.loc_field += 1;
                                                    self.cur_chr = hex_value(c, cc);
                                                    continue 'reswitch;
                                                }
                                            }
                                            if c < 0o100 {
                                                self.cur_chr = c + 0o100;
                                            } else {
                                                self.cur_chr = c - 0o100;
                                            }
                                            continue 'reswitch;
                                        }
                                    }
                                    self.cur_input.state_field = MID_LINE;
                                }
                                INVALID_CHAR => {
                                    // §346 Decry the invalid character and goto restart
                                    self.print_err("Text line contains an invalid character");
                                    self.help(&[
                                        "A funny symbol that I can't read has just been input.",
                                        "Continue, and I'll forget that it ever happened.",
                                    ]);
                                    self.deletions_allowed = false;
                                    self.error();
                                    self.deletions_allowed = true;
                                    continue 'restart;
                                }
                                // §347 Handle situations involving spaces, braces,
                                // changes of state
                                SPACER => {
                                    // mid_line+spacer: §349 Enter skip_blanks state, emit a space
                                    self.cur_input.state_field = SKIP_BLANKS;
                                    self.cur_chr = b' ' as i32;
                                }
                                CAR_RET => {
                                    if state == MID_LINE {
                                        // §348 Finish line, emit a space
                                        self.cur_input.loc_field = self.cur_input.limit_field + 1;
                                        self.cur_cmd = SPACER;
                                        self.cur_chr = b' ' as i32;
                                    } else if state == SKIP_BLANKS {
                                        // §350 Finish line, goto switch
                                        self.cur_input.loc_field = self.cur_input.limit_field + 1;
                                        continue 'switch;
                                    } else {
                                        // new_line: §351 Finish line, emit a \par
                                        self.cur_input.loc_field = self.cur_input.limit_field + 1;
                                        self.cur_cs = self.par_loc;
                                        self.cur_cmd = self.eq_type(self.cur_cs);
                                        self.cur_chr = self.equiv(self.cur_cs);
                                        if self.cur_cmd >= OUTER_CALL {
                                            self.check_outer_validity();
                                        }
                                    }
                                }
                                COMMENT => {
                                    // §350 Finish line, goto switch
                                    self.cur_input.loc_field = self.cur_input.limit_field + 1;
                                    continue 'switch;
                                }
                                LEFT_BRACE => {
                                    if state != MID_LINE {
                                        self.cur_input.state_field = MID_LINE;
                                    }
                                    self.align_state += 1;
                                }
                                RIGHT_BRACE => {
                                    if state != MID_LINE {
                                        self.cur_input.state_field = MID_LINE;
                                    }
                                    self.align_state -= 1;
                                }
                                MATH_SHIFT | TAB_MARK | MAC_PARAM | SUB_MARK | LETTER
                                | OTHER_CHAR => {
                                    // add_delims_to(skip_blanks), add_delims_to(new_line)
                                    self.cur_input.state_field = MID_LINE;
                                }
                                _ => {}
                            }
                            break 'switch;
                        }
                    } else {
                        self.cur_input.state_field = NEW_LINE;
                        // §360 Move to next line of file, or goto restart if there is
                        // no next line, or return if a \read line has finished
                        if self.cur_input.name_field > 17 {
                            // §362 Read next line of file into buffer, or goto restart
                            // if the file has ended
                            self.line += 1;
                            self.first = self.cur_input.start_field;
                            if !self.force_eof {
                                // etex.ch: pseudo files (name 18, 19) and \everyeof
                                let got_line = if self.cur_input.name_field <= 19 {
                                    self.pseudo_input()
                                } else {
                                    self.input_ln(InFile::Input(self.cur_input.index_field), true)
                                };
                                if got_line {
                                    self.firm_up_the_line(); // this sets limit
                                } else if self.every_eof() != NULL
                                    && !self.eof_seen[self.cur_input.index_field]
                                {
                                    self.cur_input.limit_field = self.first - 1;
                                    self.eof_seen[self.cur_input.index_field] = true; // fake one empty line
                                    self.begin_token_list(self.every_eof(), EVERY_EOF_TEXT);
                                    continue 'restart;
                                } else {
                                    self.force_eof = true;
                                }
                            }
                            if self.force_eof {
                                if self.tracing_nesting() > 0
                                    && (self.grp_stack[self.in_open] != self.cur_boundary
                                        || self.if_stack[self.in_open] != self.cond_ptr)
                                {
                                    // give warning for some unfinished groups and/or conditionals
                                    self.file_warning();
                                }
                                if self.cur_input.name_field >= 19 {
                                    self.print_char(b')' as i32);
                                    self.open_parens -= 1;
                                    self.update_terminal(); // show user that file has been read
                                }
                                self.force_eof = false;
                                self.end_file_reading(); // resume previous level
                                self.check_outer_validity();
                                continue 'restart;
                            }
                            if self.end_line_char_inactive() {
                                self.cur_input.limit_field -= 1;
                            } else {
                                self.buffer[self.cur_input.limit_field] = self.end_line_char();
                            }
                            self.first = self.cur_input.limit_field + 1;
                            self.cur_input.loc_field = self.cur_input.start_field; // ready to read
                        } else {
                            if !self.terminal_input() {
                                // \read line has ended
                                self.cur_cmd = 0;
                                self.cur_chr = 0;
                                return;
                            }
                            if self.input_ptr > 0 {
                                // text was inserted during error recovery
                                self.end_file_reading();
                                continue 'restart; // resume previous level
                            }
                            if self.selector < LOG_ONLY {
                                self.open_log_file();
                            }
                            if self.interaction > NONSTOP_MODE {
                                if self.end_line_char_inactive() {
                                    self.cur_input.limit_field += 1;
                                }
                                if self.cur_input.limit_field == self.cur_input.start_field {
                                    // previous line was empty
                                    self.print_nl("(Please type a command or say `\\end')");
                                }
                                self.print_ln();
                                self.first = self.cur_input.start_field;
                                self.prompt_input("*"); // input on-line into buffer
                                self.cur_input.limit_field = self.last;
                                if self.end_line_char_inactive() {
                                    self.cur_input.limit_field -= 1;
                                } else {
                                    self.buffer[self.cur_input.limit_field] = self.end_line_char();
                                }
                                self.first = self.cur_input.limit_field + 1;
                                self.cur_input.loc_field = self.cur_input.start_field;
                            } else {
                                self.fatal_error("*** (job aborted, no legal \\end found)");
                                // nonstop mode, which is intended for overnight batch
                                // processing, never waits for on-line input
                            }
                        }
                        self.check_interrupt();
                        continue 'switch;
                    }
                }
            } else {
                // §357 Input from token list, goto restart if end of list or if a
                // parameter needs to be expanded
                if self.cur_input.loc_field != NULL {
                    // list not exhausted
                    let t = self.info(self.cur_input.loc_field);
                    self.cur_input.loc_field = self.link(self.cur_input.loc_field); // move to next
                    if t >= CS_TOKEN_FLAG {
                        // a control sequence token
                        self.cur_cs = t - CS_TOKEN_FLAG;
                        self.cur_cmd = self.eq_type(self.cur_cs);
                        self.cur_chr = self.equiv(self.cur_cs);
                        if self.cur_cmd >= OUTER_CALL {
                            if self.cur_cmd == DONT_EXPAND {
                                // §358 Get the next token, suppressing expansion
                                self.cur_cs = self.info(self.cur_input.loc_field) - CS_TOKEN_FLAG;
                                self.cur_input.loc_field = NULL;
                                self.cur_cmd = self.eq_type(self.cur_cs);
                                self.cur_chr = self.equiv(self.cur_cs);
                                if self.cur_cmd > MAX_COMMAND {
                                    self.cur_cmd = RELAX;
                                    self.cur_chr = NO_EXPAND_FLAG;
                                }
                            } else {
                                self.check_outer_validity();
                            }
                        }
                    } else {
                        self.cur_cmd = t / 0o400;
                        self.cur_chr = t % 0o400;
                        match self.cur_cmd {
                            LEFT_BRACE => self.align_state += 1,
                            RIGHT_BRACE => self.align_state -= 1,
                            OUT_PARAM => {
                                // §359 Insert macro parameter and goto restart
                                let p =
                                    self.param_stack[self.cur_input.limit_field + self.cur_chr - 1];
                                self.begin_token_list(p, PARAMETER);
                                continue 'restart;
                            }
                            _ => {}
                        }
                    }
                } else {
                    // we are done with this token list
                    self.end_token_list();
                    continue 'restart; // resume previous level
                }
            }
            // §342 If an alignment entry has just ended, take appropriate action
            if self.cur_cmd <= CAR_RET && self.cur_cmd >= TAB_MARK && self.align_state == 0 {
                // §789 Insert the <v_j> template and goto restart
                if self.scanner_status == ALIGNING || self.cur_align == NULL {
                    self.fatal_error("(interwoven alignment preambles are not allowed)");
                }
                self.cur_cmd = self.extra_info(self.cur_align);
                self.set_extra_info(self.cur_align, self.cur_chr);
                if self.cur_cmd == OMIT {
                    self.begin_token_list(OMIT_TEMPLATE, V_TEMPLATE);
                } else {
                    self.begin_token_list(self.v_part(self.cur_align), V_TEMPLATE);
                }
                self.align_state = 1000000;
                continue 'restart;
            }
            return;
        }
    }

    /// §363 `firm_up_the_line`: sets `limit`; with `\pausing>0` shows the
    /// line and lets the user replace it.
    /// Example: `\pausing=1` -> prints the line and `=>`.
    pub fn firm_up_the_line(&mut self) {
        self.cur_input.limit_field = self.last;
        if self.pausing() > 0 && self.interaction > NONSTOP_MODE {
            self.print_ln();
            if self.cur_input.start_field < self.cur_input.limit_field {
                for k in self.cur_input.start_field..self.cur_input.limit_field {
                    self.print(self.buffer[k]);
                }
            }
            self.first = self.cur_input.limit_field;
            self.prompt_input("=>"); // wait for user response
            if self.last > self.first {
                for k in self.first..self.last {
                    // move line down in buffer
                    self.buffer[k + self.cur_input.start_field - self.first] = self.buffer[k];
                }
                self.cur_input.limit_field = self.cur_input.start_field + self.last - self.first;
            }
        }
    }

    /// §365 `get_token`: sets `cur_cmd`, `cur_chr`, `cur_tok` (new control
    /// sequences may be defined here).
    /// Example: `x` (letter) -> `cur_tok = letter*256 + 'x'`.
    pub fn get_token(&mut self) {
        self.no_new_control_sequence = false;
        self.get_next();
        self.no_new_control_sequence = true;
        if self.cur_cs == 0 {
            self.cur_tok = (self.cur_cmd * 0o400) + self.cur_chr;
        } else {
            self.cur_tok = CS_TOKEN_FLAG + self.cur_cs;
        }
    }

    /// §360 `end_line_char_inactive`: is `\endlinechar` outside `0..255`?
    #[inline]
    pub fn end_line_char_inactive(&self) -> bool {
        self.end_line_char() < 0 || self.end_line_char() > 255
    }

    /// §354 Scan a control sequence and set `state:=skip_blanks` or
    /// `mid_line` (with §355/§356 for `^^` codes and multiletter names);
    /// ends at label `found` of §354.
    fn scan_control_sequence(&mut self) {
        if self.cur_input.loc_field > self.cur_input.limit_field {
            self.cur_cs = NULL_CS; // state is irrelevant in this case
        } else {
            'start_cs: loop {
                let mut k = self.cur_input.loc_field;
                self.cur_chr = self.buffer[k];
                let mut cat = self.cat_code(self.cur_chr);
                k += 1;
                if cat == LETTER || cat == SPACER {
                    self.cur_input.state_field = SKIP_BLANKS;
                } else {
                    self.cur_input.state_field = MID_LINE;
                }
                if cat == LETTER && k <= self.cur_input.limit_field {
                    // §356 Scan ahead in the buffer until finding a nonletter; ...
                    loop {
                        self.cur_chr = self.buffer[k];
                        cat = self.cat_code(self.cur_chr);
                        k += 1;
                        if cat != LETTER || k > self.cur_input.limit_field {
                            break;
                        }
                    }
                    if self.reduce_expanded_code(k, cat) {
                        continue 'start_cs;
                    }
                    if cat != LETTER {
                        k -= 1; // now k points to first nonletter
                    }
                    if k > self.cur_input.loc_field + 1 {
                        // multiletter control sequence has been scanned
                        self.cur_cs =
                            self.id_lookup(self.cur_input.loc_field, k - self.cur_input.loc_field);
                        self.cur_input.loc_field = k;
                        break 'start_cs; // goto found
                    }
                } else if self.reduce_expanded_code(k, cat) {
                    continue 'start_cs;
                }
                self.cur_cs = SINGLE_BASE + self.buffer[self.cur_input.loc_field];
                self.cur_input.loc_field += 1;
                break;
            }
        }
        // found:
        self.cur_cmd = self.eq_type(self.cur_cs);
        self.cur_chr = self.equiv(self.cur_cs);
        if self.cur_cmd >= OUTER_CALL {
            self.check_outer_validity();
        }
    }

    /// §355 If an expanded code is present, reduce it and `goto start_cs`
    /// (returns `true` for the `goto`).
    /// Example: buffer `\^^41b` becomes `\Ab` and scanning restarts.
    fn reduce_expanded_code(&mut self, mut k: i32, cat: i32) -> bool {
        if self.buffer[k] == self.cur_chr && cat == SUP_MARK && k < self.cur_input.limit_field {
            let c = self.buffer[k + 1];
            if c < 0o200 {
                // yes, one is indeed present
                let mut d = 2;
                let mut cc = 0;
                if is_hex(c) && k + 2 <= self.cur_input.limit_field {
                    cc = self.buffer[k + 2];
                    if is_hex(cc) {
                        d += 1;
                    }
                }
                if d > 2 {
                    self.cur_chr = hex_value(c, cc);
                    self.buffer[k - 1] = self.cur_chr;
                } else if c < 0o100 {
                    self.buffer[k - 1] = c + 0o100;
                } else {
                    self.buffer[k - 1] = c - 0o100;
                }
                self.cur_input.limit_field -= d;
                self.first -= d;
                while k <= self.cur_input.limit_field {
                    self.buffer[k] = self.buffer[k + d];
                    k += 1;
                }
                return true;
            }
        }
        false
    }
}
