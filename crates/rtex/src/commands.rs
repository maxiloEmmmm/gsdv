//! [15] The command codes (tex.web §207–§210).

#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §207 `active_char`: characters that invoke macros ( .{char`~} )
pub const ACTIVE_CHAR: i32 = 13;
/// §207 `car_ret`: end of line ( `carriage_return`, .{cr}, .{crcr} )
pub const CAR_RET: i32 = 5;
/// §207 `comment`: characters that introduce comments ( .% )
pub const COMMENT: i32 = 14;
/// §207 `delim_num`: specify delimiter numerically ( .{delimiter} )
pub const DELIM_NUM: i32 = 15;
/// §207 `end_match`: end of parameters to macro
pub const END_MATCH: i32 = 14;
/// §207 `endv`: end of <v_j> list in alignment template
pub const ENDV: i32 = 9;
/// §207 `escape`: escape delimiter (called . in {sl The TeX book/})
pub const ESCAPE: i32 = 0;
/// §207 `ignore`: characters to ignore ( .{^^@@} )
pub const IGNORE: i32 = 9;
/// §207 `invalid_char`: characters that shouldn't appear ( .{^^?} )
pub const INVALID_CHAR: i32 = 15;
/// §207 `left_brace`: beginning of a group ( .{ )}
pub const LEFT_BRACE: i32 = 1;
/// §207 `letter`: characters regarded as letters ( .{A..Z}, .{a..z} )
pub const LETTER: i32 = 11;
/// §207 `mac_param`: macro parameter symbol ( .# )
pub const MAC_PARAM: i32 = 6;
/// §207 `match`: match a macro parameter
pub const MATCH: i32 = 13;
/// §207 `math_shift`: mathematics shift character ( . )
pub const MATH_SHIFT: i32 = 3;
/// §207 `max_char_code`: largest catcode for individual characters
pub const MAX_CHAR_CODE: i32 = 15;
/// §207 `other_char`: none of the special character types
pub const OTHER_CHAR: i32 = 12;
/// §207 `out_param`: output a macro parameter
pub const OUT_PARAM: i32 = 5;
/// §207 `par_end`: end of paragraph ( .{par} )
pub const PAR_END: i32 = 13;
/// §207 `relax`: do nothing ( .{relax} )
pub const RELAX: i32 = 0;
/// §207 `right_brace`: ending of a group ( .
pub const RIGHT_BRACE: i32 = 2;
/// §207 `spacer`: characters equivalent to blank space ( .{ } )
pub const SPACER: i32 = 10;
/// §207 `stop`: end of job ( .{end}, .{dump} )
pub const STOP: i32 = 14;
/// §207 `sub_mark`: subscript ( .{char'137} )
pub const SUB_MARK: i32 = 8;
/// §207 `sup_mark`: superscript ( .{char'136} )
pub const SUP_MARK: i32 = 7;
/// §207 `tab_mark`: alignment delimiter ( .&, .{span} )
pub const TAB_MARK: i32 = 4;
/// §208 `above`: generalized fraction ( .{above}, .{atop}, etc.~)
pub const ABOVE: i32 = 52;
/// §208 `accent`: attach accent in text ( .{accent} )
pub const ACCENT: i32 = 45;
/// §208 `after_assignment`: save till assignment is done ( .{afterassignment} )
pub const AFTER_ASSIGNMENT: i32 = 40;
/// §208 `after_group`: save till group is done ( .{aftergroup} )
pub const AFTER_GROUP: i32 = 41;
/// §208 `begin_group`: begin local grouping ( .{begingroup} )
pub const BEGIN_GROUP: i32 = 61;
/// §208 `break_penalty`: additional badness ( .{penalty} )
pub const BREAK_PENALTY: i32 = 42;
/// §208 `case_shift`: force specific case ( .{lowercase}, .{uppercase}~)
pub const CASE_SHIFT: i32 = 57;
/// §208 `char_given`: character code defined by .{chardef}
pub const CHAR_GIVEN: i32 = 68;
/// §208 `char_num`: character specified numerically ( .{char} )
pub const CHAR_NUM: i32 = 16;
/// §208 `discretionary`: discretionary texts ( .{-}, .{discretionary} )
pub const DISCRETIONARY: i32 = 47;
/// §208 `end_cs_name`: end control sequence ( .{endcsname} )
pub const END_CS_NAME: i32 = 67;
/// §208 `end_group`: end local grouping ( .{endgroup} )
pub const END_GROUP: i32 = 62;
/// §208 `eq_no`: equation number ( .{eqno}, .{leqno} )
pub const EQ_NO: i32 = 48;
/// §208 `ex_space`: explicit space ( .{ } )
pub const EX_SPACE: i32 = 64;
/// §208 `extension`: extensions to TeX ( .{write}, .{special}, etc.~)
pub const EXTENSION: i32 = 59;
/// §208 `halign`: horizontal table alignment ( .{halign} )
pub const HALIGN: i32 = 32;
/// §208 `hmove`: horizontal motion ( .{moveleft}, .{moveright} )
pub const HMOVE: i32 = 21;
/// §208 `hrule`: horizontal rule ( .{hrule} )
pub const HRULE: i32 = 36;
/// §208 `hskip`: horizontal glue ( .{hskip}, .{hfil}, etc.~)
pub const HSKIP: i32 = 26;
/// §208 `ignore_spaces`: gobble `spacer` tokens ( .{ignorespaces} )
pub const IGNORE_SPACES: i32 = 39;
/// §208 `in_stream`: files for reading ( .{openin}, .{closein} )
pub const IN_STREAM: i32 = 60;
/// §208 `insert`: vlist inserted in box ( .{insert} )
pub const INSERT: i32 = 37;
/// §208 `ital_corr`: italic correction ( .{/} )
pub const ITAL_CORR: i32 = 44;
/// §208 `kern`: fixed space ( .{kern} )
pub const KERN: i32 = 29;
/// §208 `last_item`: most recent item ( .{lastpenalty},
pub const LAST_ITEM: i32 = 70;
/// §208 `leader_ship`: use a box ( .{shipout}, .{leaders}, etc.~)
pub const LEADER_SHIP: i32 = 31;
/// §208 `left_right`: variable delimiter ( .{left}, .{right} )
pub const LEFT_RIGHT: i32 = 49;
/// §208 `limit_switch`: diddle limit conventions ( .{displaylimits}, etc.~)
pub const LIMIT_SWITCH: i32 = 51;
/// §208 `make_box`: make a box ( .{box}, .{copy}, .{hbox}, etc.~)
pub const MAKE_BOX: i32 = 20;
/// §208 `mark`: mark definition ( .{mark} )
pub const MARK: i32 = 18;
/// §208 `math_accent`: attach accent in math ( .{mathaccent} )
pub const MATH_ACCENT: i32 = 46;
/// §208 `math_char_num`: explicit math code ( .{mathchar} )
pub const MATH_CHAR_NUM: i32 = 17;
/// §208 `math_choice`: choice specification ( .{mathchoice} )
pub const MATH_CHOICE: i32 = 54;
/// §208 `math_comp`: component of formula ( .{mathbin}, etc.~)
pub const MATH_COMP: i32 = 50;
/// §208 `math_given`: math code defined by .{mathchardef}
pub const MATH_GIVEN: i32 = 69;
/// §208 `math_style`: style specification ( .{displaystyle}, etc.~)
pub const MATH_STYLE: i32 = 53;
/// §208 `max_non_prefixed_command`: largest command code that can't be .{global}
pub const MAX_NON_PREFIXED_COMMAND: i32 = 70;
/// §208 `message`: send to user ( .{message}, .{errmessage} )
pub const MESSAGE: i32 = 58;
/// §208 `min_internal`: the smallest code that can follow .{the}
pub const MIN_INTERNAL: i32 = 68;
/// §208 `mkern`: math kern ( .{mkern} )
pub const MKERN: i32 = 30;
/// §208 `mskip`: math glue ( .{mskip} )
pub const MSKIP: i32 = 28;
/// §208 `no_align`: temporary escape from alignment ( .{noalign} )
pub const NO_ALIGN: i32 = 34;
/// §208 `no_boundary`: suppress boundary ligatures ( .{noboundary} )
pub const NO_BOUNDARY: i32 = 65;
/// §208 `non_script`: conditional math glue ( .{nonscript} )
pub const NON_SCRIPT: i32 = 55;
/// §208 `omit`: omit alignment template ( .{omit} )
pub const OMIT: i32 = 63;
/// §208 `radical`: square root and similar signs ( .{radical} )
pub const RADICAL: i32 = 66;
/// §208 `remove_item`: nullify last item ( .{unpenalty},
pub const REMOVE_ITEM: i32 = 25;
/// §208 `start_par`: begin paragraph ( .{indent}, .{noindent} )
pub const START_PAR: i32 = 43;
/// §208 `un_hbox`: unglue a box ( .{unhbox}, .{unhcopy} )
pub const UN_HBOX: i32 = 23;
/// §208 `un_vbox`: unglue a box ( .{unvbox}, .{unvcopy} )
pub const UN_VBOX: i32 = 24;
/// §208 `vadjust`: vlist inserted in enclosing paragraph ( .{vadjust} )
pub const VADJUST: i32 = 38;
/// §208 `valign`: vertical table alignment ( .{valign} )
pub const VALIGN: i32 = 33;
/// §208 `vcenter`: vertically center a vbox ( .{vcenter} )
pub const VCENTER: i32 = 56;
/// §208 `vmove`: vertical motion ( .{raise}, .{lower} )
pub const VMOVE: i32 = 22;
/// §208 `vrule`: vertical rule ( .{vrule} )
pub const VRULE: i32 = 35;
/// §208 `vskip`: vertical glue ( .{vskip}, .{vfil}, etc.~)
pub const VSKIP: i32 = 27;
/// §208 `xray`: peek inside of TeX ( .{show}, .{showbox}, etc.~)
pub const XRAY: i32 = 19;
/// §209 `advance`: advance a register or parameter ( .{advance} )
pub const ADVANCE: i32 = 90;
/// §209 `assign_dimen`: user-defined length ( .{hsize}, etc.~)
pub const ASSIGN_DIMEN: i32 = 74;
/// §209 `assign_font_dimen`: user-defined font dimension ( .{fontdimen} )
pub const ASSIGN_FONT_DIMEN: i32 = 77;
/// §209 `assign_font_int`: user-defined font integer ( .{hyphenchar},
pub const ASSIGN_FONT_INT: i32 = 78;
/// §209 `assign_glue`: user-defined glue ( .{baselineskip}, etc.~)
pub const ASSIGN_GLUE: i32 = 75;
/// §209 `assign_int`: user-defined integer ( .{tolerance}, .{day}, etc.~)
pub const ASSIGN_INT: i32 = 73;
/// §209 `assign_mu_glue`: user-defined muglue ( .{thinmuskip}, etc.~)
pub const ASSIGN_MU_GLUE: i32 = 76;
/// §209 `assign_toks`: special token list ( .{output}, .{everypar}, etc.~)
pub const ASSIGN_TOKS: i32 = 72;
/// §209 `def`: macro definition ( .{def}, .{gdef}, .{xdef}, .{edef} )
pub const DEF: i32 = 97;
/// §209 `def_code`: define a character code ( .{catcode}, etc.~)
pub const DEF_CODE: i32 = 85;
/// §209 `def_family`: declare math fonts ( .{textfont}, etc.~)
pub const DEF_FAMILY: i32 = 86;
/// §209 `def_font`: define a font file ( .{font} )
pub const DEF_FONT: i32 = 88;
/// §209 `divide`: divide a register or parameter ( .{divide} )
pub const DIVIDE: i32 = 92;
/// §209 `hyph_data`: hyphenation data ( .{hyphenation}, .{patterns} )
pub const HYPH_DATA: i32 = 99;
/// §209 `let`: assign a command code ( .{let}, .{futurelet} )
pub const LET: i32 = 94;
/// §209 `max_command`: the largest command code seen at `big_switch`
pub const MAX_COMMAND: i32 = 100;
/// §209 `max_internal`: the largest code that can follow .{the}
pub const MAX_INTERNAL: i32 = 89;
/// §209 `multiply`: multiply a register or parameter ( .{multiply} )
pub const MULTIPLY: i32 = 91;
/// §209 `prefix`: qualify a definition ( .{global}, .{long}, .{outer} )
pub const PREFIX: i32 = 93;
/// §209 `read_to_cs`: read into a control sequence ( .{read} )
pub const READ_TO_CS: i32 = 96;
/// §209 `register`: internal register ( .{count}, .{dimen}, etc.~)
pub const REGISTER: i32 = 89;
/// §209 `set_aux`: specify state info ( .{spacefactor}, .{prevdepth} )
pub const SET_AUX: i32 = 79;
/// §209 `set_box`: set a box ( .{setbox} )
pub const SET_BOX: i32 = 98;
/// §209 `set_box_dimen`: change dimension of box ( .{wd}, .{ht}, .{dp} )
pub const SET_BOX_DIMEN: i32 = 83;
/// §209 `set_font`: set current font ( font identifiers )
pub const SET_FONT: i32 = 87;
/// §209 `set_interaction`: define level of interaction ( .{batchmode}, etc.~)
pub const SET_INTERACTION: i32 = 100;
/// §209 `set_page_dimen`: specify state info ( .{pagegoal}, etc.~)
pub const SET_PAGE_DIMEN: i32 = 81;
/// §209 `set_page_int`: specify state info ( .{deadcycles},
pub const SET_PAGE_INT: i32 = 82;
/// §209 `set_prev_graf`: specify state info ( .{prevgraf} )
pub const SET_PREV_GRAF: i32 = 80;
/// §209 `set_shape`: specify fancy paragraph shape ( .{parshape} )
pub const SET_SHAPE: i32 = 84;
/// §209 `shorthand_def`: code definition ( .{chardef}, .{countdef}, etc.~)
pub const SHORTHAND_DEF: i32 = 95;
/// §209 `toks_register`: token list register ( .{toks} )
pub const TOKS_REGISTER: i32 = 71;
/// §210 `box_ref`: the equivalent points to a box node, or is `null`
pub const BOX_REF: i32 = MAX_COMMAND + 19;
/// §210 `call`: non-long, non-outer control sequence
pub const CALL: i32 = MAX_COMMAND + 11;
/// §210 `convert`: convert to text ( .{number}, .{string}, etc.~)
pub const CONVERT: i32 = MAX_COMMAND + 8;
/// §210 `cs_name`: make a control sequence from tokens ( .{csname} )
pub const CS_NAME: i32 = MAX_COMMAND + 7;
/// §210 `data`: the equivalent is simply a halfword number
pub const DATA: i32 = MAX_COMMAND + 20;
/// §210 `dont_expand`: the following token was marked by .{noexpand}
pub const DONT_EXPAND: i32 = MAX_COMMAND + 16;
/// §210 `end_template`: end of an alignment template
pub const END_TEMPLATE: i32 = MAX_COMMAND + 15;
/// §210 `expand_after`: special expansion ( .{expandafter} )
pub const EXPAND_AFTER: i32 = MAX_COMMAND + 2;
/// §210 `fi_or_else`: delimiters for conditionals ( .{else}, etc.~)
pub const FI_OR_ELSE: i32 = MAX_COMMAND + 6;
/// §210 `glue_ref`: the equivalent points to a glue specification
pub const GLUE_REF: i32 = MAX_COMMAND + 17;
/// §210 `if_test`: conditional text ( .{if}, .{ifcase}, etc.~)
pub const IF_TEST: i32 = MAX_COMMAND + 5;
/// §210 `input`: input a source file ( .{input}, .{endinput} )
pub const INPUT: i32 = MAX_COMMAND + 4;
/// §210 `long_call`: long, non-outer control sequence
pub const LONG_CALL: i32 = MAX_COMMAND + 12;
/// §210 `long_outer_call`: long, outer control sequence
pub const LONG_OUTER_CALL: i32 = MAX_COMMAND + 14;
/// §210 `no_expand`: special nonexpansion ( .{noexpand} )
pub const NO_EXPAND: i32 = MAX_COMMAND + 3;
/// §210 `outer_call`: non-long, outer control sequence
pub const OUTER_CALL: i32 = MAX_COMMAND + 13;
/// §210 `shape_ref`: the equivalent points to a parshape specification
pub const SHAPE_REF: i32 = MAX_COMMAND + 18;
/// §210 `the`: expand an internal quantity ( .{the} )
pub const THE: i32 = MAX_COMMAND + 9;
/// §210 `top_bot_mark`: inserted mark ( .{topmark}, etc.~)
pub const TOP_BOT_MARK: i32 = MAX_COMMAND + 10;
/// §210 `undefined_cs`: initial state of most `eq_type` fields
pub const UNDEFINED_CS: i32 = MAX_COMMAND + 1;
