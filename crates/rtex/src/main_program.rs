//! [51] The main program (tex.web §1330–§1337).

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// Installs a panic hook that keeps the [`JumpOut`] unwinding (tex.web's
/// `goto end_of_TEX` / `goto final_end`) silent and reports anything else
/// as usual. Example: called once by `bin/rtex.rs` before `tex_main`.
pub fn install_jump_out_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if info.payload().downcast_ref::<JumpOut>().is_none() {
            default(info);
        }
    }));
}

impl Globals {
    /// Runs `body` and returns the label it jumped to with `JumpOut`, or
    /// `None` if it returned normally (§6, §81: where `goto end_of_TEX`
    /// and `goto final_end` land). A host that calls `start_tex` and
    /// `main_control` itself catches them here.
    /// Example: `jump_out` -> `Some(9998)`.
    pub fn catch_jump(&mut self, body: impl FnOnce(&mut Globals)) -> Option<i32> {
        match catch_unwind(AssertUnwindSafe(|| body(self))) {
            Ok(()) => None,
            Err(e) => match e.downcast::<JumpOut>() {
                Ok(j) => Some(j.0),
                Err(e) => resume_unwind(e),
            },
        }
    }

    /// §1332 the main program: "TeX starts and ends here". `command_line`
    /// is the system-dependent first line of §37 (the words after `rtex`).
    /// Returns `history`. Example: `tex_main(Some(b"story".to_vec()))`.
    pub fn tex_main(&mut self, command_line: Option<Vec<u8>>) -> i32 {
        self.command_line = command_line;
        let jumped = self.catch_jump(|g| {
            g.start_tex();
            g.main_control(); // come to life
            g.final_cleanup(); // prepare for death
        });
        if jumped != Some(FINAL_END) {
            // end_of_TEX:
            let _ = self.catch_jump(|g| g.close_files_and_terminate());
        }
        // final_end:
        self.term_out.flush();
        self.ready_already = 0;
        self.history
    }

    /// §1332 from `start_here` up to `main_control` (§1337 included):
    /// initializes, reads the first line, loads the format and sets
    /// `history:=spotless`; `tex_main` then calls `main_control` and
    /// `final_cleanup`. `goto final_end` unwinds with `JumpOut(final_end)`.
    /// Example: first line `&latex story` -> format loaded, `story.tex` open.
    pub fn start_tex(&mut self) {
        self.history = FATAL_ERROR_STOP; // in case we quit during initialization
        self.t_open_out();
        if self.ready_already != 314159 {
            // §14, §111, §290, §522, §1249 Check the "constant" values for consistency
            self.bad = 0;
            if HALF_ERROR_LINE < 30 || HALF_ERROR_LINE > ERROR_LINE - 15 {
                self.bad = 1;
            }
            if MAX_PRINT_LINE < 60 {
                self.bad = 2;
            }
            if DVI_BUF_SIZE % 8 != 0 {
                self.bad = 3;
            }
            if MEM_BOT + 1100 > MEM_TOP {
                self.bad = 4;
            }
            if HASH_PRIME > HASH_SIZE {
                self.bad = 5;
            }
            if MAX_IN_OPEN >= 128 {
                self.bad = 6;
            }
            if MEM_TOP < 256 + 11 {
                self.bad = 7; // we will want null_list>255
            }
            if MEM_MIN != MEM_BOT || MEM_MAX != MEM_TOP {
                self.bad = 10; // INITEX
            }
            if MEM_MIN > MEM_BOT || MEM_MAX < MEM_TOP {
                self.bad = 10;
            }
            if MIN_QUARTERWORD > 0 || MAX_QUARTERWORD < 127 {
                self.bad = 11;
            }
            if MIN_HALFWORD > 0 || MAX_HALFWORD < 32767 {
                self.bad = 12;
            }
            if MIN_QUARTERWORD < MIN_HALFWORD || MAX_QUARTERWORD > MAX_HALFWORD {
                self.bad = 13;
            }
            if MEM_MIN < MIN_HALFWORD
                || MEM_MAX >= MAX_HALFWORD
                || MEM_BOT - MEM_MIN > MAX_HALFWORD + 1
            {
                self.bad = 14;
            }
            // web2c's tex.ch: font numbers may exceed max_quarterword;
            // max_font_max bounds them (tex.web: `font_max>max_quarterword`
            // is 15, `font_max>font_base+256` is 16)
            if MAX_FONT_MAX < MIN_HALFWORD || MAX_FONT_MAX > MAX_HALFWORD {
                self.bad = 15;
            }
            if FONT_MAX > FONT_BASE + MAX_FONT_MAX {
                self.bad = 16;
            }
            if SAVE_SIZE > MAX_HALFWORD || MAX_STRINGS > MAX_HALFWORD {
                self.bad = 17;
            }
            if BUF_SIZE > MAX_HALFWORD {
                self.bad = 18;
            }
            if MAX_QUARTERWORD - MIN_QUARTERWORD < 255 {
                self.bad = 19;
            }
            if CS_TOKEN_FLAG + UNDEFINED_CONTROL_SEQUENCE > MAX_HALFWORD {
                self.bad = 21;
            }
            if FORMAT_DEFAULT_LENGTH > FILE_NAME_SIZE {
                self.bad = 31;
            }
            if 2 * MAX_HALFWORD < MEM_TOP - MEM_MIN {
                self.bad = 41;
            }
            if self.bad > 0 {
                let msg = format!(
                    "Ouch---my internal constants have been clobbered!---case {}",
                    self.bad
                );
                self.wterm_ln(msg.as_bytes());
                std::panic::panic_any(JumpOut(FINAL_END));
            }
            self.initialize(); // set global variables to their starting values
            if !self.get_strings_started() {
                std::panic::panic_any(JumpOut(FINAL_END));
            }
            self.init_prim(); // call primitive for each primitive
            self.init_str_ptr = self.str_ptr;
            self.init_pool_ptr = self.pool_ptr;
            self.fix_date_and_time();
            self.ready_already = 314159;
        }
        // start_of_TEX: §55 Initialize the output routines
        self.selector = TERM_ONLY;
        self.tally = 0;
        self.term_offset = 0;
        self.file_offset = 0;
        // §61
        self.wterm(BANNER.as_bytes());
        if self.format_ident == 0 {
            self.wterm_ln(b" (no format preloaded)");
        } else {
            self.slow_print(self.format_ident);
            self.print_ln();
        }
        self.update_terminal();
        // §528
        self.job_name = 0;
        self.name_in_progress = false;
        self.log_opened = false;
        // §533
        self.output_file_name = 0;
        // §1337 Get the first line of input and prepare to start
        // §331 Initialize the input routines
        self.input_ptr = 0;
        self.max_in_stack = 0;
        self.in_open = 0;
        self.open_parens = 0;
        self.max_buf_stack = 0;
        self.grp_stack[0] = 0; // etex.ch
        self.if_stack[0] = NULL;
        self.param_ptr = 0;
        self.max_param_stack = 0;
        self.first = BUF_SIZE;
        loop {
            self.buffer[self.first] = 0;
            self.first -= 1;
            if self.first == 0 {
                break;
            }
        }
        self.scanner_status = NORMAL;
        self.warning_index = NULL;
        self.first = 1;
        self.cur_input.state_field = NEW_LINE;
        self.cur_input.start_field = 1;
        self.cur_input.index_field = 0;
        self.line = 0;
        self.cur_input.name_field = 0;
        self.force_eof = false;
        self.align_state = 1000000;
        if !self.init_terminal() {
            std::panic::panic_any(JumpOut(FINAL_END));
        }
        self.cur_input.limit_field = self.last;
        self.first = self.last + 1; // init_terminal has set loc and last
        // §1379 Enable eTeX, if requested (the init…tini part)
        if self.buffer[self.cur_input.loc_field] == b'*' as i32
            && self.format_ident == self.s(" (INITEX)")
        {
            self.no_new_control_sequence = false;
            self.generate_etex_primitives();
            self.cur_input.loc_field += 1;
            self.etex_mode = 1; // enter extended mode
            self.init_etex_extended_vars(); // §1548
        }
        if !self.no_new_control_sequence {
            // just entered extended mode?
            self.no_new_control_sequence = true;
        } else if self.format_ident == 0 || self.buffer[self.cur_input.loc_field] == b'&' as i32 {
            if self.format_ident != 0 {
                self.initialize(); // erase preloaded format
            }
            if !self.open_fmt_file() {
                std::panic::panic_any(JumpOut(FINAL_END));
            }
            if !self.load_fmt_file() {
                self.fs.w_close(&mut self.fmt_file);
                std::panic::panic_any(JumpOut(FINAL_END));
            }
            self.fs.w_close(&mut self.fmt_file);
            while self.cur_input.loc_field < self.cur_input.limit_field
                && self.buffer[self.cur_input.loc_field] == b' ' as i32
            {
                self.cur_input.loc_field += 1;
            }
        }
        if self.etex_ex() {
            self.wterm_ln(b"entering extended mode");
        }
        if self.end_line_char_inactive() {
            self.cur_input.limit_field -= 1;
        } else {
            self.buffer[self.cur_input.limit_field] = self.end_line_char();
        }
        self.fix_date_and_time();
        // §765 Compute the magic offset
        self.magic_offset = self.str_start[self.s(MATH_SPACING)] - 9 * ORD_NOAD;
        // §75 Initialize the print selector based on interaction
        if self.interaction == BATCH_MODE {
            self.selector = NO_PRINT;
        } else {
            self.selector = TERM_ONLY;
        }
        if self.cur_input.loc_field < self.cur_input.limit_field
            && self.cat_code(self.buffer[self.cur_input.loc_field]) != ESCAPE
        {
            self.start_input(); // \input assumed
        }
        self.history = SPOTLESS; // ready to go!
    }

