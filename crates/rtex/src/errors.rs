//! [6] Reporting errors (tex.web §72–§98).

use std::sync::atomic::Ordering;

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §73 `batch_mode`: omits all stops and omits terminal output
pub const BATCH_MODE: i32 = 0;
/// §73 `error_stop_mode`: stops at every opportunity to interact
pub const ERROR_STOP_MODE: i32 = 3;
/// §73 `nonstop_mode`: omits all stops
pub const NONSTOP_MODE: i32 = 1;
/// §73 `scroll_mode`: omits error stops
pub const SCROLL_MODE: i32 = 2;
/// §76 `error_message_issued`: `history` value when `error` has been called
pub const ERROR_MESSAGE_ISSUED: i32 = 2;
/// §76 `fatal_error_stop`: `history` value when termination was premature
pub const FATAL_ERROR_STOP: i32 = 3;
/// §76 `spotless`: `history` value when nothing has been amiss yet
pub const SPOTLESS: i32 = 0;
/// §76 `warning_issued`: `history` value when `begin_diagnostic` has been called
pub const WARNING_ISSUED: i32 = 1;

/// §6, §81 the non-local `goto end_of_TEX` / `goto final_end`.
///
/// tex.web leaves every active procedure with a Pascal `goto` to the outer
/// block. rtex unwinds with `std::panic::panic_any(JumpOut(label))`;
/// `main_program::tex_main` (§1332) catches it and continues at the label.
/// Example: `jump_out` -> `JumpOut(END_OF_TEX)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JumpOut(pub i32);

/// §6 `end_of_TEX`: go here to close files and terminate gracefully.
pub const END_OF_TEX: i32 = 9998;
/// §6 `final_end`: this label marks the ending of the program.
pub const FINAL_END: i32 = 9999;

impl Globals {
    /// rtex helper (not in tex.web): stops TeX with a fatal error naming
    /// the etex.web section `sec` whose code has not been ported yet
    /// (etex.web §1–§1378 are tex.web's sections); goes through
    /// `fatal_error` (§93) once the log can be written.
    /// Example: `unported(1029)` -> `! Emergency stop.` … `(§1029)`.
    pub fn unported(&mut self, sec: u32) -> ! {
        thread_local!(static IN_UNPORTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
        if IN_UNPORTED.with(|f| f.replace(true)) {
            // reporting itself reached unported code: stop without printing
            self.update_terminal();
            eprintln!("! rtex: etex.web §{sec} has not been ported yet.");
            self.history = FATAL_ERROR_STOP;
            std::panic::panic_any(JumpOut(FINAL_END));
        }
        let msg: &'static str = Box::leak(
            format!("rtex has not ported this part of etex.web yet (§{sec}).").into_boxed_str(),
        );
        self.fatal_error(msg)
    }

    /// §73 `print_err(#)`: starts an error message with `! `.
    /// Example: `print_err("Missing number")` -> `\n! Missing number`.
    pub fn print_err(&mut self, s: impl Into<PStr>) {
        // if interaction=error_stop_mode then wake_up_terminal (do_nothing)
        self.print_nl("! ");
        self.begin_error_record(); // host: the message follows
        self.print(s);
    }

