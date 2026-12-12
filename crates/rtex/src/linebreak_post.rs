//! [39] Breaking paragraphs into lines, continued (tex.web §862–§890).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

impl Globals {
    /// §877 `post_line_break` — `procedure post_line_break(final_widow_penalty:integer);`
    pub fn post_line_break(&mut self, final_widow_penalty: i32) {
        let _ = (final_widow_penalty,);
        self.unported(877)
    }
}