    /// §1333 `close_files_and_terminate`: finishes the extensions, the
    /// statistics, the DVI file and the log.
    /// Example: no pages -> `No pages of output.` and `Transcript written on …`.
    pub fn close_files_and_terminate(&mut self) {
        // §1378 Finish the extensions
        for k in 0..=15 {
            if self.write_open[k as usize] {
                self.fs.a_close(&mut self.write_file[k]);
            }
        }
        self.set_new_line_char(-1);
        if self.tracing_stats() > 0 && self.log_opened {
            // §1334 Output statistics about this job
            let mut s = String::new();
            s.push_str(" \n");
            s.push_str("Here is how much of TeX's memory you used:\n");
            s.push_str(&format!(" {} string", self.str_ptr - self.init_str_ptr));
            if self.str_ptr != self.init_str_ptr + 1 {
                s.push('s');
            }
            s.push_str(&format!(" out of {}\n", MAX_STRINGS - self.init_str_ptr));
            s.push_str(&format!(
                " {} string characters out of {}\n",
                self.pool_ptr - self.init_pool_ptr,
                POOL_SIZE - self.init_pool_ptr
            ));
            s.push_str(&format!(
                " {} words of memory out of {}\n",
                self.lo_mem_max - MEM_MIN + self.mem_end - self.hi_mem_min + 2,
                self.mem_end + 1 - MEM_MIN
            ));
            s.push_str(&format!(
                " {} multiletter control sequences out of {}\n",
                self.cs_count, HASH_SIZE
            ));
            s.push_str(&format!(
                " {} words of font info for {} font",
                self.fmem_ptr,
                self.font_ptr - FONT_BASE
            ));
            if self.font_ptr != FONT_BASE + 1 {
                s.push('s');
            }
            s.push_str(&format!(
                ", out of {} for {}\n",
                FONT_MEM_SIZE,
                FONT_MAX - FONT_BASE
            ));
            s.push_str(&format!(" {} hyphenation exception", self.hyph_count));
            if self.hyph_count != 1 {
                s.push('s');
            }
            s.push_str(&format!(" out of {}\n", HYPH_SIZE));
            s.push_str(&format!(
                " {}i,{}n,{}p,{}b,{}s stack positions out of {}i,{}n,{}p,{}b,{}s\n",
                self.max_in_stack,
                self.max_nest_stack,
                self.max_param_stack,
                self.max_buf_stack + 1,
                self.max_save_stack + 6,
                STACK_SIZE,
                NEST_SIZE,
                PARAM_SIZE,
                BUF_SIZE,
                SAVE_SIZE
            ));
            self.wlog(s.as_bytes());
        }
        // §642 Finish the DVI file
        while self.cur_s > -1 {
            if self.cur_s > 0 {
                self.dvi_out(POP);
            } else {
                self.dvi_out(EOP);
                self.total_pages += 1;
            }
            self.cur_s -= 1;
        }
        if self.total_pages == 0 {
            self.print_nl("No pages of output.");
        } else {
            self.dvi_out(POST); // beginning of the postamble
            self.dvi_four(self.last_bop);
            self.last_bop = self.dvi_offset + self.dvi_ptr - 5; // post location
            self.dvi_four(25400000);
            self.dvi_four(473628672); // conversion ratio for sp
            self.prepare_mag();
            self.dvi_four(self.mag()); // magnification factor
            self.dvi_four(self.max_v);
            self.dvi_four(self.max_h);
            self.dvi_out(self.max_push / 256);
            self.dvi_out(self.max_push % 256);
            self.dvi_out((self.total_pages / 256) % 256);
            self.dvi_out(self.total_pages % 256);
            // §643 Output the font definitions for all fonts that were used
            while self.font_ptr > FONT_BASE {
                if self.font_used[self.font_ptr] {
                    self.dvi_font_def(self.font_ptr);
                }
                self.font_ptr -= 1;
            }
            self.dvi_out(POST_POST);
            self.dvi_four(self.last_bop);
            self.dvi_out(ID_BYTE);
            let mut k = 4 + ((DVI_BUF_SIZE - self.dvi_ptr) % 4); // the number of 223's
            while k > 0 {
                self.dvi_out(223);
                k -= 1;
            }
            // §599 Empty the last bytes out of dvi_buf
            if self.dvi_limit == self.half_buf {
                self.write_dvi(self.half_buf, DVI_BUF_SIZE - 1);
            }
            if self.dvi_ptr > 0 {
                self.write_dvi(0, self.dvi_ptr - 1);
            }
            self.print_nl("Output written on ");
            self.slow_print(self.output_file_name);
            self.print(" (");
            self.print_int(self.total_pages);
            self.print(" page");
            if self.total_pages != 1 {
                self.print_char(b's' as i32);
            }
            self.print(", ");
            self.print_int(self.dvi_offset + self.dvi_ptr);
            self.print(" bytes).");
            self.fs.b_close(&mut self.dvi_file);
        }
        if self.log_opened {
            self.wlog_cr();
            self.fs.a_close(&mut self.log_file);
            self.selector -= 2;
            if self.selector == TERM_ONLY {
                self.print_nl("Transcript written on ");
                self.slow_print(self.log_name);
                self.print_char(b'.' as i32);
            }
        }
    }