    /// §79 `help0`…`help6`: `lines` in WEB order, so `help2(A)(B)` is
    /// `help(&["A", "B"])`, giving `help_line[1]=A`, `help_line[0]=B`.
    /// Example: `help(&[])` is `help0` (`help_ptr:=0`).
    pub fn help(&mut self, lines: &[&'static str]) {
        if lines.len() > 6 {
            self.confusion("help");
        }
        let n = lines.len();
        self.help_ptr = n as i32;
        for (i, l) in lines.iter().enumerate() {
            self.help_line[n - 1 - i] = l;
        }
    }

    /// §81 `jump_out`: `goto end_of_TEX`.
    /// Example: after `succumb` -> unwinds to `tex_main`.
    pub fn jump_out(&mut self) -> ! {
        std::panic::panic_any(JumpOut(END_OF_TEX))
    }

    /// §82 `error`: completes the job of error reporting.
    /// Example: `print_err("x"); help(&[..]); error()` -> context + help.
    pub fn error(&mut self) {
        self.end_error_record(true); // host: message, help and position
        if self.history < ERROR_MESSAGE_ISSUED {
            self.history = ERROR_MESSAGE_ISSUED;
        }
        self.print_char(b'.' as i32);
        self.show_context();
        if self.interaction == ERROR_STOP_MODE {
            // §83 Get user's advice and return
            loop {
                // continue:
                if self.interaction != ERROR_STOP_MODE {
                    return;
                }
                self.clear_for_error_prompt();
                self.prompt_input("? ");
                if self.last == self.first {
                    return;
                }
                let mut c = self.buffer[self.first];
                if c >= b'a' as i32 {
                    c = c + b'A' as i32 - b'a' as i32; // convert to uppercase
                }
                // §84 Interpret code c and return if done
                match c as u8 {
                    b'0'..=b'9' if self.deletions_allowed => {
                        // §88 Delete c-"0" tokens and goto continue
                        let s1 = self.cur_tok;
                        let s2 = self.cur_cmd;
                        let s3 = self.cur_chr;
                        let s4 = self.align_state;
                        self.align_state = 1000000;
                        self.ok_to_interrupt = false;
                        if self.last > self.first + 1
                            && self.buffer[self.first + 1] >= b'0' as i32
                            && self.buffer[self.first + 1] <= b'9' as i32
                        {
                            c = c * 10 + self.buffer[self.first + 1] - b'0' as i32 * 11;
                        } else {
                            c -= b'0' as i32;
                        }
                        while c > 0 {
                            self.get_token(); // one-level recursive call of error is possible
                            c -= 1;
                        }
                        self.cur_tok = s1;
                        self.cur_cmd = s2;
                        self.cur_chr = s3;
                        self.align_state = s4;
                        self.ok_to_interrupt = true;
                        self.help(&[
                            "I have just deleted some text, as you asked.",
                            "You can now delete more, or insert, or whatever.",
                        ]);
                        self.show_context();
                        continue;
                    }
                    #[cfg(feature = "debug")]
                    b'D' => {
                        self.debug_help();
                        continue;
                    }
                    b'E' => {
                        if self.base_ptr > 0 && self.input_stack[self.base_ptr].name_field >= 256 {
                            self.print_nl("You want to edit file ");
                            self.slow_print(self.input_stack[self.base_ptr].name_field);
                            self.print(" at line ");
                            self.print_int(self.line);
                            self.interaction = SCROLL_MODE;
                            self.jump_out();
                        }
                    }
                    b'H' => {
                        // §89 Print the help information and goto continue
                        if self.use_err_help {
                            self.give_err_help();
                            self.use_err_help = false;
                        } else {
                            if self.help_ptr == 0 {
                                self.help(&[
                                    "Sorry, I don't know how to help in this situation.",
                                    "Maybe you should try asking a human?",
                                ]);
                            }
                            loop {
                                self.help_ptr -= 1;
                                self.print(self.help_line[self.help_ptr as usize]);
                                self.print_ln();
                                if self.help_ptr == 0 {
                                    break;
                                }
                            }
                        }
                        self.help(&[
                            "Sorry, I already gave what help I could...",
                            "Maybe you should try asking a human?",
                            "An error might have occurred before I noticed any problems.",
                            "``If all else fails, read the instructions.''",
                        ]);
                        continue;
                    }
                    b'I' => {
                        // §87 Introduce new material from the terminal and return
                        self.begin_file_reading(); // enter a new syntactic level for terminal input
                        if self.last > self.first + 1 {
                            self.cur_input.loc_field = self.first + 1;
                            self.buffer[self.first] = b' ' as i32;
                        } else {
                            self.prompt_input("insert>");
                            self.cur_input.loc_field = self.first;
                        }
                        self.first = self.last;
                        self.cur_input.limit_field = self.last - 1; // no end_line_char ends this line
                        return;
                    }
                    b'Q' | b'R' | b'S' => {
                        // §86 Change the interaction level and return
                        self.error_count = 0;
                        self.interaction = BATCH_MODE + c - b'Q' as i32;
                        self.print("OK, entering ");
                        match c as u8 {
                            b'Q' => {
                                self.print_esc("batchmode");
                                self.selector -= 1;
                            }
                            b'R' => self.print_esc("nonstopmode"),
                            _ => self.print_esc("scrollmode"),
                        }
                        self.print("...");
                        self.print_ln();
                        self.update_terminal();
                        return;
                    }
                    b'X' => {
                        self.interaction = SCROLL_MODE;
                        self.jump_out();
                    }
                    _ => {}
                }
                // §85 Print the menu of available options
                self.print("Type <return> to proceed, S to scroll future error messages,");
                self.print_nl("R to run without stopping, Q to run quietly,");
                self.print_nl("I to insert something, ");
                if self.base_ptr > 0 && self.input_stack[self.base_ptr].name_field >= 256 {
                    self.print("E to edit your file,");
                }
                if self.deletions_allowed {
                    self.print_nl("1 or ... or 9 to ignore the next 1 to 9 tokens of input,");
                }
                self.print_nl("H for help, X to quit.");
            }
        }
        self.error_count += 1;
        if self.error_count == 100 {
            self.print_nl("(That makes 100 errors; please try again.)");
            self.history = FATAL_ERROR_STOP;
            self.jump_out();
        }
        // §90 Put help message on the transcript file
        if self.interaction > BATCH_MODE {
            self.selector -= 1; // avoid terminal output
        }
        if self.use_err_help {
            self.print_ln();
            self.give_err_help();
        } else {
            while self.help_ptr > 0 {
                self.help_ptr -= 1;
                self.print_nl(self.help_line[self.help_ptr as usize]);
            }
        }
        self.print_ln();
        if self.interaction > BATCH_MODE {
            self.selector += 1; // re-enable terminal output
        }
        self.print_ln();
    }

    /// §91 `int_error`: an error message ending with a parenthesized integer.
    /// Example: `int_error(300)` -> `… (300).`
    pub fn int_error(&mut self, n: i32) {
        self.print(" (");
        self.print_int(n);
        self.print_char(b')' as i32);
        self.error();
    }

    /// §92 `normalize_selector`: puts the print selector in a known state.
    /// Example: log open, `batch_mode` -> `selector=log_only`.
    pub fn normalize_selector(&mut self) {
        if self.log_opened {
            self.selector = TERM_AND_LOG;
        } else {
            self.selector = TERM_ONLY;
        }
        if self.job_name == 0 {
            self.open_log_file();
        }
        if self.interaction == BATCH_MODE {
            self.selector -= 1;
        }
    }

    /// §93 `succumb`: prints TeX's last words before dying; used by
    /// `fatal_error`, `overflow`, `confusion` and §1304.
    /// Example: `\dump` inside a group -> error, `history=fatal_error_stop`.
    pub fn succumb(&mut self) -> ! {
        if self.interaction == ERROR_STOP_MODE {
            self.interaction = SCROLL_MODE; // no more interaction
        }
        if self.log_opened {
            self.error();
        }
        #[cfg(feature = "debug")]
        if self.interaction > BATCH_MODE {
            self.debug_help();
        }
        self.history = FATAL_ERROR_STOP;
        self.jump_out(); // irrecoverable error
    }

    /// §93 `fatal_error`: prints `s`, and that's it.
    /// Example: `fatal_error("*** (job aborted, no legal \end found)")`.
    pub fn fatal_error(&mut self, s: &'static str) -> ! {
        self.normalize_selector();
        self.print_err("Emergency stop");
        self.help(&[s]);
        self.succumb();
    }

    /// §94 `overflow`: stop due to finiteness.
    /// Example: `overflow("main memory size", 30001)`.
    pub fn overflow(&mut self, s: &'static str, n: i32) -> ! {
        self.normalize_selector();
        self.print_err("TeX capacity exceeded, sorry [");
        self.print(s);
        self.print_char(b'=' as i32);
        self.print_int(n);
        self.print_char(b']' as i32);
        self.help(&[
            "If you really absolutely need more capacity,",
            "you can ask a wizard to enlarge me.",
        ]);
        self.succumb();
    }

    /// §95 `confusion`: consistency check violated; `s` tells where.
    /// Example: `confusion("display")`.
    pub fn confusion(&mut self, s: &'static str) -> ! {
        self.normalize_selector();
        if self.history < ERROR_MESSAGE_ISSUED {
            self.print_err("This can't happen (");
            self.print(s);
            self.print_char(b')' as i32);
            self.help(&["I'm broken. Please show this to someone who can fix can fix"]);
        } else {
            self.print_err("I can't go on meeting you like this");
            self.help(&[
                "One of your faux pas seems to have wounded me deeply...",
                "in fact, I'm barely conscious. Please fix it and try again.",
            ]);
        }
        self.succumb();
    }

    /// §96 `check_interrupt`: pause if the user has interrupted.
    /// System-dependent: a raised `interrupt_signal` of the host is the
    /// interrupt (`interrupt:=1`, the signal is lowered); §98 then reports
    /// `Interruption` as for a user's.
    /// Example: signal raised in an endless macro loop -> `! Interruption.`
    #[inline]
    pub fn check_interrupt(&mut self) {
        if let Some(s) = &self.interrupt_signal {
            // a plain load first: the signal is almost never raised
            if s.load(Ordering::Relaxed) && s.swap(false, Ordering::Relaxed) {
                self.interrupt = 1;
            }
        }
        if self.interrupt != 0 {
            self.pause_for_instructions();
        }
    }

    /// §98 `pause_for_instructions`: the user has interrupted TeX.
    /// Example: `interrupt=1` -> `! Interruption.`
    pub fn pause_for_instructions(&mut self) {
        if self.ok_to_interrupt {
            self.interaction = ERROR_STOP_MODE;
            if self.selector == LOG_ONLY || self.selector == NO_PRINT {
                self.selector += 1;
            }
            self.print_err("Interruption");
            self.help(&[
                "You rang?",
                "Try to insert an instruction for me (e.g., `I\\showlists'),",
                "unless you just want to quit by typing `X'.",
            ]);
            self.deletions_allowed = false;
            self.error();
            self.deletions_allowed = true;
            self.interrupt = 0;
        }
    }
}
