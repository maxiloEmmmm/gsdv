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

impl Globals {
    /// §515 `begin_name` — `procedure begin_name;`
    pub fn begin_name(&mut self) {
        self.unported(515)
    }

    /// §516 `more_name` — `function more_name(c:ASCII_code):boolean;`
    pub fn more_name(&mut self, c: i32) -> bool {
        let _ = (c,);
        self.unported(516)
    }

    /// §517 `end_name` — `procedure end_name;`
    pub fn end_name(&mut self) {
        self.unported(517)
    }

    /// §518 `print_file_name` — `procedure print_file_name(n,a,e:integer);`
    pub fn print_file_name(&mut self, n: i32, a: i32, e: i32) {
        let _ = (n, a, e);
        self.unported(518)
    }

    /// §519 `pack_file_name` — `procedure pack_file_name(n,a,e:str_number);`
    pub fn pack_file_name(&mut self, n: i32, a: i32, e: i32) {
        let _ = (n, a, e);
        self.unported(519)
    }

    /// §523 `pack_buffered_name` — `procedure pack_buffered_name(n:small_number;a,b:integer);`
    pub fn pack_buffered_name(&mut self, n: i32, a: i32, b: i32) {
        let _ = (n, a, b);
        self.unported(523)
    }

    /// §524 `open_fmt_file` — `function open_fmt_file:boolean;`
    pub fn open_fmt_file(&mut self) -> bool {
        self.unported(524)
    }

    /// §525 `make_name_string` — `function make_name_string:str_number;`
    pub fn make_name_string(&mut self) -> i32 {
        self.unported(525)
    }

    /// §526 `scan_file_name` — `procedure scan_file_name;`
    pub fn scan_file_name(&mut self) {
        self.unported(526)
    }

    /// §529 `pack_job_name` — `procedure pack_job_name(s:str_number);`
    pub fn pack_job_name(&mut self, s: impl Into<PStr>) {
        let _ = (s,);
        self.unported(529)
    }

    /// §530 `prompt_file_name` — `procedure prompt_file_name(s,e:str_number);`
    pub fn prompt_file_name(&mut self, s: impl Into<PStr>, e: impl Into<PStr>) {
        let _ = (s, e);
        self.unported(530)
    }

    /// §534 `open_log_file` — `procedure open_log_file;`
    pub fn open_log_file(&mut self) {
        self.unported(534)
    }

    /// §537 `start_input` — `procedure start_input; something}`
    pub fn start_input(&mut self) {
        self.unported(537)
    }
}
