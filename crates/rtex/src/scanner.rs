//! [24] Getting the next token (tex.web §332–§365).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// §358 `no_expand_flag`: this characterizes a special variant of `relax`
pub const NO_EXPAND_FLAG: i32 = 257;

impl Globals {
    /// §336 `check_outer_validity` — `procedure check_outer_validity;`
    pub fn check_outer_validity(&mut self) {
        self.unported(336)
    }

    /// §341 `get_next` — `procedure get_next;`
    pub fn get_next(&mut self) {
        self.unported(341)
    }

    /// §363 `firm_up_the_line` — `procedure firm_up_the_line;`
    pub fn firm_up_the_line(&mut self) {
        self.unported(363)
    }

    /// §365 `get_token` — `procedure get_token;`
    pub fn get_token(&mut self) {
        self.unported(365)
    }
}
