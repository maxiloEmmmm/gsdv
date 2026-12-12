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
/// §586 `set_char_0`: typeset character 0 and move right
pub const SET_CHAR_0: i32 = 0;
/// §586 `set1`: typeset a character and move right
pub const SET1: i32 = 128;
/// §586 `right1`: move right
pub const RIGHT1: i32 = 143;
/// §586 `w0`: move right by `w`
pub const W0: i32 = 147;
/// §586 `w1`: move right and set `w`
pub const W1: i32 = 148;
/// §586 `x0`: move right by `x`
pub const X0: i32 = 152;
/// §586 `x1`: move right and set `x`
pub const X1: i32 = 153;
/// §586 `down1`: move down
pub const DOWN1: i32 = 157;
/// §586 `y0`: move down by `y`
pub const Y0: i32 = 161;
/// §586 `y1`: move down and set `y`
pub const Y1: i32 = 162;
/// §586 `z0`: move down by `z`
pub const Z0: i32 = 166;
/// §586 `z1`: move down and set `z`
pub const Z1: i32 = 167;
/// §586 `fnt_num_0`: set current font to 0
pub const FNT_NUM_0: i32 = 171;
/// §586 `fnt1`: set current font
pub const FNT1: i32 = 235;
/// §586 `xxx1`: extension to DVI primitives
pub const XXX1: i32 = 239;
/// §586 `xxx4`: potentially long extension to DVI primitives
pub const XXX4: i32 = 242;
/// §586 `fnt_def1`: define the meaning of a font number
pub const FNT_DEF1: i32 = 243;
