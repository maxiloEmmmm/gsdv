//! [39] Breaking paragraphs into lines, continued (tex.web §862–§890).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §877 `post_line_break` — `procedure post_line_break(final_widow_penalty:integer);`
    pub fn post_line_break(&mut self, final_widow_penalty: i32) {
        let _ = (final_widow_penalty,);
        self.unported(877)
    }
}
