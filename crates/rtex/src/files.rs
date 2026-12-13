//! [29] File names (tex.web §511–§538).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §520 `format_area_length`: length of its area part
pub const FORMAT_AREA_LENGTH: i32 = 11;
/// §520 `format_default_length`: length of the `TEX_format_default` string
pub const FORMAT_DEFAULT_LENGTH: i32 = 20;
/// §520 `format_ext_length`: length of its `.{.fmt}' part
pub const FORMAT_EXT_LENGTH: i32 = 4;

/// §514 `TEX_area`: the standard area for input files (Unix form of
/// tex.web's `"TeXinputs:"`).
pub const TEX_AREA: &str = "TeXinputs/";
/// §514 `TEX_font_area`: the standard area for font metric files (Unix
/// form of tex.web's `"TeXfonts:"`).
pub const TEX_FONT_AREA: &str = "TeXfonts/";
/// §520 `TEX_format_default`: `'TeXformats/plain.fmt'` (Unix form of
/// tex.web's `'TeXformats:plain.fmt'`, same lengths).
pub const TEX_FORMAT_DEFAULT: &[u8; 20] = b"TeXformats/plain.fmt";
/// §520 `format_extension`: the extension, as a WEB constant.
pub const FORMAT_EXTENSION: &str = ".fmt";

impl Globals {
    /// §515 `begin_name`: start scanning a file name (system-dependent:
    /// web2c's tex.ch also clears `quoted_filename`).
    /// Example: before `"a b.tex"` -> `quoted_filename=false`.
    pub fn begin_name(&mut self) {
        self.area_delimiter = 0;
        self.ext_delimiter = 0;
        self.quoted_filename = false;
    }

    /// §516 `more_name`: contributes `c` to the file name; `false` ends
    /// it. The area delimiter is `/` (tex.web's system-dependent `>`/`:`).
    /// System-dependent, as web2c's tex.ch [29.516]: a `"` toggles
    /// `quoted_filename` and is not part of the name, and a space ends the
    /// name only outside quotes. LaTeX (since 2019) quotes every name it
    /// passes to `\openin`/`\input`.
    /// Example: `dir/a.b.tex` -> area `dir/`, name `a`, ext `.b.tex`;
    /// `"expl3.ltx"` -> name `expl3`, ext `.ltx`.
    pub fn more_name(&mut self, c: i32) -> bool {
        if c == b' ' as i32 && !self.quoted_filename {
            false
        } else if c == b'"' as i32 {
            self.quoted_filename = !self.quoted_filename;
            true
        } else {
            self.str_room(1);
            self.append_char(c); // contribute c to the current string
            if c == b'/' as i32 {
                self.area_delimiter = self.cur_length();
                self.ext_delimiter = 0;
            } else if c == b'.' as i32 && self.ext_delimiter == 0 {
                self.ext_delimiter = self.cur_length();
            }
            true
        }
    }

    /// §517 `end_name`: sets `cur_area`, `cur_name`, `cur_ext`.
    /// Example: `story.tex` -> `cur_name="story"`, `cur_ext=".tex"`.
    pub fn end_name(&mut self) {
        if self.str_ptr + 3 > MAX_STRINGS {
            self.overflow("number of strings", MAX_STRINGS - self.init_str_ptr);
        }
        if self.area_delimiter == 0 {
            self.cur_area = self.s("");
        } else {
            self.cur_area = self.str_ptr;
            self.str_start[self.str_ptr + 1] = self.str_start[self.str_ptr] + self.area_delimiter;
            self.str_ptr += 1;
        }
        if self.ext_delimiter == 0 {
            self.cur_ext = self.s("");
            self.cur_name = self.make_string();
        } else {
            self.cur_name = self.str_ptr;
            self.str_start[self.str_ptr + 1] =
                self.str_start[self.str_ptr] + self.ext_delimiter - self.area_delimiter - 1;
            self.str_ptr += 1;
            self.cur_ext = self.make_string();
        }
    }

    /// §518 `print_file_name`: prints area, name and extension.
    /// Example: `("story","",".tex")` -> `story.tex`.
    pub fn print_file_name(&mut self, n: i32, a: i32, e: i32) {
        self.slow_print(a);
        self.slow_print(n);
        self.slow_print(e);
    }

