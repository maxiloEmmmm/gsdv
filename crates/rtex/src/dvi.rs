//! [31] Device-independent file format (tex.web §583–§591).

#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §586 `bop`: beginning of page
pub const BOP: i32 = 139;
/// §586 `eop`: ending of page
pub const EOP: i32 = 140;
/// §586 `nop`: no operation
pub const NOP: i32 = 138;
/// §586 `pop`: restore previous positions
pub const POP: i32 = 142;
/// §586 `post`: postamble beginning
pub const POST: i32 = 248;
/// §586 `post_post`: postamble ending
pub const POST_POST: i32 = 249;
/// §586 `pre`: preamble
pub const PRE: i32 = 247;
/// §586 `push`: save the current positions
pub const PUSH: i32 = 141;
/// §586 `put_rule`: typeset a rule
pub const PUT_RULE: i32 = 137;
/// §586 `set_rule`: typeset a rule and move right
pub const SET_RULE: i32 = 132;
/// §587 `id_byte`: identifies the kind of .{DVI} files described here
pub const ID_BYTE: i32 = 2;
