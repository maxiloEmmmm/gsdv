//! [23] Maintaining the input stacks (tex.web §321–§331).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §323 `begin_token_list` — `procedure begin_token_list(p:pointer;t:quarterword);`
    pub fn begin_token_list(&mut self, p: i32, t: i32) {
        let _ = (p, t);
        self.unported(323)
    }

    /// §324 `end_token_list` — `procedure end_token_list;`
    pub fn end_token_list(&mut self) {
        self.unported(324)
    }

    /// §325 `back_input` — `procedure back_input;`
    pub fn back_input(&mut self) {
        self.unported(325)
    }

    /// §327 `back_error` — `procedure back_error;`
    pub fn back_error(&mut self) {
        self.unported(327)
    }

    /// §327 `ins_error` — `procedure ins_error;`
    pub fn ins_error(&mut self) {
        self.unported(327)
    }

    /// §328 `begin_file_reading` — `procedure begin_file_reading;`
    pub fn begin_file_reading(&mut self) {
        self.unported(328)
    }

    /// §329 `end_file_reading` — `procedure end_file_reading;`
    pub fn end_file_reading(&mut self) {
        self.unported(329)
    }

    /// §330 `clear_for_error_prompt` — `procedure clear_for_error_prompt;`
    pub fn clear_for_error_prompt(&mut self) {
        self.unported(330)
    }
}