    /// §519 `pack_file_name`: `name_of_file := a & n & e`.
    /// Example: `("story","",".tex")` -> `name_of_file="story.tex"`.
    pub fn pack_file_name(&mut self, n: i32, a: i32, e: i32) {
        let mut k = 0;
        let len = [a, n, e]
            .iter()
            .map(|&s| self.str_start[s + 1] - self.str_start[s])
            .sum();
        self.alloc_name_of_file(len);
        for s in [a, n, e] {
            for j in self.str_start[s]..self.str_start[s + 1] {
                self.append_to_name(&mut k, self.str_pool[j] as i32);
            }
        }
        if k <= FILE_NAME_SIZE {
            self.name_length = k;
        } else {
            self.name_length = FILE_NAME_SIZE;
        }
        // tex.web pads name_of_file[name_length+1..file_name_size] with
        // blanks; here the array ends at the name (tex.ch), and nothing
        // reads past name_length
    }

    /// §523 `pack_buffered_name`: `name_of_file` from the first `n`
    /// characters of `TEX_format_default`, `buffer[a..b]`, and `.fmt`.
    /// Example: `&plain` -> `plain.fmt`.
    pub fn pack_buffered_name(&mut self, n: i32, a: i32, mut b: i32) {
        if n + b - a + 1 + FORMAT_EXT_LENGTH > FILE_NAME_SIZE {
            b = a + FILE_NAME_SIZE - n - 1 - FORMAT_EXT_LENGTH;
        }
        let mut k = 0;
        self.alloc_name_of_file(n + (b - a + 1) + FORMAT_EXT_LENGTH);
        for j in 1..=n {
            let c = self.xord[TEX_FORMAT_DEFAULT[j as usize - 1] as i32];
            self.append_to_name(&mut k, c);
        }
        for j in a..=b {
            self.append_to_name(&mut k, self.buffer[j]);
        }
        for j in FORMAT_DEFAULT_LENGTH - FORMAT_EXT_LENGTH + 1..=FORMAT_DEFAULT_LENGTH {
            let c = self.xord[TEX_FORMAT_DEFAULT[j as usize - 1] as i32];
            self.append_to_name(&mut k, c);
        }
        if k <= FILE_NAME_SIZE {
            self.name_length = k;
        } else {
            self.name_length = FILE_NAME_SIZE;
        }
        // no blank padding (see pack_file_name)
    }