    /// §1335 `final_cleanup`: closes open files and groups at `\end` or
    /// `\dump`, reporting what was left open.
    /// Example: `{\end` -> `(\end occurred inside a group at level 1)`.
    pub fn final_cleanup(&mut self) {
        let mut c = self.cur_chr; // 0 for \end, 1 for \dump
        if c != 1 {
            self.set_new_line_char(-1);
        }
        if self.job_name == 0 {
            self.open_log_file();
        }
        while self.input_ptr > 0 {
            if self.cur_input.state_field == TOKEN_LIST {
                self.end_token_list();
            } else {
                self.end_file_reading();
            }
        }
        while self.open_parens > 0 {
            self.print(" )");
            self.open_parens -= 1;
        }
        if self.cur_level > LEVEL_ONE {
            self.print_nl("(");
            self.print_esc("end occurred ");
            self.print("inside a group at level ");
            self.print_int(self.cur_level - LEVEL_ONE);
            self.print_char(b')' as i32);
            if self.etex_ex() {
                self.show_save_groups(); // etex.ch
            }
        }
        while self.cond_ptr != NULL {
            self.print_nl("(");
            self.print_esc("end occurred ");
            self.print("when ");
            self.print_cmd_chr(IF_TEST, self.cur_if);
            if self.if_line != 0 {
                self.print(" on line ");
                self.print_int(self.if_line);
            }
            self.print(" was incomplete)");
            self.if_line = self.if_line_field(self.cond_ptr);
            self.cur_if = self.subtype(self.cond_ptr);
            self.temp_ptr = self.cond_ptr;
            self.cond_ptr = self.link(self.cond_ptr);
            self.free_node(self.temp_ptr, IF_NODE_SIZE);
        }
        if self.history != SPOTLESS
            && (self.history == WARNING_ISSUED || self.interaction < ERROR_STOP_MODE)
            && self.selector == TERM_AND_LOG
        {
            self.selector = TERM_ONLY;
            self.print_nl("(see the transcript file for additional information)");
            self.selector = TERM_AND_LOG;
        }
        if c == 1 {
            // INITEX
            c = TOP_MARK_CODE;
            while c <= SPLIT_BOT_MARK_CODE {
                if self.cur_mark[c as usize] != NULL {
                    self.delete_token_ref(self.cur_mark[c as usize]);
                }
                c += 1;
            }
            // etex.ch
            if self.sa_mark() != NULL && self.do_marks(DESTROY_MARKS, 0, self.sa_mark()) {
                self.set_sa_mark(NULL);
            }
            for c in LAST_BOX_CODE..=VSPLIT_CODE {
                self.flush_node_list(self.disc_ptr[c]);
            }
            if self.last_glue != MAX_HALFWORD {
                self.delete_glue_ref(self.last_glue);
            }
            self.store_fmt_file();
        }
    }

