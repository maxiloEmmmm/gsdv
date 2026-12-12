//! [25] Expanding the next token (tex.web §366–§401).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §382 `bot_mark_code`: the mark in effect at the current page break
pub const BOT_MARK_CODE: i32 = 2;
/// §382 `first_mark_code`: the first mark between `top_mark` and `bot_mark`
pub const FIRST_MARK_CODE: i32 = 1;
/// §382 `split_bot_mark_code`: the last mark found by .{vsplit}
pub const SPLIT_BOT_MARK_CODE: i32 = 4;
/// §382 `split_first_mark_code`: the first mark found by .{vsplit}
pub const SPLIT_FIRST_MARK_CODE: i32 = 3;
/// §382 `top_mark_code`: the mark in effect at the previous page break
pub const TOP_MARK_CODE: i32 = 0;

impl Globals {
    /// §366 `expand` — `procedure expand;`
    pub fn expand(&mut self) {
        self.unported(366)
    }

    /// §379 `insert_relax` — `procedure insert_relax;`
    pub fn insert_relax(&mut self) {
        self.unported(379)
    }

    /// §380 `get_x_token` — `procedure get_x_token; {sets |cur_cmd|, |cur_chr|, |cur_tok|,`
    pub fn get_x_token(&mut self) {
        self.unported(380)
    }

    /// §381 `x_token` — `procedure x_token;`
    pub fn x_token(&mut self) {
        self.unported(381)
    }

    /// §389 `macro_call` — `procedure macro_call;`
    pub fn macro_call(&mut self) {
        self.unported(389)
    }
}