    /// §524 `open_fmt_file`: opens the format named after `&` on the first
    /// line, or the default `plain.fmt`.
    /// Example: `&plain story` -> opens `plain.fmt`, `loc` at `story`.
    pub fn open_fmt_file(&mut self) -> bool {
        let mut j = self.cur_input.loc_field;
        'found: {
            if self.buffer[self.cur_input.loc_field] == b'&' as i32 {
                self.cur_input.loc_field += 1;
                j = self.cur_input.loc_field;
                self.buffer[self.last] = b' ' as i32;
                while self.buffer[j] != b' ' as i32 {
                    j += 1;
                }
                self.pack_buffered_name(0, self.cur_input.loc_field, j - 1); // try first without the system file area
                let path = self.name_of_file_path();
                if self.fs.w_open_in(&mut self.fmt_file, &path) {
                    break 'found;
                }
                self.pack_buffered_name(FORMAT_AREA_LENGTH, self.cur_input.loc_field, j - 1);
                // now try the system format file area
                let path = self.name_of_file_path();
                if self.fs.w_open_in(&mut self.fmt_file, &path) {
                    break 'found;
                }
                self.wterm_ln(b"Sorry, I can't find that format; will try PLAIN.");
                self.update_terminal();
            }
            // now pull out all the stops: try for the system plain file
            self.pack_buffered_name(FORMAT_DEFAULT_LENGTH - FORMAT_EXT_LENGTH, 1, 0);
            let path = self.name_of_file_path();
            if !self.fs.w_open_in(&mut self.fmt_file, &path) {
                self.wterm_ln(b"I can't find the PLAIN format file!");
                return false;
            }
        }
        // found:
        self.cur_input.loc_field = j;
        true
    }

    /// §525 `make_name_string`: the string for `name_of_file`, or `"?"`.
    /// Example: after opening `story.tex` -> `"story.tex"`.
    pub fn make_name_string(&mut self) -> i32 {
        if self.pool_ptr + self.name_length > POOL_SIZE
            || self.str_ptr == MAX_STRINGS
            || self.cur_length() > 0
        {
            b'?' as i32
        } else {
            for k in 1..=self.name_length {
                self.append_char(self.xord[self.name_of_file[k] as i32]);
            }
            self.make_string()
        }
    }

    /// §526 `scan_file_name`: scans a file name from the input.
    /// Example: `\input story ` -> `cur_name="story"`.
    pub fn scan_file_name(&mut self) {
        self.name_in_progress = true;
        self.begin_name();
        self.get_next_nonblank_noncall();
        loop {
            if self.cur_cmd > OTHER_CHAR || self.cur_chr > 255 {
                // not a character
                self.back_input();
                break;
            }
            if !self.more_name(self.cur_chr) {
                break;
            }
            self.get_x_token();
        }
        self.end_name();
        self.name_in_progress = false;
    }

    /// §529 `pack_job_name`: `name_of_file := job_name & s` with `s` one
    /// of `".log"`, `".dvi"`, `format_extension`.
    /// Example: job `story` -> `story.log`.
    pub fn pack_job_name(&mut self, s: impl Into<PStr>) {
        self.cur_area = self.s("");
        self.cur_ext = self.pstr_number(s.into());
        self.cur_name = self.job_name;
        self.pack_cur_name();
    }

    /// §530 `prompt_file_name`: asks the user for another file name after
    /// a failed open; `s` describes the file and `e` is the default
    /// extension.
    /// Example: `\input nofile` -> `! I can't find file `nofile.tex'.`
    pub fn prompt_file_name(&mut self, s: impl Into<PStr>, e: impl Into<PStr>) {
        let s = s.into();
        let e = e.into();
        if s == PStr::Lit("input file name") {
            self.print_err("I can't find file `");
        } else {
            self.print_err("I can't write on file `");
        }
        self.print_file_name(self.cur_name, self.cur_area, self.cur_ext);
        self.print("'.");
        if e == PStr::Lit(".tex") {
            self.show_context();
        }
        self.print_nl("Please type another ");
        self.print(s);
        if self.interaction < SCROLL_MODE {
            self.fatal_error("*** (job aborted, file error in nonstop mode)");
        }
        self.prompt_input(": ");
        // §531 Scan file name in the buffer
        self.begin_name();
        let mut k = self.first;
        while self.buffer[k] == b' ' as i32 && k < self.last {
            k += 1;
        }
        loop {
            if k == self.last {
                break;
            }
            if !self.more_name(self.buffer[k]) {
                break;
            }
            k += 1;
        }
        self.end_name();
        if self.cur_ext == self.s("") {
            self.cur_ext = self.pstr_number(e);
        }
        self.pack_cur_name();
    }

    /// §534 `open_log_file`: opens the transcript file and writes the
    /// banner line and the first input line into it.
    /// Example: job `story` -> `story.log` starting with the banner.
    pub fn open_log_file(&mut self) {
        let old_setting = self.selector;
        if self.job_name == 0 {
            self.job_name = self.s("texput");
        }
        self.pack_job_name(".log");
        loop {
            let path = self.name_of_file_path();
            if self.fs.a_open_out(&mut self.log_file, &path) {
                break;
            }
            // §535 Try to get a different log file name
            self.selector = TERM_ONLY;
            self.prompt_file_name("transcript file name", ".log");
        }
        self.log_name = self.a_make_name_string();
        self.selector = LOG_ONLY;
        self.log_opened = true;
        // §536 Print the banner line, including the date and time
        self.wlog(BANNER.as_bytes());
        self.slow_print(self.format_ident);
        self.print("  ");
        self.print_int(self.sys_day);
        self.print_char(b' ' as i32);
        let months = b"JANFEBMARAPRMAYJUNJULAUGSEPOCTNOVDEC";
        for k in 3 * self.sys_month - 2..=3 * self.sys_month {
            self.wlog(&[months[k as usize - 1]]);
        }
        self.print_char(b' ' as i32);
        self.print_int(self.sys_year);
        self.print_char(b' ' as i32);
        self.print_two(self.sys_time / 60);
        self.print_char(b':' as i32);
        self.print_two(self.sys_time % 60);
        if self.etex_ex() {
            // etex.ch
            self.wlog_cr();
            self.wlog(b"entering extended mode");
        }
        self.input_stack[self.input_ptr] = self.cur_input; // make sure bottom level is in memory
        self.print_nl("**");
        let mut l = self.input_stack[0].limit_field; // last position of first line
        if self.buffer[l] == self.end_line_char() {
            l -= 1;
        }
        for k in 1..=l {
            self.print(self.buffer[k]);
        }
        self.print_ln(); // now the transcript file contains the first line of input
        self.selector = old_setting + 2; // log_only or term_and_log
    }

    /// §537 `start_input`: TeX will `\input` something.
    /// Example: `\input story` opens `story.tex` and prints `(story.tex`.
    pub fn start_input(&mut self) {
        self.scan_file_name(); // set cur_name to desired file name
        if self.cur_ext == self.s("") {
            self.cur_ext = self.s(".tex");
        }
        self.pack_cur_name();
        loop {
            self.begin_file_reading(); // set up cur_file and new level of input
            let i = self.cur_input.index_field;
            let path = self.name_of_file_path();
            if self.fs.a_open_in(&mut self.input_file[i], &path) {
                break;
            }
            if self.cur_area == self.s("") {
                self.pack_file_name(self.cur_name, self.s(TEX_AREA), self.cur_ext);
                let path = self.name_of_file_path();
                if self.fs.a_open_in(&mut self.input_file[i], &path) {
                    break;
                }
            }
            self.end_file_reading(); // remove the level that didn't work
            self.prompt_file_name("input file name", ".tex");
        }
        // done:
        self.cur_input.name_field = self.a_make_name_string();
        if self.job_name == 0 {
            self.job_name = self.cur_name;
            self.open_log_file();
        } // open_log_file doesn't show_context, so limit and loc needn't be set
        if self.term_offset + self.length(self.cur_input.name_field) > MAX_PRINT_LINE - 2 {
            self.print_ln();
        } else if self.term_offset > 0 || self.file_offset > 0 {
            self.print_char(b' ' as i32);
        }
        self.print_char(b'(' as i32);
        self.open_parens += 1;
        self.slow_print(self.cur_input.name_field);
        self.update_terminal();
        self.cur_input.state_field = NEW_LINE;
        if self.cur_input.name_field == self.str_ptr - 1 {
            // conserve string pool space (but see note above)
            self.flush_string();
            self.cur_input.name_field = self.cur_name;
        }
        // §538 Read the first line of the new file
        self.line = 1;
        let _ = self.input_ln(InFile::Input(self.cur_input.index_field), false);
        self.firm_up_the_line();
        if self.end_line_char_inactive() {
            self.cur_input.limit_field -= 1;
        } else {
            self.buffer[self.cur_input.limit_field] = self.end_line_char();
        }
        self.first = self.cur_input.limit_field + 1;
        self.cur_input.loc_field = self.cur_input.start_field;
    }

    /// §519/§523 (web2c tex.ch) a fresh `name_of_file` for a name of
    /// `len` characters: tex.web's `packed array[1..file_name_size]`
    /// holds at most `file_name_size` of them; with TeX Live's
    /// `file_name_size=maxint` the array is allocated for each name
    /// (`xmalloc_array(ASCII_code, len)`).
    /// Example: `alloc_name_of_file(9)` before packing `story.tex` -> `name_of_file[1..9]`.
    fn alloc_name_of_file(&mut self, len: i32) {
        self.name_of_file = PArray::new(1, len.clamp(1, FILE_NAME_SIZE), b' ');
    }

    /// §519 `append_to_name(#)`: one character of `name_of_file`.
    #[inline]
    fn append_to_name(&mut self, k: &mut i32, c: i32) {
        *k += 1;
        if *k <= FILE_NAME_SIZE {
            self.name_of_file[*k] = self.xchr[c];
        }
    }

    /// §529 `pack_cur_name==pack_file_name(cur_name,cur_area,cur_ext)`.
    #[inline]
    pub fn pack_cur_name(&mut self) {
        self.pack_file_name(self.cur_name, self.cur_area, self.cur_ext);
    }

    /// The path that `name_of_file[1..name_length]` denotes.
    /// Example: after `pack_cur_name` for `story.tex` -> `"story.tex"`.
    pub fn name_of_file_path(&self) -> String {
        file_path(&self.name_of_file, self.name_length)
    }

    /// §525 `a_make_name_string`: `make_name_string` for a text file.
    pub fn a_make_name_string(&mut self) -> i32 {
        self.make_name_string()
    }

    /// §525 `b_make_name_string`: `make_name_string` for a byte file.
    pub fn b_make_name_string(&mut self) -> i32 {
        self.make_name_string()
    }

    /// §525 `w_make_name_string`: `make_name_string` for a word file.
    pub fn w_make_name_string(&mut self) -> i32 {
        self.make_name_string()
    }

    /// The `str_number` of a WEB string argument (preloaded constants
    /// through `s`). Example: `PStr::Lit(".tex")` -> its pool number.
    pub fn pstr_number(&self, s: PStr) -> i32 {
        match s {
            PStr::Num(n) => n,
            PStr::Lit(t) => self.s(t),
        }
    }

    /// §532 `ensure_dvi_open`: opens the DVI file if not yet open.
    /// Example: first `\shipout` of job `story` opens `story.dvi`.
    pub fn ensure_dvi_open(&mut self) {
        if self.output_file_name == 0 {
            if self.job_name == 0 {
                self.open_log_file();
            }
            self.pack_job_name(".dvi");
            loop {
                let path = self.name_of_file_path();
                if self.fs.b_open_out(&mut self.dvi_file, &path) {
                    break;
                }
                self.prompt_file_name("file name for output", ".dvi");
            }
            self.output_file_name = self.b_make_name_string();
        }
    }
}
