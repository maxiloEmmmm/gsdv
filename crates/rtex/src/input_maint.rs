//! [23] Maintaining the input stacks (tex.web §321–§331).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §323 `begin_token_list`: starts a new level of token-list input
    /// for list `p` of type `t`.
    /// Example: `begin_token_list(every_par(), every_par_text)`.
    pub fn begin_token_list(&mut self, p: i32, t: i32) {
        self.push_input();
        self.cur_input.state_field = TOKEN_LIST;
        self.cur_input.start_field = p;
        self.cur_input.index_field = t;
        if t >= MACRO {
            // the token list starts with a reference count
            self.add_token_ref(p);
            if t == MACRO {
                self.cur_input.limit_field = self.param_ptr; // param_start:=param_ptr
            } else {
                self.cur_input.loc_field = self.link(p);
                if self.tracing_macros() > 1 {
                    self.begin_diagnostic();
                    self.print_nl("");
                    match t {
                        MARK_TEXT => self.print_esc("mark"),
                        WRITE_TEXT => self.print_esc("write"),
                        _ => self.print_cmd_chr(ASSIGN_TOKS, t - OUTPUT_TEXT + OUTPUT_ROUTINE_LOC),
                    }
                    self.print("->");
                    self.token_show(p);
                    self.end_diagnostic(false);
                }
            }
        } else {
            self.cur_input.loc_field = p;
        }
    }

    /// §324 `end_token_list`: leave a token-list input level.
    /// Example: at the end of a macro body its parameters are flushed.
    pub fn end_token_list(&mut self) {
        if self.cur_input.index_field >= BACKED_UP {
            // token list to be deleted
            if self.cur_input.index_field <= INSERTED {
                self.flush_list(self.cur_input.start_field);
            } else {
                self.delete_token_ref(self.cur_input.start_field); // update reference count
                if self.cur_input.index_field == MACRO {
                    // parameters must be flushed
                    while self.param_ptr > self.cur_input.limit_field {
                        self.param_ptr -= 1;
                        self.flush_list(self.param_stack[self.param_ptr]);
                    }
                }
            }
        } else if self.cur_input.index_field == U_TEMPLATE {
            if self.align_state > 500000 {
                self.align_state = 0;
            } else {
                self.fatal_error("(interwoven alignment preambles are not allowed)");
            }
        }
        self.pop_input();
        self.check_interrupt();
    }

    /// §325 `back_input`: undoes one token of input (`cur_tok`).
    /// Example: after `get_token` read `x`, `back_input` makes it unread.
    pub fn back_input(&mut self) {
        while self.cur_input.state_field == TOKEN_LIST
            && self.cur_input.loc_field == NULL
            && self.cur_input.index_field != V_TEMPLATE
        {
            self.end_token_list(); // conserve stack space
        }
        let p = self.get_avail();
        self.set_info(p, self.cur_tok);
        if self.cur_tok < RIGHT_BRACE_LIMIT {
            if self.cur_tok < LEFT_BRACE_LIMIT {
                self.align_state -= 1;
            } else {
                self.align_state += 1;
            }
        }
        self.push_input();
        self.cur_input.state_field = TOKEN_LIST;
        self.cur_input.start_field = p;
        self.cur_input.index_field = BACKED_UP;
        self.cur_input.loc_field = p; // that was back_list(p), without procedure overhead
    }

    /// §327 `back_error`: back up one token and call `error`.
    /// Example: `Missing number` errors re-read the offending token.
    pub fn back_error(&mut self) {
        self.ok_to_interrupt = false;
        self.back_input();
        self.ok_to_interrupt = true;
        self.error();
    }

    /// §327 `ins_error`: back up one inserted token and call `error`.
    /// Example: `Missing $ inserted`.
    pub fn ins_error(&mut self) {
        self.ok_to_interrupt = false;
        self.back_input();
        self.cur_input.index_field = INSERTED;
        self.ok_to_interrupt = true;
        self.error();
    }

    /// §328 `begin_file_reading`: starts a new level of input for lines of
    /// characters (`name=0` means terminal until the caller sets it).
    /// Example: `\input` calls this before opening the file.
    pub fn begin_file_reading(&mut self) {
        if self.in_open == MAX_IN_OPEN {
            self.overflow("text input levels", MAX_IN_OPEN);
        }
        if self.first == BUF_SIZE {
            self.overflow("buffer size", BUF_SIZE);
        }
        self.in_open += 1;
        self.push_input();
        self.cur_input.index_field = self.in_open;
        // etex.ch §328
        self.eof_seen[self.cur_input.index_field] = false;
        self.grp_stack[self.cur_input.index_field] = self.cur_boundary;
        self.if_stack[self.cur_input.index_field] = self.cond_ptr;
        self.line_stack[self.cur_input.index_field] = self.line;
        self.cur_input.start_field = self.first;
        self.cur_input.state_field = MID_LINE;
        self.cur_input.name_field = 0; // terminal_input is now true
    }

    /// §329 `end_file_reading`: downdates the variables when a level of
    /// line input ends. Example: at end of an `\input` file.
    pub fn end_file_reading(&mut self) {
        self.first = self.cur_input.start_field;
        self.line = self.line_stack[self.cur_input.index_field];
        if self.cur_input.name_field == 18 || self.cur_input.name_field == 19 {
            self.pseudo_close(); // etex.ch
        } else if self.cur_input.name_field > 17 {
            let i = self.cur_input.index_field;
            self.fs.a_close(&mut self.input_file[i]); // forget it
        }
        self.pop_input();
        self.in_open -= 1;
    }

    /// §330 `clear_for_error_prompt`: removes completed terminal levels
    /// before an interactive error prompt.
    pub fn clear_for_error_prompt(&mut self) {
        while self.cur_input.state_field != TOKEN_LIST
            && self.terminal_input()
            && self.input_ptr > 0
            && self.cur_input.loc_field > self.cur_input.limit_field
        {
            self.end_file_reading();
        }
        self.print_ln(); // clear_terminal: nothing to clear
    }

    /// §321 `push_input`: enter a new input level, save the old.
    #[inline]
    pub fn push_input(&mut self) {
        if self.input_ptr > self.max_in_stack {
            self.max_in_stack = self.input_ptr;
            if self.input_ptr == STACK_SIZE {
                self.overflow("input stack size", STACK_SIZE);
            }
        }
        self.input_stack[self.input_ptr] = self.cur_input; // stack the record
        self.input_ptr += 1;
    }

    /// §322 `pop_input`: leave an input level, re-enter the old.
    #[inline]
    pub fn pop_input(&mut self) {
        self.input_ptr -= 1;
        self.cur_input = self.input_stack[self.input_ptr];
    }

    /// §323 `back_list(#)==begin_token_list(#,backed_up)`: backs up a simple token list.
    #[inline]
    pub fn back_list(&mut self, p: i32) {
        self.begin_token_list(p, BACKED_UP);
    }

    /// §323 `ins_list(#)==begin_token_list(#,inserted)`: inserts a simple token list.
    #[inline]
    pub fn ins_list(&mut self, p: i32) {
        self.begin_token_list(p, INSERTED);
    }
}
