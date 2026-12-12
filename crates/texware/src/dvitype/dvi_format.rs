//! [3] Device-independent file format, dvitype.web §13–§20: the DVI
//! opcodes and the identification byte.

/// §16 `set_char_0`: typeset character 0 and move right.
pub const SET_CHAR_0: i32 = 0;
/// §16 `set1`: typeset a character and move right.
pub const SET1: i32 = 128;
/// §16 `set_rule`: typeset a rule and move right.
pub const SET_RULE: i32 = 132;
/// §16 `put1`: typeset a character.
pub const PUT1: i32 = 133;
/// §16 `put_rule`: typeset a rule.
pub const PUT_RULE: i32 = 137;
/// §16 `nop`: no operation.
pub const NOP: i32 = 138;
/// §16 `bop`: beginning of page.
pub const BOP: i32 = 139;
/// §16 `eop`: ending of page.
pub const EOP: i32 = 140;
/// §16 `push`: save the current positions.
pub const PUSH: i32 = 141;
/// §16 `pop`: restore previous positions.
pub const POP: i32 = 142;
/// §16 `right1`: move right.
pub const RIGHT1: i32 = 143;
/// §16 `w0`: move right by `w`.
pub const W0: i32 = 147;
/// §16 `w1`: move right and set `w`.
pub const W1: i32 = 148;
/// §16 `x0`: move right by `x`.
pub const X0: i32 = 152;
/// §16 `x1`: move right and set `x`.
pub const X1: i32 = 153;
/// §16 `down1`: move down.
pub const DOWN1: i32 = 157;
/// §16 `y0`: move down by `y`.
pub const Y0: i32 = 161;
/// §16 `y1`: move down and set `y`.
pub const Y1: i32 = 162;
/// §16 `z0`: move down by `z`.
pub const Z0: i32 = 166;
/// §16 `z1`: move down and set `z`.
pub const Z1: i32 = 167;
/// §16 `fnt_num_0`: set current font to 0.
pub const FNT_NUM_0: i32 = 171;
/// §16 `fnt1`: set current font.
pub const FNT1: i32 = 235;
/// §16 `xxx1`: extension to DVI primitives.
pub const XXX1: i32 = 239;
/// §16 `xxx4`: potentially long extension to DVI primitives.
pub const XXX4: i32 = 242;
/// §16 `fnt_def1`: define the meaning of a font number.
pub const FNT_DEF1: i32 = 243;
/// §16 `pre`: preamble.
pub const PRE: i32 = 247;
/// §16 `post`: postamble beginning.
pub const POST: i32 = 248;
/// §16 `post_post`: postamble ending.
pub const POST_POST: i32 = 249;
// §16 `undefined_commands` are 250..255; `match` arms write `250..=255`.

/// §17 `id_byte`: identifies the kind of DVI files described here.
pub const ID_BYTE: i32 = 2;