    /// §1336 `init_prim`: initialize all the primitives, in the order of
    /// the `Put each of TeX's primitives into the hash table` fragments.
    pub fn init_prim(&mut self) {
        self.no_new_control_sequence = false;
        self.first = 0; // etex.ch
        // §226
        self.primitive("lineskip", ASSIGN_GLUE, GLUE_BASE + LINE_SKIP_CODE);
        self.primitive("baselineskip", ASSIGN_GLUE, GLUE_BASE + BASELINE_SKIP_CODE);
        self.primitive("parskip", ASSIGN_GLUE, GLUE_BASE + PAR_SKIP_CODE);
        self.primitive(
            "abovedisplayskip",
            ASSIGN_GLUE,
            GLUE_BASE + ABOVE_DISPLAY_SKIP_CODE,
        );
        self.primitive(
            "belowdisplayskip",
            ASSIGN_GLUE,
            GLUE_BASE + BELOW_DISPLAY_SKIP_CODE,
        );
        self.primitive(
            "abovedisplayshortskip",
            ASSIGN_GLUE,
            GLUE_BASE + ABOVE_DISPLAY_SHORT_SKIP_CODE,
        );
        self.primitive(
            "belowdisplayshortskip",
            ASSIGN_GLUE,
            GLUE_BASE + BELOW_DISPLAY_SHORT_SKIP_CODE,
        );
        self.primitive("leftskip", ASSIGN_GLUE, GLUE_BASE + LEFT_SKIP_CODE);
        self.primitive("rightskip", ASSIGN_GLUE, GLUE_BASE + RIGHT_SKIP_CODE);
        self.primitive("topskip", ASSIGN_GLUE, GLUE_BASE + TOP_SKIP_CODE);
        self.primitive("splittopskip", ASSIGN_GLUE, GLUE_BASE + SPLIT_TOP_SKIP_CODE);
        self.primitive("tabskip", ASSIGN_GLUE, GLUE_BASE + TAB_SKIP_CODE);
        self.primitive("spaceskip", ASSIGN_GLUE, GLUE_BASE + SPACE_SKIP_CODE);
        self.primitive("xspaceskip", ASSIGN_GLUE, GLUE_BASE + XSPACE_SKIP_CODE);
        self.primitive("parfillskip", ASSIGN_GLUE, GLUE_BASE + PAR_FILL_SKIP_CODE);
        self.primitive("thinmuskip", ASSIGN_MU_GLUE, GLUE_BASE + THIN_MU_SKIP_CODE);
        self.primitive("medmuskip", ASSIGN_MU_GLUE, GLUE_BASE + MED_MU_SKIP_CODE);
        self.primitive(
            "thickmuskip",
            ASSIGN_MU_GLUE,
            GLUE_BASE + THICK_MU_SKIP_CODE,
        );
        // §230
        self.primitive("output", ASSIGN_TOKS, OUTPUT_ROUTINE_LOC);
        self.primitive("everypar", ASSIGN_TOKS, EVERY_PAR_LOC);
        self.primitive("everymath", ASSIGN_TOKS, EVERY_MATH_LOC);
        self.primitive("everydisplay", ASSIGN_TOKS, EVERY_DISPLAY_LOC);
        self.primitive("everyhbox", ASSIGN_TOKS, EVERY_HBOX_LOC);
        self.primitive("everyvbox", ASSIGN_TOKS, EVERY_VBOX_LOC);
        self.primitive("everyjob", ASSIGN_TOKS, EVERY_JOB_LOC);
        self.primitive("everycr", ASSIGN_TOKS, EVERY_CR_LOC);
        self.primitive("errhelp", ASSIGN_TOKS, ERR_HELP_LOC);
        // §238
        self.primitive("pretolerance", ASSIGN_INT, INT_BASE + PRETOLERANCE_CODE);
        self.primitive("tolerance", ASSIGN_INT, INT_BASE + TOLERANCE_CODE);
        self.primitive("linepenalty", ASSIGN_INT, INT_BASE + LINE_PENALTY_CODE);
        self.primitive("hyphenpenalty", ASSIGN_INT, INT_BASE + HYPHEN_PENALTY_CODE);
        self.primitive(
            "exhyphenpenalty",
            ASSIGN_INT,
            INT_BASE + EX_HYPHEN_PENALTY_CODE,
        );
        self.primitive("clubpenalty", ASSIGN_INT, INT_BASE + CLUB_PENALTY_CODE);
        self.primitive("widowpenalty", ASSIGN_INT, INT_BASE + WIDOW_PENALTY_CODE);
        self.primitive(
            "displaywidowpenalty",
            ASSIGN_INT,
            INT_BASE + DISPLAY_WIDOW_PENALTY_CODE,
        );
        self.primitive("brokenpenalty", ASSIGN_INT, INT_BASE + BROKEN_PENALTY_CODE);
        self.primitive("binoppenalty", ASSIGN_INT, INT_BASE + BIN_OP_PENALTY_CODE);
        self.primitive("relpenalty", ASSIGN_INT, INT_BASE + REL_PENALTY_CODE);
        self.primitive(
            "predisplaypenalty",
            ASSIGN_INT,
            INT_BASE + PRE_DISPLAY_PENALTY_CODE,
        );
        self.primitive(
            "postdisplaypenalty",
            ASSIGN_INT,
            INT_BASE + POST_DISPLAY_PENALTY_CODE,
        );
        self.primitive(
            "interlinepenalty",
            ASSIGN_INT,
            INT_BASE + INTER_LINE_PENALTY_CODE,
        );
        self.primitive(
            "doublehyphendemerits",
            ASSIGN_INT,
            INT_BASE + DOUBLE_HYPHEN_DEMERITS_CODE,
        );
        self.primitive(
            "finalhyphendemerits",
            ASSIGN_INT,
            INT_BASE + FINAL_HYPHEN_DEMERITS_CODE,
        );
        self.primitive("adjdemerits", ASSIGN_INT, INT_BASE + ADJ_DEMERITS_CODE);
        self.primitive("mag", ASSIGN_INT, INT_BASE + MAG_CODE);
        self.primitive(
            "delimiterfactor",
            ASSIGN_INT,
            INT_BASE + DELIMITER_FACTOR_CODE,
        );
        self.primitive("looseness", ASSIGN_INT, INT_BASE + LOOSENESS_CODE);
        self.primitive("time", ASSIGN_INT, INT_BASE + TIME_CODE);
        self.primitive("day", ASSIGN_INT, INT_BASE + DAY_CODE);
        self.primitive("month", ASSIGN_INT, INT_BASE + MONTH_CODE);
        self.primitive("year", ASSIGN_INT, INT_BASE + YEAR_CODE);
        self.primitive(
            "showboxbreadth",
            ASSIGN_INT,
            INT_BASE + SHOW_BOX_BREADTH_CODE,
        );
        self.primitive("showboxdepth", ASSIGN_INT, INT_BASE + SHOW_BOX_DEPTH_CODE);
        self.primitive("hbadness", ASSIGN_INT, INT_BASE + HBADNESS_CODE);
        self.primitive("vbadness", ASSIGN_INT, INT_BASE + VBADNESS_CODE);
        self.primitive("pausing", ASSIGN_INT, INT_BASE + PAUSING_CODE);
        self.primitive("tracingonline", ASSIGN_INT, INT_BASE + TRACING_ONLINE_CODE);
        self.primitive("tracingmacros", ASSIGN_INT, INT_BASE + TRACING_MACROS_CODE);
        self.primitive("tracingstats", ASSIGN_INT, INT_BASE + TRACING_STATS_CODE);
        self.primitive(
            "tracingparagraphs",
            ASSIGN_INT,
            INT_BASE + TRACING_PARAGRAPHS_CODE,
        );
        self.primitive("tracingpages", ASSIGN_INT, INT_BASE + TRACING_PAGES_CODE);
        self.primitive("tracingoutput", ASSIGN_INT, INT_BASE + TRACING_OUTPUT_CODE);
        self.primitive(
            "tracinglostchars",
            ASSIGN_INT,
            INT_BASE + TRACING_LOST_CHARS_CODE,
        );
        self.primitive(
            "tracingcommands",
            ASSIGN_INT,
            INT_BASE + TRACING_COMMANDS_CODE,
        );
        self.primitive(
            "tracingrestores",
            ASSIGN_INT,
            INT_BASE + TRACING_RESTORES_CODE,
        );
        self.primitive("uchyph", ASSIGN_INT, INT_BASE + UC_HYPH_CODE);
        self.primitive("outputpenalty", ASSIGN_INT, INT_BASE + OUTPUT_PENALTY_CODE);
        self.primitive("maxdeadcycles", ASSIGN_INT, INT_BASE + MAX_DEAD_CYCLES_CODE);
        self.primitive("hangafter", ASSIGN_INT, INT_BASE + HANG_AFTER_CODE);
        self.primitive(
            "floatingpenalty",
            ASSIGN_INT,
            INT_BASE + FLOATING_PENALTY_CODE,
        );
        self.primitive("globaldefs", ASSIGN_INT, INT_BASE + GLOBAL_DEFS_CODE);
        self.primitive("fam", ASSIGN_INT, INT_BASE + CUR_FAM_CODE);
        self.primitive("escapechar", ASSIGN_INT, INT_BASE + ESCAPE_CHAR_CODE);
        self.primitive(
            "defaulthyphenchar",
            ASSIGN_INT,
            INT_BASE + DEFAULT_HYPHEN_CHAR_CODE,
        );
        self.primitive(
            "defaultskewchar",
            ASSIGN_INT,
            INT_BASE + DEFAULT_SKEW_CHAR_CODE,
        );
        self.primitive("endlinechar", ASSIGN_INT, INT_BASE + END_LINE_CHAR_CODE);
        self.primitive("newlinechar", ASSIGN_INT, INT_BASE + NEW_LINE_CHAR_CODE);
        self.primitive("language", ASSIGN_INT, INT_BASE + LANGUAGE_CODE);
        self.primitive("lefthyphenmin", ASSIGN_INT, INT_BASE + LEFT_HYPHEN_MIN_CODE);
        self.primitive(
            "righthyphenmin",
            ASSIGN_INT,
            INT_BASE + RIGHT_HYPHEN_MIN_CODE,
        );
        self.primitive(
            "holdinginserts",
            ASSIGN_INT,
            INT_BASE + HOLDING_INSERTS_CODE,
        );
        self.primitive(
            "errorcontextlines",
            ASSIGN_INT,
            INT_BASE + ERROR_CONTEXT_LINES_CODE,
        );
        // §248
        self.primitive("parindent", ASSIGN_DIMEN, DIMEN_BASE + PAR_INDENT_CODE);
        self.primitive(
            "mathsurround",
            ASSIGN_DIMEN,
            DIMEN_BASE + MATH_SURROUND_CODE,
        );
        self.primitive(
            "lineskiplimit",
            ASSIGN_DIMEN,
            DIMEN_BASE + LINE_SKIP_LIMIT_CODE,
        );
        self.primitive("hsize", ASSIGN_DIMEN, DIMEN_BASE + HSIZE_CODE);
        self.primitive("vsize", ASSIGN_DIMEN, DIMEN_BASE + VSIZE_CODE);
        self.primitive("maxdepth", ASSIGN_DIMEN, DIMEN_BASE + MAX_DEPTH_CODE);
        self.primitive(
            "splitmaxdepth",
            ASSIGN_DIMEN,
            DIMEN_BASE + SPLIT_MAX_DEPTH_CODE,
        );
        self.primitive("boxmaxdepth", ASSIGN_DIMEN, DIMEN_BASE + BOX_MAX_DEPTH_CODE);
        self.primitive("hfuzz", ASSIGN_DIMEN, DIMEN_BASE + HFUZZ_CODE);
        self.primitive("vfuzz", ASSIGN_DIMEN, DIMEN_BASE + VFUZZ_CODE);
        self.primitive(
            "delimitershortfall",
            ASSIGN_DIMEN,
            DIMEN_BASE + DELIMITER_SHORTFALL_CODE,
        );
        self.primitive(
            "nulldelimiterspace",
            ASSIGN_DIMEN,
            DIMEN_BASE + NULL_DELIMITER_SPACE_CODE,
        );
        self.primitive("scriptspace", ASSIGN_DIMEN, DIMEN_BASE + SCRIPT_SPACE_CODE);
        self.primitive(
            "predisplaysize",
            ASSIGN_DIMEN,
            DIMEN_BASE + PRE_DISPLAY_SIZE_CODE,
        );
        self.primitive(
            "displaywidth",
            ASSIGN_DIMEN,
            DIMEN_BASE + DISPLAY_WIDTH_CODE,
        );
        self.primitive(
            "displayindent",
            ASSIGN_DIMEN,
            DIMEN_BASE + DISPLAY_INDENT_CODE,
        );
        self.primitive(
            "overfullrule",
            ASSIGN_DIMEN,
            DIMEN_BASE + OVERFULL_RULE_CODE,
        );
        self.primitive("hangindent", ASSIGN_DIMEN, DIMEN_BASE + HANG_INDENT_CODE);
        self.primitive("hoffset", ASSIGN_DIMEN, DIMEN_BASE + H_OFFSET_CODE);
        self.primitive("voffset", ASSIGN_DIMEN, DIMEN_BASE + V_OFFSET_CODE);
        self.primitive(
            "emergencystretch",
            ASSIGN_DIMEN,
            DIMEN_BASE + EMERGENCY_STRETCH_CODE,
        );
        // §265
        self.primitive(" ", EX_SPACE, 0);
        self.primitive("/", ITAL_CORR, 0);
        self.primitive("accent", ACCENT, 0);
        self.primitive("advance", ADVANCE, 0);
        self.primitive("afterassignment", AFTER_ASSIGNMENT, 0);
        self.primitive("aftergroup", AFTER_GROUP, 0);
        self.primitive("begingroup", BEGIN_GROUP, 0);
        self.primitive("char", CHAR_NUM, 0);
        self.primitive("csname", CS_NAME, 0);
        self.primitive("delimiter", DELIM_NUM, 0);
        self.primitive("divide", DIVIDE, 0);
        self.primitive("endcsname", END_CS_NAME, 0);
        self.primitive("endgroup", END_GROUP, 0);
        self.frozen_copy(FROZEN_END_GROUP);
        self.primitive("expandafter", EXPAND_AFTER, 0);
        self.primitive("font", DEF_FONT, 0);
        self.primitive("fontdimen", ASSIGN_FONT_DIMEN, 0);
        self.primitive("halign", HALIGN, 0);
        self.primitive("hrule", HRULE, 0);
        self.primitive("ignorespaces", IGNORE_SPACES, 0);
        self.primitive("insert", INSERT, 0);
        self.primitive("mark", MARK, 0);
        self.primitive("mathaccent", MATH_ACCENT, 0);
        self.primitive("mathchar", MATH_CHAR_NUM, 0);
        self.primitive("mathchoice", MATH_CHOICE, 0);
        self.primitive("multiply", MULTIPLY, 0);
        self.primitive("noalign", NO_ALIGN, 0);
        self.primitive("noboundary", NO_BOUNDARY, 0);
        self.primitive("noexpand", NO_EXPAND, 0);
        self.primitive("nonscript", NON_SCRIPT, 0);
        self.primitive("omit", OMIT, 0);
        self.primitive("parshape", SET_SHAPE, PAR_SHAPE_LOC);
        self.primitive("penalty", BREAK_PENALTY, 0);
        self.primitive("prevgraf", SET_PREV_GRAF, 0);
        self.primitive("radical", RADICAL, 0);
        self.primitive("read", READ_TO_CS, 0);
        self.primitive("relax", RELAX, 256);
        self.frozen_copy(FROZEN_RELAX);
        self.primitive("setbox", SET_BOX, 0);
        self.primitive("the", THE, 0);
        self.primitive("toks", TOKS_REGISTER, MEM_BOT);
        self.primitive("vadjust", VADJUST, 0);
        self.primitive("valign", VALIGN, 0);
        self.primitive("vcenter", VCENTER, 0);
        self.primitive("vrule", VRULE, 0);
        // §334
        self.primitive("par", PAR_END, 256);
        self.par_loc = self.cur_val;
        self.par_token = CS_TOKEN_FLAG + self.par_loc;
        // §376
        self.primitive("input", INPUT, 0);
        self.primitive("endinput", INPUT, 1);
        // §384
        self.primitive("topmark", TOP_BOT_MARK, TOP_MARK_CODE);
        self.primitive("firstmark", TOP_BOT_MARK, FIRST_MARK_CODE);
        self.primitive("botmark", TOP_BOT_MARK, BOT_MARK_CODE);
        self.primitive("splitfirstmark", TOP_BOT_MARK, SPLIT_FIRST_MARK_CODE);
        self.primitive("splitbotmark", TOP_BOT_MARK, SPLIT_BOT_MARK_CODE);
        // §411
        self.primitive("count", REGISTER, MEM_BOT + INT_VAL);
        self.primitive("dimen", REGISTER, MEM_BOT + DIMEN_VAL);
        self.primitive("skip", REGISTER, MEM_BOT + GLUE_VAL);
        self.primitive("muskip", REGISTER, MEM_BOT + MU_VAL);
        // §416
        self.primitive("spacefactor", SET_AUX, HMODE);
        self.primitive("prevdepth", SET_AUX, VMODE);
        self.primitive("deadcycles", SET_PAGE_INT, 0);
        self.primitive("insertpenalties", SET_PAGE_INT, 1);
        self.primitive("wd", SET_BOX_DIMEN, WIDTH_OFFSET);
        self.primitive("ht", SET_BOX_DIMEN, HEIGHT_OFFSET);
        self.primitive("dp", SET_BOX_DIMEN, DEPTH_OFFSET);
        self.primitive("lastpenalty", LAST_ITEM, INT_VAL);
        self.primitive("lastkern", LAST_ITEM, DIMEN_VAL);
        self.primitive("lastskip", LAST_ITEM, GLUE_VAL);
        self.primitive("inputlineno", LAST_ITEM, INPUT_LINE_NO_CODE);
        self.primitive("badness", LAST_ITEM, BADNESS_CODE);
        // §468
        self.primitive("number", CONVERT, NUMBER_CODE);
        self.primitive("romannumeral", CONVERT, ROMAN_NUMERAL_CODE);
        self.primitive("string", CONVERT, STRING_CODE);
        self.primitive("meaning", CONVERT, MEANING_CODE);
        self.primitive("fontname", CONVERT, FONT_NAME_CODE);
        self.primitive("jobname", CONVERT, JOB_NAME_CODE);
        // §487
        self.primitive("if", IF_TEST, IF_CHAR_CODE);
        self.primitive("ifcat", IF_TEST, IF_CAT_CODE);
        self.primitive("ifnum", IF_TEST, IF_INT_CODE);
        self.primitive("ifdim", IF_TEST, IF_DIM_CODE);
        self.primitive("ifodd", IF_TEST, IF_ODD_CODE);
        self.primitive("ifvmode", IF_TEST, IF_VMODE_CODE);
        self.primitive("ifhmode", IF_TEST, IF_HMODE_CODE);
        self.primitive("ifmmode", IF_TEST, IF_MMODE_CODE);
        self.primitive("ifinner", IF_TEST, IF_INNER_CODE);
        self.primitive("ifvoid", IF_TEST, IF_VOID_CODE);
        self.primitive("ifhbox", IF_TEST, IF_HBOX_CODE);
        self.primitive("ifvbox", IF_TEST, IF_VBOX_CODE);
        self.primitive("ifx", IF_TEST, IFX_CODE);
        self.primitive("ifeof", IF_TEST, IF_EOF_CODE);
        self.primitive("iftrue", IF_TEST, IF_TRUE_CODE);
        self.primitive("iffalse", IF_TEST, IF_FALSE_CODE);
        self.primitive("ifcase", IF_TEST, IF_CASE_CODE);
        // §491
        self.primitive("fi", FI_OR_ELSE, FI_CODE);
        self.frozen_copy(FROZEN_FI);
        self.primitive("or", FI_OR_ELSE, OR_CODE);
        self.primitive("else", FI_OR_ELSE, ELSE_CODE);
        // §553
        self.primitive("nullfont", SET_FONT, NULL_FONT);
        self.frozen_copy(FROZEN_NULL_FONT);
        // §780
        self.primitive("span", TAB_MARK, SPAN_CODE);
        self.primitive("cr", CAR_RET, CR_CODE);
        self.frozen_copy(FROZEN_CR);
        self.primitive("crcr", CAR_RET, CR_CR_CODE);
        self.set_text(FROZEN_END_TEMPLATE, self.s("endtemplate"));
        self.set_text(FROZEN_ENDV, self.s("endtemplate"));
        self.set_eq_type(FROZEN_ENDV, ENDV);
        self.set_equiv(FROZEN_ENDV, NULL_LIST);
        self.set_eq_level(FROZEN_ENDV, LEVEL_ONE);
        self.eqtb[FROZEN_END_TEMPLATE] = self.eqtb[FROZEN_ENDV];
        self.set_eq_type(FROZEN_END_TEMPLATE, END_TEMPLATE);
        // §983
        self.primitive("pagegoal", SET_PAGE_DIMEN, 0);
        self.primitive("pagetotal", SET_PAGE_DIMEN, 1);
        self.primitive("pagestretch", SET_PAGE_DIMEN, 2);
        self.primitive("pagefilstretch", SET_PAGE_DIMEN, 3);
        self.primitive("pagefillstretch", SET_PAGE_DIMEN, 4);
        self.primitive("pagefilllstretch", SET_PAGE_DIMEN, 5);
        self.primitive("pageshrink", SET_PAGE_DIMEN, 6);
        self.primitive("pagedepth", SET_PAGE_DIMEN, 7);
        // §1052
        self.primitive("end", STOP, 0);
        self.primitive("dump", STOP, 1);
        // §1058
        self.primitive("hskip", HSKIP, SKIP_CODE);
        self.primitive("hfil", HSKIP, FIL_CODE);
        self.primitive("hfill", HSKIP, FILL_CODE);
        self.primitive("hss", HSKIP, SS_CODE);
        self.primitive("hfilneg", HSKIP, FIL_NEG_CODE);
        self.primitive("vskip", VSKIP, SKIP_CODE);
        self.primitive("vfil", VSKIP, FIL_CODE);
        self.primitive("vfill", VSKIP, FILL_CODE);
        self.primitive("vss", VSKIP, SS_CODE);
        self.primitive("vfilneg", VSKIP, FIL_NEG_CODE);
        self.primitive("mskip", MSKIP, MSKIP_CODE);
        self.primitive("kern", KERN, EXPLICIT);
        self.primitive("mkern", MKERN, MU_GLUE);
        // §1071
        self.primitive("moveleft", HMOVE, 1);
        self.primitive("moveright", HMOVE, 0);
        self.primitive("raise", VMOVE, 1);
        self.primitive("lower", VMOVE, 0);
        self.primitive("box", MAKE_BOX, BOX_CODE);
        self.primitive("copy", MAKE_BOX, COPY_CODE);
        self.primitive("lastbox", MAKE_BOX, LAST_BOX_CODE);
        self.primitive("vsplit", MAKE_BOX, VSPLIT_CODE);
        self.primitive("vtop", MAKE_BOX, VTOP_CODE);
        self.primitive("vbox", MAKE_BOX, VTOP_CODE + VMODE);
        self.primitive("hbox", MAKE_BOX, VTOP_CODE + HMODE);
        self.primitive("shipout", LEADER_SHIP, A_LEADERS - 1);
        self.primitive("leaders", LEADER_SHIP, A_LEADERS);
        self.primitive("cleaders", LEADER_SHIP, C_LEADERS);
        self.primitive("xleaders", LEADER_SHIP, X_LEADERS);
        // §1088
        self.primitive("indent", START_PAR, 1);
        self.primitive("noindent", START_PAR, 0);
        // §1107
        self.primitive("unpenalty", REMOVE_ITEM, PENALTY_NODE);
        self.primitive("unkern", REMOVE_ITEM, KERN_NODE);
        self.primitive("unskip", REMOVE_ITEM, GLUE_NODE);
        self.primitive("unhbox", UN_HBOX, BOX_CODE);
        self.primitive("unhcopy", UN_HBOX, COPY_CODE);
        self.primitive("unvbox", UN_VBOX, BOX_CODE);
        self.primitive("unvcopy", UN_VBOX, COPY_CODE);
        // §1114
        self.primitive("-", DISCRETIONARY, 1);
        self.primitive("discretionary", DISCRETIONARY, 0);
        // §1141
        self.primitive("eqno", EQ_NO, 0);
        self.primitive("leqno", EQ_NO, 1);
        // §1156
        self.primitive("mathord", MATH_COMP, ORD_NOAD);
        self.primitive("mathop", MATH_COMP, OP_NOAD);
        self.primitive("mathbin", MATH_COMP, BIN_NOAD);
        self.primitive("mathrel", MATH_COMP, REL_NOAD);
        self.primitive("mathopen", MATH_COMP, OPEN_NOAD);
        self.primitive("mathclose", MATH_COMP, CLOSE_NOAD);
        self.primitive("mathpunct", MATH_COMP, PUNCT_NOAD);
        self.primitive("mathinner", MATH_COMP, INNER_NOAD);
        self.primitive("underline", MATH_COMP, UNDER_NOAD);
        self.primitive("overline", MATH_COMP, OVER_NOAD);
        self.primitive("displaylimits", LIMIT_SWITCH, NORMAL);
        self.primitive("limits", LIMIT_SWITCH, LIMITS);
        self.primitive("nolimits", LIMIT_SWITCH, NO_LIMITS);
        // §1169
        self.primitive("displaystyle", MATH_STYLE, DISPLAY_STYLE);
        self.primitive("textstyle", MATH_STYLE, TEXT_STYLE);
        self.primitive("scriptstyle", MATH_STYLE, SCRIPT_STYLE);
        self.primitive("scriptscriptstyle", MATH_STYLE, SCRIPT_SCRIPT_STYLE);
        // §1178
        self.primitive("above", ABOVE, ABOVE_CODE);
        self.primitive("over", ABOVE, OVER_CODE);
        self.primitive("atop", ABOVE, ATOP_CODE);
        self.primitive("abovewithdelims", ABOVE, DELIMITED_CODE + ABOVE_CODE);
        self.primitive("overwithdelims", ABOVE, DELIMITED_CODE + OVER_CODE);
        self.primitive("atopwithdelims", ABOVE, DELIMITED_CODE + ATOP_CODE);
        // §1188
        self.primitive("left", LEFT_RIGHT, LEFT_NOAD);
        self.primitive("right", LEFT_RIGHT, RIGHT_NOAD);
        self.frozen_copy(FROZEN_RIGHT);
        // §1208
        self.primitive("long", PREFIX, 1);
        self.primitive("outer", PREFIX, 2);
        self.primitive("global", PREFIX, 4);
        self.primitive("def", DEF, 0);
        self.primitive("gdef", DEF, 1);
        self.primitive("edef", DEF, 2);
        self.primitive("xdef", DEF, 3);
        // §1219
        self.primitive("let", LET, NORMAL);
        self.primitive("futurelet", LET, NORMAL + 1);
        // §1222
        self.primitive("chardef", SHORTHAND_DEF, CHAR_DEF_CODE);
        self.primitive("mathchardef", SHORTHAND_DEF, MATH_CHAR_DEF_CODE);
        self.primitive("countdef", SHORTHAND_DEF, COUNT_DEF_CODE);
        self.primitive("dimendef", SHORTHAND_DEF, DIMEN_DEF_CODE);
        self.primitive("skipdef", SHORTHAND_DEF, SKIP_DEF_CODE);
        self.primitive("muskipdef", SHORTHAND_DEF, MU_SKIP_DEF_CODE);
        self.primitive("toksdef", SHORTHAND_DEF, TOKS_DEF_CODE);
        // §1230
        self.primitive("catcode", DEF_CODE, CAT_CODE_BASE);
        self.primitive("mathcode", DEF_CODE, MATH_CODE_BASE);
        self.primitive("lccode", DEF_CODE, LC_CODE_BASE);
        self.primitive("uccode", DEF_CODE, UC_CODE_BASE);
        self.primitive("sfcode", DEF_CODE, SF_CODE_BASE);
        self.primitive("delcode", DEF_CODE, DEL_CODE_BASE);
        self.primitive("textfont", DEF_FAMILY, MATH_FONT_BASE);
        self.primitive("scriptfont", DEF_FAMILY, MATH_FONT_BASE + SCRIPT_SIZE);
        self.primitive(
            "scriptscriptfont",
            DEF_FAMILY,
            MATH_FONT_BASE + SCRIPT_SCRIPT_SIZE,
        );
        // §1250
        self.primitive("hyphenation", HYPH_DATA, 0);
        self.primitive("patterns", HYPH_DATA, 1);
        // §1254
        self.primitive("hyphenchar", ASSIGN_FONT_INT, 0);
        self.primitive("skewchar", ASSIGN_FONT_INT, 1);
        // §1262
        self.primitive("batchmode", SET_INTERACTION, BATCH_MODE);
        self.primitive("nonstopmode", SET_INTERACTION, NONSTOP_MODE);
        self.primitive("scrollmode", SET_INTERACTION, SCROLL_MODE);
        self.primitive("errorstopmode", SET_INTERACTION, ERROR_STOP_MODE);
        // §1272
        self.primitive("openin", IN_STREAM, 1);
        self.primitive("closein", IN_STREAM, 0);
        // §1277
        self.primitive("message", MESSAGE, 0);
        self.primitive("errmessage", MESSAGE, 1);
        // §1286
        self.primitive("lowercase", CASE_SHIFT, LC_CODE_BASE);
        self.primitive("uppercase", CASE_SHIFT, UC_CODE_BASE);
        // §1291
        self.primitive("show", XRAY, SHOW_CODE);
        self.primitive("showbox", XRAY, SHOW_BOX_CODE);
        self.primitive("showthe", XRAY, SHOW_THE_CODE);
        self.primitive("showlists", XRAY, SHOW_LISTS_CODE);
        // §1344
        self.primitive("openout", EXTENSION, OPEN_NODE);
        self.primitive("write", EXTENSION, WRITE_NODE);
        self.write_loc = self.cur_val;
        self.primitive("closeout", EXTENSION, CLOSE_NODE);
        self.primitive("special", EXTENSION, SPECIAL_NODE);
        self.primitive("immediate", EXTENSION, IMMEDIATE_CODE);
        self.primitive("setlanguage", EXTENSION, SET_LANGUAGE_CODE);

        self.no_new_control_sequence = true;
    }

    /// The pattern `text(frozen_x):="x"; eqtb[frozen_x]:=eqtb[cur_val]` of
    /// §226–§1188: the frozen copy shares the primitive's name string.
    /// Example: after `primitive("relax",…)`, `frozen_copy(frozen_relax)`.
    fn frozen_copy(&mut self, frozen: i32) {
        let t = self.text(self.cur_val);
        self.set_text(frozen, t);
        self.eqtb[frozen] = self.eqtb[self.cur_val];
    }
}
