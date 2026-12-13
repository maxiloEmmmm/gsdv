//! [17] The table of equivalents (tex.web §220–§255).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §221 `level_one`: outermost level for defined quantities
pub const LEVEL_ONE: i32 = LEVEL_ZERO + 1;
/// §221 `level_zero`: level for undefined quantities
pub const LEVEL_ZERO: i32 = MIN_QUARTERWORD;
/// §222 `active_base`: beginning of region 1, for active character equivalents
pub const ACTIVE_BASE: i32 = 1;
/// §222 `end_write`: permanent `.{endwrite}'
pub const END_WRITE: i32 = FROZEN_CONTROL_SEQUENCE + 8;
/// §222 `font_id_base`.
pub const FONT_ID_BASE: i32 = FROZEN_NULL_FONT - FONT_BASE;
/// §222 `frozen_control_sequence`: for error recovery
pub const FROZEN_CONTROL_SEQUENCE: i32 = HASH_BASE + HASH_SIZE;
/// §222 `frozen_cr`: permanent `.{cr}'
pub const FROZEN_CR: i32 = FROZEN_CONTROL_SEQUENCE + 1;
/// §222 `frozen_dont_expand`.
pub const FROZEN_DONT_EXPAND: i32 = FROZEN_CONTROL_SEQUENCE + 9;
/// §222 `frozen_end_group`: permanent `.{endgroup}'
pub const FROZEN_END_GROUP: i32 = FROZEN_CONTROL_SEQUENCE + 2;
/// §222 `frozen_end_template`: permanent `.{endtemplate}'
pub const FROZEN_END_TEMPLATE: i32 = FROZEN_CONTROL_SEQUENCE + 5;
/// §222 `frozen_endv`: second permanent `.{endtemplate}'
pub const FROZEN_ENDV: i32 = FROZEN_CONTROL_SEQUENCE + 6;
/// §222 `frozen_fi`: permanent `.{fi}'
pub const FROZEN_FI: i32 = FROZEN_CONTROL_SEQUENCE + 4;
/// §222 `frozen_null_font`.
pub const FROZEN_NULL_FONT: i32 = FROZEN_CONTROL_SEQUENCE + 10;
/// §222 `frozen_protection`: inaccessible but definable
pub const FROZEN_PROTECTION: i32 = FROZEN_CONTROL_SEQUENCE;
/// §222 `frozen_relax`: permanent `.{relax}'
pub const FROZEN_RELAX: i32 = FROZEN_CONTROL_SEQUENCE + 7;
/// §222 `frozen_right`: permanent `.{right}'
pub const FROZEN_RIGHT: i32 = FROZEN_CONTROL_SEQUENCE + 3;
/// §222 `glue_base`: beginning of region 3
pub const GLUE_BASE: i32 = UNDEFINED_CONTROL_SEQUENCE + 1;
/// §222 `hash_base`: beginning of region 2, for the hash table
pub const HASH_BASE: i32 = NULL_CS + 1;
/// §222 `null_cs`: equivalent of .{csnameendcsname}
pub const NULL_CS: i32 = SINGLE_BASE + 256;
/// §222 `single_base`: equivalents of one-character control sequences
pub const SINGLE_BASE: i32 = ACTIVE_BASE + 256;
/// §222 `undefined_control_sequence`: dummy location. tex.web:
/// `frozen_null_font+257`; web2c's tex.ch: `frozen_null_font+max_font_max+1`
/// (a frozen font identifier for every internal font number).
pub const UNDEFINED_CONTROL_SEQUENCE: i32 = FROZEN_NULL_FONT + MAX_FONT_MAX + 1;
/// §224 `above_display_short_skip_code`.
pub const ABOVE_DISPLAY_SHORT_SKIP_CODE: i32 = 5;
/// §224 `above_display_skip_code`: extra glue just above displayed math
pub const ABOVE_DISPLAY_SKIP_CODE: i32 = 3;
/// §224 `baseline_skip_code`: desired glue between baselines
pub const BASELINE_SKIP_CODE: i32 = 1;
/// §224 `below_display_short_skip_code`.
pub const BELOW_DISPLAY_SHORT_SKIP_CODE: i32 = 6;
/// §224 `below_display_skip_code`: extra glue just below displayed math
pub const BELOW_DISPLAY_SKIP_CODE: i32 = 4;
/// §224 `glue_pars`: total number of glue parameters
pub const GLUE_PARS: i32 = 18;
/// §224 `left_skip_code`: glue at left of justified lines
pub const LEFT_SKIP_CODE: i32 = 7;
/// §224 `line_skip_code`: interline glue if `baseline_skip` is infeasible
pub const LINE_SKIP_CODE: i32 = 0;
/// §224 `local_base`: beginning of region 4
pub const LOCAL_BASE: i32 = MU_SKIP_BASE + 256;
/// §224 `med_mu_skip_code`: medium space in math formula
pub const MED_MU_SKIP_CODE: i32 = 16;
/// §224 `mu_skip_base`: table of 256 ``muskip'' registers
pub const MU_SKIP_BASE: i32 = SKIP_BASE + 256;
/// §224 `par_fill_skip_code`: glue on last line of paragraph
pub const PAR_FILL_SKIP_CODE: i32 = 14;
/// §224 `par_skip_code`: extra glue just above a paragraph
pub const PAR_SKIP_CODE: i32 = 2;
/// §224 `right_skip_code`: glue at right of justified lines
pub const RIGHT_SKIP_CODE: i32 = 8;
/// §224 `skip_base`: table of 256 ``skip'' registers
pub const SKIP_BASE: i32 = GLUE_BASE + GLUE_PARS;
/// §224 `space_skip_code`: glue between words (if not `zero_glue`)
pub const SPACE_SKIP_CODE: i32 = 12;
/// §224 `split_top_skip_code`: glue at top of split pages
pub const SPLIT_TOP_SKIP_CODE: i32 = 10;
/// §224 `tab_skip_code`: glue between aligned entries
pub const TAB_SKIP_CODE: i32 = 11;
/// §224 `thick_mu_skip_code`: thick space in math formula
pub const THICK_MU_SKIP_CODE: i32 = 17;
/// §224 `thin_mu_skip_code`: thin space in math formula
pub const THIN_MU_SKIP_CODE: i32 = 15;
/// §224 `top_skip_code`: glue at top of main pages
pub const TOP_SKIP_CODE: i32 = 9;
/// §224 `xspace_skip_code`: glue after sentences (if not `zero_glue`)
pub const XSPACE_SKIP_CODE: i32 = 13;
/// §230 (etex.ch) `box_base=etex_pens`: table of 256 box registers
pub const BOX_BASE: i32 = ETEX_PENS;
/// §230 (etex.ch) `etex_pen_base=toks_base+256`: start of table of
/// e-TeX's penalties
pub const ETEX_PEN_BASE: i32 = TOKS_BASE + 256;
/// §230 (etex.ch) `inter_line_penalties_loc`: additional penalties
/// between lines (`\interlinepenalties`)
pub const INTER_LINE_PENALTIES_LOC: i32 = ETEX_PEN_BASE;
/// §230 (etex.ch) `club_penalties_loc`: penalties for creating club lines
pub const CLUB_PENALTIES_LOC: i32 = ETEX_PEN_BASE + 1;
/// §230 (etex.ch) `widow_penalties_loc`: penalties for creating widow lines
pub const WIDOW_PENALTIES_LOC: i32 = ETEX_PEN_BASE + 2;
/// §230 (etex.ch) `display_widow_penalties_loc`: ditto, just before a display
pub const DISPLAY_WIDOW_PENALTIES_LOC: i32 = ETEX_PEN_BASE + 3;
/// §230 (etex.ch) `etex_pens`: end of table of e-TeX's penalties
pub const ETEX_PENS: i32 = ETEX_PEN_BASE + 4;
/// §230 `cat_code_base`.
pub const CAT_CODE_BASE: i32 = MATH_FONT_BASE + 48;
/// §230 `cur_font_loc`: internal font number outside math mode
pub const CUR_FONT_LOC: i32 = BOX_BASE + 256;
/// §230 `err_help_loc`: points to token list for .{errhelp}
pub const ERR_HELP_LOC: i32 = LOCAL_BASE + 9;
/// §230 `every_cr_loc`: points to token list for .{everycr}
pub const EVERY_CR_LOC: i32 = LOCAL_BASE + 8;
/// §230 `every_display_loc`: points to token list for .{everydisplay}
pub const EVERY_DISPLAY_LOC: i32 = LOCAL_BASE + 4;
/// §230 `every_hbox_loc`: points to token list for .{everyhbox}
pub const EVERY_HBOX_LOC: i32 = LOCAL_BASE + 5;
/// §230 `every_job_loc`: points to token list for .{everyjob}
pub const EVERY_JOB_LOC: i32 = LOCAL_BASE + 7;
/// §230 `every_math_loc`: points to token list for .{everymath}
pub const EVERY_MATH_LOC: i32 = LOCAL_BASE + 3;
/// §230 `every_par_loc`: points to token list for .{everypar}
pub const EVERY_PAR_LOC: i32 = LOCAL_BASE + 2;
/// §230 `every_vbox_loc`: points to token list for .{everyvbox}
pub const EVERY_VBOX_LOC: i32 = LOCAL_BASE + 6;
/// §230 `int_base`: beginning of region 5
pub const INT_BASE: i32 = MATH_CODE_BASE + 256;
/// §230 `lc_code_base`: table of 256 lowercase mappings
pub const LC_CODE_BASE: i32 = CAT_CODE_BASE + 256;
/// §230 `math_code_base`: table of 256 math mode mappings
pub const MATH_CODE_BASE: i32 = SF_CODE_BASE + 256;
/// §230 `math_font_base`: table of 48 math font numbers
pub const MATH_FONT_BASE: i32 = CUR_FONT_LOC + 1;
/// §230 `output_routine_loc`: points to token list for .{output}
pub const OUTPUT_ROUTINE_LOC: i32 = LOCAL_BASE + 1;
/// §230 `par_shape_loc`: specifies paragraph shape
pub const PAR_SHAPE_LOC: i32 = LOCAL_BASE;
/// §230 `sf_code_base`: table of 256 spacefactor mappings
pub const SF_CODE_BASE: i32 = UC_CODE_BASE + 256;
/// §230 (etex.ch) `tex_toks=local_base+10`: end of TeX's token list
/// parameters
pub const TEX_TOKS: i32 = LOCAL_BASE + 10;
/// §230 (etex.ch) `etex_toks_base=tex_toks`: base for e-TeX's token list
/// parameters
pub const ETEX_TOKS_BASE: i32 = TEX_TOKS;
/// §230 (etex.ch) `every_eof_loc`: points to token list for `\everyeof`
pub const EVERY_EOF_LOC: i32 = ETEX_TOKS_BASE;
/// §230 (etex.ch) `etex_toks=etex_toks_base+1`: end of e-TeX's token list
/// parameters
pub const ETEX_TOKS: i32 = ETEX_TOKS_BASE + 1;
/// §230 (etex.ch) `toks_base=etex_toks`: table of 256 token list registers
pub const TOKS_BASE: i32 = ETEX_TOKS;
/// §230 `uc_code_base`: table of 256 uppercase mappings
pub const UC_CODE_BASE: i32 = LC_CODE_BASE + 256;
/// §232 `null_font`.
pub const NULL_FONT: i32 = FONT_BASE;
/// §232 `var_code`: math code meaning ``use the current family''
pub const VAR_CODE: i32 = 0o70000;
/// §236 `adj_demerits_code`: demerits for adjacent incompatible lines
pub const ADJ_DEMERITS_CODE: i32 = 16;
/// §236 `bin_op_penalty_code`: penalty for breaking after a binary operation
pub const BIN_OP_PENALTY_CODE: i32 = 9;
/// §236 `broken_penalty_code`: penalty for breaking a page at a broken line
pub const BROKEN_PENALTY_CODE: i32 = 8;
/// §236 `club_penalty_code`: penalty for creating a club line
pub const CLUB_PENALTY_CODE: i32 = 5;
/// §236 `count_base`: 256 user .{count} registers
pub const COUNT_BASE: i32 = INT_BASE + INT_PARS;
/// §236 `cur_fam_code`: current family
pub const CUR_FAM_CODE: i32 = 44;
/// §236 `day_code`: current day of the month
pub const DAY_CODE: i32 = 21;
/// §236 `default_hyphen_char_code`: value of .{hyphenchar} when a font is loaded
pub const DEFAULT_HYPHEN_CHAR_CODE: i32 = 46;
/// §236 `default_skew_char_code`: value of .{skewchar} when a font is loaded
pub const DEFAULT_SKEW_CHAR_CODE: i32 = 47;
/// §236 `del_code_base`: 256 delimiter code mappings
pub const DEL_CODE_BASE: i32 = COUNT_BASE + 256;
/// §236 `delimiter_factor_code`: ratio for variable-size delimiters
pub const DELIMITER_FACTOR_CODE: i32 = 18;
/// §236 `dimen_base`: beginning of region 6
pub const DIMEN_BASE: i32 = DEL_CODE_BASE + 256;
/// §236 `display_widow_penalty_code`: ditto, just before a display
pub const DISPLAY_WIDOW_PENALTY_CODE: i32 = 7;
/// §236 `double_hyphen_demerits_code`: demerits for double hyphen break
pub const DOUBLE_HYPHEN_DEMERITS_CODE: i32 = 14;
/// §236 `end_line_char_code`: character placed at the right end of the buffer
pub const END_LINE_CHAR_CODE: i32 = 48;
/// §236 `error_context_lines_code`: maximum intermediate line pairs shown
pub const ERROR_CONTEXT_LINES_CODE: i32 = 54;
/// §236 `escape_char_code`: escape character for token output
pub const ESCAPE_CHAR_CODE: i32 = 45;
/// §236 `ex_hyphen_penalty_code`: penalty for break after explicit hyphen
pub const EX_HYPHEN_PENALTY_CODE: i32 = 4;
/// §236 `final_hyphen_demerits_code`: demerits for final hyphen break
pub const FINAL_HYPHEN_DEMERITS_CODE: i32 = 15;
/// §236 `floating_penalty_code`: penalty for insertions held over after a split
pub const FLOATING_PENALTY_CODE: i32 = 42;
/// §236 `global_defs_code`: override .{global} specifications
pub const GLOBAL_DEFS_CODE: i32 = 43;
/// §236 `hang_after_code`: hanging indentation changes after this many lines
pub const HANG_AFTER_CODE: i32 = 41;
/// §236 `hbadness_code`: hboxes exceeding this badness will be shown by `hpack`
pub const HBADNESS_CODE: i32 = 26;
/// §236 `holding_inserts_code`: do not remove insertion nodes from .{box255}
pub const HOLDING_INSERTS_CODE: i32 = 53;
/// §236 `hyphen_penalty_code`: penalty for break after discretionary hyphen
pub const HYPHEN_PENALTY_CODE: i32 = 3;
/// §236 `int_pars`: total number of integer parameters
pub const INT_PARS: i32 = ETEX_INT_PARS;
/// §236 (etex.ch) `tex_int_pars=55`: total number of TeX's integer parameters
pub const TEX_INT_PARS: i32 = 55;
/// §236 (etex.ch) `etex_int_base=tex_int_pars`: base for e-TeX's integer
/// parameters
pub const ETEX_INT_BASE: i32 = TEX_INT_PARS;
/// §236 (etex.ch) `tracing_assigns_code`: show assignments
pub const TRACING_ASSIGNS_CODE: i32 = ETEX_INT_BASE;
/// §236 (etex.ch) `tracing_groups_code`: show save/restore groups
pub const TRACING_GROUPS_CODE: i32 = ETEX_INT_BASE + 1;
/// §236 (etex.ch) `tracing_ifs_code`: show conditionals
pub const TRACING_IFS_CODE: i32 = ETEX_INT_BASE + 2;
/// §236 (etex.ch) `tracing_scan_tokens_code`: show pseudo file open and close
pub const TRACING_SCAN_TOKENS_CODE: i32 = ETEX_INT_BASE + 3;
/// §236 (etex.ch) `tracing_nesting_code`: show incomplete groups and ifs
/// within files
pub const TRACING_NESTING_CODE: i32 = ETEX_INT_BASE + 4;
/// §236 (etex.ch) `pre_display_direction_code`: text direction preceding
/// a display
pub const PRE_DISPLAY_DIRECTION_CODE: i32 = ETEX_INT_BASE + 5;
/// §236 (etex.ch) `last_line_fit_code`: adjustment for last line of paragraph
pub const LAST_LINE_FIT_CODE: i32 = ETEX_INT_BASE + 6;
/// §236 (etex.ch) `saving_vdiscards_code`: save items discarded from vlists
pub const SAVING_VDISCARDS_CODE: i32 = ETEX_INT_BASE + 7;
/// §236 (etex.ch) `saving_hyph_codes_code`: save hyphenation codes for
/// languages
pub const SAVING_HYPH_CODES_CODE: i32 = ETEX_INT_BASE + 8;
/// §236 (etex.ch) `eTeX_state_code`: e-TeX state variables
pub const ETEX_STATE_CODE: i32 = ETEX_INT_BASE + 9;
/// §236 (etex.ch) `etex_int_pars=eTeX_state_code+eTeX_states`: total number
/// of e-TeX's integer parameters
pub const ETEX_INT_PARS: i32 = ETEX_STATE_CODE + ETEX_STATES;
/// §236 `inter_line_penalty_code`: additional penalty between lines
pub const INTER_LINE_PENALTY_CODE: i32 = 13;
/// §236 `language_code`: current hyphenation table
pub const LANGUAGE_CODE: i32 = 50;
/// §236 `left_hyphen_min_code`: minimum left hyphenation fragment size
pub const LEFT_HYPHEN_MIN_CODE: i32 = 51;
/// §236 `line_penalty_code`: added to the badness of every line
pub const LINE_PENALTY_CODE: i32 = 2;
/// §236 `looseness_code`: change in number of lines for a paragraph
pub const LOOSENESS_CODE: i32 = 19;
/// §236 `mag_code`: magnification ratio
pub const MAG_CODE: i32 = 17;
/// §236 `max_dead_cycles_code`: bound on consecutive dead cycles of output
pub const MAX_DEAD_CYCLES_CODE: i32 = 40;
/// §236 `month_code`: current month of the year
pub const MONTH_CODE: i32 = 22;
/// §236 `new_line_char_code`: character that prints as `print_ln`
pub const NEW_LINE_CHAR_CODE: i32 = 49;
/// §236 `output_penalty_code`: penalty found at current page break
pub const OUTPUT_PENALTY_CODE: i32 = 39;
/// §236 `pausing_code`: pause after each line is read from a file
pub const PAUSING_CODE: i32 = 28;
/// §236 `post_display_penalty_code`.
pub const POST_DISPLAY_PENALTY_CODE: i32 = 12;
/// §236 `pre_display_penalty_code`.
pub const PRE_DISPLAY_PENALTY_CODE: i32 = 11;
/// §236 `pretolerance_code`: badness tolerance before hyphenation
pub const PRETOLERANCE_CODE: i32 = 0;
/// §236 `rel_penalty_code`: penalty for breaking after a relation
pub const REL_PENALTY_CODE: i32 = 10;
/// §236 `right_hyphen_min_code`: minimum right hyphenation fragment size
pub const RIGHT_HYPHEN_MIN_CODE: i32 = 52;
/// §236 `show_box_breadth_code`: nodes per level in `show_box`
pub const SHOW_BOX_BREADTH_CODE: i32 = 24;
/// §236 `show_box_depth_code`: maximum level in `show_box`
pub const SHOW_BOX_DEPTH_CODE: i32 = 25;
/// §236 `time_code`: current time of day
pub const TIME_CODE: i32 = 20;
/// §236 `tolerance_code`: badness tolerance after hyphenation
pub const TOLERANCE_CODE: i32 = 1;
/// §236 `tracing_commands_code`: show command codes at `big_switch`
pub const TRACING_COMMANDS_CODE: i32 = 36;
/// §236 `tracing_lost_chars_code`: show characters that aren't in the font
pub const TRACING_LOST_CHARS_CODE: i32 = 35;
/// §236 `tracing_macros_code`: show macros as they are being expanded
pub const TRACING_MACROS_CODE: i32 = 30;
/// §236 `tracing_online_code`: show diagnostic output on terminal
pub const TRACING_ONLINE_CODE: i32 = 29;
/// §236 `tracing_output_code`: show boxes when they are shipped out
pub const TRACING_OUTPUT_CODE: i32 = 34;
/// §236 `tracing_pages_code`: show page-break calculations
pub const TRACING_PAGES_CODE: i32 = 33;
/// §236 `tracing_paragraphs_code`: show line-break calculations
pub const TRACING_PARAGRAPHS_CODE: i32 = 32;
/// §236 `tracing_restores_code`: show equivalents when they are restored
pub const TRACING_RESTORES_CODE: i32 = 37;
/// §236 `tracing_stats_code`: show memory usage if TeX knows it
pub const TRACING_STATS_CODE: i32 = 31;
/// §236 `uc_hyph_code`: hyphenate words beginning with a capital letter
pub const UC_HYPH_CODE: i32 = 38;
/// §236 `vbadness_code`: vboxes exceeding this badness will be shown by `vpack`
pub const VBADNESS_CODE: i32 = 27;
/// §236 `widow_penalty_code`: penalty for creating a widow line
pub const WIDOW_PENALTY_CODE: i32 = 6;
/// §236 `year_code`: current year of our Lord
pub const YEAR_CODE: i32 = 23;
/// §247 `box_max_depth_code`: maximum depth of explicit vboxes
pub const BOX_MAX_DEPTH_CODE: i32 = 7;
/// §247 `delimiter_shortfall_code`: maximum amount uncovered by variable delimiters
pub const DELIMITER_SHORTFALL_CODE: i32 = 10;
/// §247 `dimen_pars`: total number of dimension parameters
pub const DIMEN_PARS: i32 = 21;
/// §247 `display_indent_code`: indentation of line for displayed equation
pub const DISPLAY_INDENT_CODE: i32 = 15;
/// §247 `display_width_code`: length of line for displayed equation
pub const DISPLAY_WIDTH_CODE: i32 = 14;
/// §247 `emergency_stretch_code`: reduces badnesses on final pass of line-breaking
pub const EMERGENCY_STRETCH_CODE: i32 = 20;
/// §247 `eqtb_size`: largest subscript of `eqtb`
pub const EQTB_SIZE: i32 = SCALED_BASE + 255;
/// §247 `h_offset_code`: amount of horizontal offset when shipping pages out
pub const H_OFFSET_CODE: i32 = 18;
/// §247 `hang_indent_code`: amount of hanging indentation
pub const HANG_INDENT_CODE: i32 = 17;
/// §247 `hfuzz_code`: tolerance for overfull hbox messages
pub const HFUZZ_CODE: i32 = 8;
/// §247 `hsize_code`: line width in horizontal mode
pub const HSIZE_CODE: i32 = 3;
/// §247 `line_skip_limit_code`: threshold for `line_skip` instead of `baseline_skip`
pub const LINE_SKIP_LIMIT_CODE: i32 = 2;
/// §247 `math_surround_code`: space around math in text
pub const MATH_SURROUND_CODE: i32 = 1;
/// §247 `max_depth_code`: maximum depth of boxes on main pages
pub const MAX_DEPTH_CODE: i32 = 5;
/// §247 `null_delimiter_space_code`: blank space in null delimiters
pub const NULL_DELIMITER_SPACE_CODE: i32 = 11;
/// §247 `overfull_rule_code`: width of rule that identifies overfull hboxes
pub const OVERFULL_RULE_CODE: i32 = 16;
/// §247 `par_indent_code`: indentation of paragraphs
pub const PAR_INDENT_CODE: i32 = 0;
/// §247 `pre_display_size_code`: length of text preceding a display
pub const PRE_DISPLAY_SIZE_CODE: i32 = 13;
/// §247 `scaled_base`.
pub const SCALED_BASE: i32 = DIMEN_BASE + DIMEN_PARS;
/// §247 `script_space_code`: extra space after subscript or superscript
pub const SCRIPT_SPACE_CODE: i32 = 12;
/// §247 `split_max_depth_code`: maximum depth of boxes on split pages
pub const SPLIT_MAX_DEPTH_CODE: i32 = 6;
/// §247 `v_offset_code`: amount of vertical offset when shipping pages out
pub const V_OFFSET_CODE: i32 = 19;
/// §247 `vfuzz_code`: tolerance for overfull vbox messages
pub const VFUZZ_CODE: i32 = 9;
/// §247 `vsize_code`: page height in vertical mode
pub const VSIZE_CODE: i32 = 4;

/// §225/§226 names of the glue parameters, indexed by `..._skip_code`
/// (`line_skip_code=0` … `thick_mu_skip_code=17`).
pub const GLUE_PAR_NAMES: [&str; GLUE_PARS as usize] = [
    "lineskip",
    "baselineskip",
    "parskip",
    "abovedisplayskip",
    "belowdisplayskip",
    "abovedisplayshortskip",
    "belowdisplayshortskip",
    "leftskip",
    "rightskip",
    "topskip",
    "splittopskip",
    "tabskip",
    "spaceskip",
    "xspaceskip",
    "parfillskip",
    "thinmuskip",
    "medmuskip",
    "thickmuskip",
];

/// §237/§238 names of the integer parameters, indexed by `..._code`
/// (`pretolerance_code=0` … `error_context_lines_code=54`), followed by
/// etex.ch's `Cases for print_param` (§1390, §1431):
/// `tracing_assigns_code=55` … `eTeX_state_code+TeXXeT_code=64`.
pub const INT_PAR_NAMES: [&str; INT_PARS as usize] = [
    "pretolerance",
    "tolerance",
    "linepenalty",
    "hyphenpenalty",
    "exhyphenpenalty",
    "clubpenalty",
    "widowpenalty",
    "displaywidowpenalty",
    "brokenpenalty",
    "binoppenalty",
    "relpenalty",
    "predisplaypenalty",
    "postdisplaypenalty",
    "interlinepenalty",
    "doublehyphendemerits",
    "finalhyphendemerits",
    "adjdemerits",
    "mag",
    "delimiterfactor",
    "looseness",
    "time",
    "day",
    "month",
    "year",
    "showboxbreadth",
    "showboxdepth",
    "hbadness",
    "vbadness",
    "pausing",
    "tracingonline",
    "tracingmacros",
    "tracingstats",
    "tracingparagraphs",
    "tracingpages",
    "tracingoutput",
    "tracinglostchars",
    "tracingcommands",
    "tracingrestores",
    "uchyph",
    "outputpenalty",
    "maxdeadcycles",
    "hangafter",
    "floatingpenalty",
    "globaldefs",
    "fam",
    "escapechar",
    "defaulthyphenchar",
    "defaultskewchar",
    "endlinechar",
    "newlinechar",
    "language",
    "lefthyphenmin",
    "righthyphenmin",
    "holdinginserts",
    "errorcontextlines",
    "tracingassigns",
    "tracinggroups",
    "tracingifs",
    "tracingscantokens",
    "tracingnesting",
    "predisplaydirection",
    "lastlinefit",
    "savingvdiscards",
    "savinghyphcodes",
    "TeXXeTstate",
];

/// §247/§248 names of the dimension parameters, indexed by `..._code`
/// (`par_indent_code=0` … `emergency_stretch_code=20`).
pub const DIMEN_PAR_NAMES: [&str; DIMEN_PARS as usize] = [
    "parindent",
    "mathsurround",
    "lineskiplimit",
    "hsize",
    "vsize",
    "maxdepth",
    "splitmaxdepth",
    "boxmaxdepth",
    "hfuzz",
    "vfuzz",
    "delimitershortfall",
    "nulldelimiterspace",
    "scriptspace",
    "predisplaysize",
    "displaywidth",
    "displayindent",
    "overfullrule",
    "hangindent",
    "hoffset",
    "voffset",
    "emergencystretch",
];

/// Days from 1970-01-01 to the civil date, the inverse used by
/// `fix_date_and_time`. Example: `civil_from_days(0) -> (1970, 1, 1)`.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

impl Globals {
    /// §225 `print_skip_param`: prints the name of glue parameter `n`.
    /// Example: `print_skip_param(baseline_skip_code)` -> `\baselineskip`.
    pub fn print_skip_param(&mut self, n: i32) {
        if (0..GLUE_PARS).contains(&n) {
            self.print_esc(GLUE_PAR_NAMES[n as usize]);
        } else {
            self.print("[unknown glue parameter!]");
        }
    }

    /// §237 `print_param`: prints the name of integer parameter `n`.
    /// Example: `print_param(mag_code)` -> `\mag`.
    pub fn print_param(&mut self, n: i32) {
        if (0..INT_PARS).contains(&n) {
            self.print_esc(INT_PAR_NAMES[n as usize]);
        } else {
            self.print("[unknown integer parameter!]");
        }
    }

    /// §241 `fix_date_and_time`: establishes `\time`, `\day`, `\month`,
    /// `\year`. tex.web leaves the clock to the system; rtex reads the
    /// system clock (UTC) through `std::time`.
    /// Example: 2026-12-12 05:30 UTC -> `\time=330`, `\day=12`.
    pub fn fix_date_and_time(&mut self) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let (y, m, d) = civil_from_days(secs.div_euclid(86400));
        self.sys_time = (secs.rem_euclid(86400) / 60) as i32;
        self.sys_day = d as i32;
        self.sys_month = m as i32;
        self.sys_year = y as i32;
        self.set_time(self.sys_time); // minutes since midnight
        self.set_day(self.sys_day); // day of the month
        self.set_month(self.sys_month); // month of the year
        self.set_year(self.sys_year); // Anno Domini
    }

    /// §245 `begin_diagnostic`: prepare to do some tracing.
    /// Example: `\tracingonline=0` -> tracing goes to the log only.
    pub fn begin_diagnostic(&mut self) {
        self.old_setting = self.selector;
        if self.tracing_online() <= 0 && self.selector == TERM_AND_LOG {
            self.selector -= 1;
            if self.history == SPOTLESS {
                self.history = WARNING_ISSUED;
            }
        }
    }

    /// §245 `end_diagnostic`: restore proper conditions after tracing.
    /// Example: `end_diagnostic(false)` -> back to `old_setting`.
    pub fn end_diagnostic(&mut self, blank_line: bool) {
        self.print_nl("");
        if blank_line {
            self.print_ln();
        }
        self.selector = self.old_setting;
    }

    /// §247 `print_length_param`: prints the name of dimen parameter `n`.
    /// Example: `print_length_param(hsize_code)` -> `\hsize`.
    pub fn print_length_param(&mut self, n: i32) {
        if (0..DIMEN_PARS).contains(&n) {
            self.print_esc(DIMEN_PAR_NAMES[n as usize]);
        } else {
            self.print("[unknown dimen parameter!]");
        }
    }

    /// §252 `show_eqtb`: displays the contents of `eqtb[n]` symbolically
    /// (used by `\tracingrestores`).
    /// Example: `show_eqtb(int_base+mag_code)` -> `\mag=1000`.
    pub fn show_eqtb(&mut self, n: i32) {
        if n < ACTIVE_BASE {
            self.print_char(b'?' as i32); // this can't happen
        } else if n < GLUE_BASE {
            // §223 Show equivalent n, in region 1 or 2
            self.sprint_cs(n);
            self.print_char(b'=' as i32);
            self.print_cmd_chr(self.eq_type(n), self.equiv(n));
            if self.eq_type(n) >= CALL {
                self.print_char(b':' as i32);
                self.show_token_list(self.link(self.equiv(n)), NULL, 32);
            }
        } else if n < LOCAL_BASE {
            // §229 Show equivalent n, in region 3
            if n < SKIP_BASE {
                self.print_skip_param(n - GLUE_BASE);
                self.print_char(b'=' as i32);
                if n < GLUE_BASE + THIN_MU_SKIP_CODE {
                    self.print_spec(self.equiv(n), "pt");
                } else {
                    self.print_spec(self.equiv(n), "mu");
                }
            } else if n < MU_SKIP_BASE {
                self.print_esc("skip");
                self.print_int(n - SKIP_BASE);
                self.print_char(b'=' as i32);
                self.print_spec(self.equiv(n), "pt");
            } else {
                self.print_esc("muskip");
                self.print_int(n - MU_SKIP_BASE);
                self.print_char(b'=' as i32);
                self.print_spec(self.equiv(n), "mu");
            }
        } else if n < INT_BASE {
            // §233 Show equivalent n, in region 4
            if n == PAR_SHAPE_LOC || (n >= ETEX_PEN_BASE && n < ETEX_PENS) {
                // etex.ch: \parshape and the e-TeX penalties arrays
                self.print_cmd_chr(SET_SHAPE, n);
                self.print_char(b'=' as i32);
                if self.equiv(n) == NULL {
                    self.print_char(b'0' as i32);
                } else if n > PAR_SHAPE_LOC {
                    let e = self.equiv(n);
                    self.print_int(self.penalty(e));
                    self.print_char(b' ' as i32);
                    self.print_int(self.penalty(e + 1));
                    if self.penalty(e) > 1 {
                        self.print_esc("ETC.");
                    }
                } else {
                    self.print_int(self.info(self.par_shape_ptr()));
                }
            } else if n < TOKS_BASE {
                self.print_cmd_chr(ASSIGN_TOKS, n);
                self.print_char(b'=' as i32);
                if self.equiv(n) != NULL {
                    self.show_token_list(self.link(self.equiv(n)), NULL, 32);
                }
            } else if n < BOX_BASE {
                self.print_esc("toks");
                self.print_int(n - TOKS_BASE);
                self.print_char(b'=' as i32);
                if self.equiv(n) != NULL {
                    self.show_token_list(self.link(self.equiv(n)), NULL, 32);
                }
            } else if n < CUR_FONT_LOC {
                self.print_esc("box");
                self.print_int(n - BOX_BASE);
                self.print_char(b'=' as i32);
                if self.equiv(n) == NULL {
                    self.print("void");
                } else {
                    self.depth_threshold = 0;
                    self.breadth_max = 1;
                    self.show_node_list(self.equiv(n));
                }
            } else if n < CAT_CODE_BASE {
                // §234 Show the font identifier in eqtb[n]
                if n == CUR_FONT_LOC {
                    self.print("current font");
                } else if n < MATH_FONT_BASE + 16 {
                    self.print_esc("textfont");
                    self.print_int(n - MATH_FONT_BASE);
                } else if n < MATH_FONT_BASE + 32 {
                    self.print_esc("scriptfont");
                    self.print_int(n - MATH_FONT_BASE - 16);
                } else {
                    self.print_esc("scriptscriptfont");
                    self.print_int(n - MATH_FONT_BASE - 32);
                }
                self.print_char(b'=' as i32);
                self.print_esc(self.hash[FONT_ID_BASE + self.equiv(n)].rh());
                // that's font_id_text(equiv(n))
            } else {
                // §235 Show the halfword code in eqtb[n]
                if n < MATH_CODE_BASE {
                    if n < LC_CODE_BASE {
                        self.print_esc("catcode");
                        self.print_int(n - CAT_CODE_BASE);
                    } else if n < UC_CODE_BASE {
                        self.print_esc("lccode");
                        self.print_int(n - LC_CODE_BASE);
                    } else if n < SF_CODE_BASE {
                        self.print_esc("uccode");
                        self.print_int(n - UC_CODE_BASE);
                    } else {
                        self.print_esc("sfcode");
                        self.print_int(n - SF_CODE_BASE);
                    }
                    self.print_char(b'=' as i32);
                    self.print_int(self.equiv(n));
                } else {
                    self.print_esc("mathcode");
                    self.print_int(n - MATH_CODE_BASE);
                    self.print_char(b'=' as i32);
                    self.print_int(ho(self.equiv(n)));
                }
            }
        } else if n < DIMEN_BASE {
            // §242 Show equivalent n, in region 5
            if n < COUNT_BASE {
                self.print_param(n - INT_BASE);
            } else if n < DEL_CODE_BASE {
                self.print_esc("count");
                self.print_int(n - COUNT_BASE);
            } else {
                self.print_esc("delcode");
                self.print_int(n - DEL_CODE_BASE);
            }
            self.print_char(b'=' as i32);
            self.print_int(self.eqtb[n].int());
        } else if n <= EQTB_SIZE {
            // §251 Show equivalent n, in region 6
            if n < SCALED_BASE {
                self.print_length_param(n - DIMEN_BASE);
            } else {
                self.print_esc("dimen");
                self.print_int(n - SCALED_BASE);
            }
            self.print_char(b'=' as i32);
            self.print_scaled(self.eqtb[n].sc());
            self.print("pt");
        } else {
            self.print_char(b'?' as i32); // this can't happen either
        }
    }
}

/// Declares a getter/setter pair for a parameterless WEB macro naming one
/// `eqtb` word, such as `@d tracing_online==int_par(tracing_online_code)`.
/// `int`, `sc` and `equiv` all live in the `rh` view (see `packed.rs`).
///
/// Example: `eqtb_param!(/// §236 mag, mag, set_mag, INT_BASE + MAG_CODE);`
#[macro_export]
macro_rules! eqtb_param {
    ($(#[$m:meta])* $get:ident, $set:ident, $loc:expr) => {
        $(#[$m])*
        #[inline]
        pub fn $get(&self) -> i32 {
            self.eqtb[$loc].rh()
        }
        $(#[$m])*
        #[inline]
        pub fn $set(&mut self, v: i32) {
            self.eqtb[$loc].set_rh(v)
        }
    };
}

/// §221 `eq_level_field(#)==#.hh.b1`. Example: level of a saved word.
#[inline]
pub fn eq_level_field(w: MemoryWord) -> i32 {
    w.b1()
}
/// §221 `eq_type_field(#)==#.hh.b0`. Example: command code of a saved word.
#[inline]
pub fn eq_type_field(w: MemoryWord) -> i32 {
    w.b0()
}
/// §221 `equiv_field(#)==#.hh.rh`. Example: equivalent of a saved word.
#[inline]
pub fn equiv_field(w: MemoryWord) -> i32 {
    w.rh()
}

impl Globals {
    /// §221 `eq_level(#)==eq_level_field(eqtb[#])`: level of definition.
    #[inline]
    pub fn eq_level(&self, p: i32) -> i32 {
        self.eqtb[p].b1()
    }
    /// §221 set `eq_level(#)`.
    #[inline]
    pub fn set_eq_level(&mut self, p: i32, v: i32) {
        self.eqtb[p].set_b1(v)
    }
    /// §221 `eq_type(#)==eq_type_field(eqtb[#])`: command code for equivalent.
    #[inline]
    pub fn eq_type(&self, p: i32) -> i32 {
        self.eqtb[p].b0()
    }
    /// §221 set `eq_type(#)`.
    #[inline]
    pub fn set_eq_type(&mut self, p: i32, v: i32) {
        self.eqtb[p].set_b0(v)
    }
    /// §221 `equiv(#)==equiv_field(eqtb[#])`: equivalent value.
    #[inline]
    pub fn equiv(&self, p: i32) -> i32 {
        self.eqtb[p].rh()
    }
    /// §221 set `equiv(#)`.
    #[inline]
    pub fn set_equiv(&mut self, p: i32, v: i32) {
        self.eqtb[p].set_rh(v)
    }
    /// §224 `skip(#)==equiv(skip_base+#)`: `mem` location of glue specification.
    #[inline]
    pub fn skip(&self, n: i32) -> i32 {
        self.equiv(SKIP_BASE + n)
    }
    /// §224 `mu_skip(#)==equiv(mu_skip_base+#)`: `mem` location of math glue spec.
    #[inline]
    pub fn mu_skip(&self, n: i32) -> i32 {
        self.equiv(MU_SKIP_BASE + n)
    }
    /// §224 `glue_par(#)==equiv(glue_base+#)`: `mem` location of glue specification.
    #[inline]
    pub fn glue_par(&self, n: i32) -> i32 {
        self.equiv(GLUE_BASE + n)
    }
    /// §230 `toks(#)==equiv(toks_base+#)`.
    #[inline]
    pub fn toks(&self, n: i32) -> i32 {
        self.equiv(TOKS_BASE + n)
    }
    /// §230 `box(#)==equiv(box_base+#)` (`box` is a Rust keyword, hence `box_`).
    #[inline]
    pub fn box_(&self, n: i32) -> i32 {
        self.equiv(BOX_BASE + n)
    }
    /// §230 set `box(#)` (tex.web assigns `box(n):=null` directly).
    #[inline]
    pub fn set_box(&mut self, n: i32, v: i32) {
        self.set_equiv(BOX_BASE + n, v)
    }
    /// §230 `fam_fnt(#)==equiv(math_font_base+#)`.
    #[inline]
    pub fn fam_fnt(&self, n: i32) -> i32 {
        self.equiv(MATH_FONT_BASE + n)
    }
    /// §230 `cat_code(#)==equiv(cat_code_base+#)`.
    #[inline]
    pub fn cat_code(&self, n: i32) -> i32 {
        self.equiv(CAT_CODE_BASE + n)
    }
    /// §230 `lc_code(#)==equiv(lc_code_base+#)`.
    #[inline]
    pub fn lc_code(&self, n: i32) -> i32 {
        self.equiv(LC_CODE_BASE + n)
    }
    /// §230 `uc_code(#)==equiv(uc_code_base+#)`.
    #[inline]
    pub fn uc_code(&self, n: i32) -> i32 {
        self.equiv(UC_CODE_BASE + n)
    }
    /// §230 `sf_code(#)==equiv(sf_code_base+#)`.
    #[inline]
    pub fn sf_code(&self, n: i32) -> i32 {
        self.equiv(SF_CODE_BASE + n)
    }
    /// §230 `math_code(#)==equiv(math_code_base+#)`.
    #[inline]
    pub fn math_code(&self, n: i32) -> i32 {
        self.equiv(MATH_CODE_BASE + n)
    }
    /// §236 `del_code(#)==eqtb[del_code_base+#].int`.
    #[inline]
    pub fn del_code(&self, n: i32) -> i32 {
        self.eqtb[DEL_CODE_BASE + n].int()
    }
    /// §236 `count(#)==eqtb[count_base+#].int`.
    #[inline]
    pub fn count(&self, n: i32) -> i32 {
        self.eqtb[COUNT_BASE + n].int()
    }
    /// §236 `int_par(#)==eqtb[int_base+#].int`: an integer parameter.
    #[inline]
    pub fn int_par(&self, n: i32) -> i32 {
        self.eqtb[INT_BASE + n].int()
    }
    /// §247 `dimen(#)==eqtb[scaled_base+#].sc`.
    #[inline]
    pub fn dimen(&self, n: i32) -> i32 {
        self.eqtb[SCALED_BASE + n].sc()
    }
    /// §247 `dimen_par(#)==eqtb[dimen_base+#].sc`: a scaled quantity.
    #[inline]
    pub fn dimen_par(&self, n: i32) -> i32 {
        self.eqtb[DIMEN_BASE + n].sc()
    }

    crate::eqtb_param!(
        /// §224 `line_skip`
        line_skip, set_line_skip, GLUE_BASE + LINE_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `baseline_skip`
        baseline_skip, set_baseline_skip, GLUE_BASE + BASELINE_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `par_skip`
        par_skip, set_par_skip, GLUE_BASE + PAR_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `above_display_skip`
        above_display_skip, set_above_display_skip, GLUE_BASE + ABOVE_DISPLAY_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `below_display_skip`
        below_display_skip, set_below_display_skip, GLUE_BASE + BELOW_DISPLAY_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `above_display_short_skip`
        above_display_short_skip, set_above_display_short_skip, GLUE_BASE + ABOVE_DISPLAY_SHORT_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `below_display_short_skip`
        below_display_short_skip, set_below_display_short_skip, GLUE_BASE + BELOW_DISPLAY_SHORT_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `left_skip`
        left_skip, set_left_skip, GLUE_BASE + LEFT_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `right_skip`
        right_skip, set_right_skip, GLUE_BASE + RIGHT_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `top_skip`
        top_skip, set_top_skip, GLUE_BASE + TOP_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `split_top_skip`
        split_top_skip, set_split_top_skip, GLUE_BASE + SPLIT_TOP_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `tab_skip`
        tab_skip, set_tab_skip, GLUE_BASE + TAB_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `space_skip`
        space_skip, set_space_skip, GLUE_BASE + SPACE_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `xspace_skip`
        xspace_skip, set_xspace_skip, GLUE_BASE + XSPACE_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `par_fill_skip`
        par_fill_skip, set_par_fill_skip, GLUE_BASE + PAR_FILL_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `thin_mu_skip`
        thin_mu_skip, set_thin_mu_skip, GLUE_BASE + THIN_MU_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `med_mu_skip`
        med_mu_skip, set_med_mu_skip, GLUE_BASE + MED_MU_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §224 `thick_mu_skip`
        thick_mu_skip, set_thick_mu_skip, GLUE_BASE + THICK_MU_SKIP_CODE
    );
    crate::eqtb_param!(
        /// §230 `par_shape_ptr`
        par_shape_ptr, set_par_shape_ptr, PAR_SHAPE_LOC
    );
    crate::eqtb_param!(
        /// §230 `output_routine`
        output_routine, set_output_routine, OUTPUT_ROUTINE_LOC
    );
    crate::eqtb_param!(
        /// §1389 `every_eof==equiv(every_eof_loc)`
        every_eof, set_every_eof, EVERY_EOF_LOC
    );
    crate::eqtb_param!(
        /// §1599 `inter_line_penalties_ptr==equiv(inter_line_penalties_loc)`
        inter_line_penalties_ptr, set_inter_line_penalties_ptr, INTER_LINE_PENALTIES_LOC
    );
    crate::eqtb_param!(
        /// §1599 `club_penalties_ptr==equiv(club_penalties_loc)`
        club_penalties_ptr, set_club_penalties_ptr, CLUB_PENALTIES_LOC
    );
    crate::eqtb_param!(
        /// §1599 `widow_penalties_ptr==equiv(widow_penalties_loc)`
        widow_penalties_ptr, set_widow_penalties_ptr, WIDOW_PENALTIES_LOC
    );
    crate::eqtb_param!(
        /// §1599 `display_widow_penalties_ptr==equiv(display_widow_penalties_loc)`
        display_widow_penalties_ptr, set_display_widow_penalties_ptr, DISPLAY_WIDOW_PENALTIES_LOC
    );
    crate::eqtb_param!(
        /// §230 `every_par`
        every_par, set_every_par, EVERY_PAR_LOC
    );
    crate::eqtb_param!(
        /// §230 `every_math`
        every_math, set_every_math, EVERY_MATH_LOC
    );
    crate::eqtb_param!(
        /// §230 `every_display`
        every_display, set_every_display, EVERY_DISPLAY_LOC
    );
    crate::eqtb_param!(
        /// §230 `every_hbox`
        every_hbox, set_every_hbox, EVERY_HBOX_LOC
    );
    crate::eqtb_param!(
        /// §230 `every_vbox`
        every_vbox, set_every_vbox, EVERY_VBOX_LOC
    );
    crate::eqtb_param!(
        /// §230 `every_job`
        every_job, set_every_job, EVERY_JOB_LOC
    );
    crate::eqtb_param!(
        /// §230 `every_cr`
        every_cr, set_every_cr, EVERY_CR_LOC
    );
    crate::eqtb_param!(
        /// §230 `err_help`
        err_help, set_err_help, ERR_HELP_LOC
    );
    crate::eqtb_param!(
        /// §230 `cur_font`
        cur_font, set_cur_font, CUR_FONT_LOC
    );
    crate::eqtb_param!(
        /// §236 `pretolerance`
        pretolerance, set_pretolerance, INT_BASE + PRETOLERANCE_CODE
    );
    crate::eqtb_param!(
        /// §236 `tolerance`
        tolerance, set_tolerance, INT_BASE + TOLERANCE_CODE
    );
    crate::eqtb_param!(
        /// §236 `line_penalty`
        line_penalty, set_line_penalty, INT_BASE + LINE_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `hyphen_penalty`
        hyphen_penalty, set_hyphen_penalty, INT_BASE + HYPHEN_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `ex_hyphen_penalty`
        ex_hyphen_penalty, set_ex_hyphen_penalty, INT_BASE + EX_HYPHEN_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `club_penalty`
        club_penalty, set_club_penalty, INT_BASE + CLUB_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `widow_penalty`
        widow_penalty, set_widow_penalty, INT_BASE + WIDOW_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `display_widow_penalty`
        display_widow_penalty, set_display_widow_penalty, INT_BASE + DISPLAY_WIDOW_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `broken_penalty`
        broken_penalty, set_broken_penalty, INT_BASE + BROKEN_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `bin_op_penalty`
        bin_op_penalty, set_bin_op_penalty, INT_BASE + BIN_OP_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `rel_penalty`
        rel_penalty, set_rel_penalty, INT_BASE + REL_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `pre_display_penalty`
        pre_display_penalty, set_pre_display_penalty, INT_BASE + PRE_DISPLAY_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `post_display_penalty`
        post_display_penalty, set_post_display_penalty, INT_BASE + POST_DISPLAY_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `inter_line_penalty`
        inter_line_penalty, set_inter_line_penalty, INT_BASE + INTER_LINE_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `double_hyphen_demerits`
        double_hyphen_demerits, set_double_hyphen_demerits, INT_BASE + DOUBLE_HYPHEN_DEMERITS_CODE
    );
    crate::eqtb_param!(
        /// §236 `final_hyphen_demerits`
        final_hyphen_demerits, set_final_hyphen_demerits, INT_BASE + FINAL_HYPHEN_DEMERITS_CODE
    );
    crate::eqtb_param!(
        /// §236 `adj_demerits`
        adj_demerits, set_adj_demerits, INT_BASE + ADJ_DEMERITS_CODE
    );
    crate::eqtb_param!(
        /// §236 `mag`
        mag, set_mag, INT_BASE + MAG_CODE
    );
    crate::eqtb_param!(
        /// §236 `delimiter_factor`
        delimiter_factor, set_delimiter_factor, INT_BASE + DELIMITER_FACTOR_CODE
    );
    crate::eqtb_param!(
        /// §236 `looseness`
        looseness, set_looseness, INT_BASE + LOOSENESS_CODE
    );
    crate::eqtb_param!(
        /// §236 `time`
        time, set_time, INT_BASE + TIME_CODE
    );
    crate::eqtb_param!(
        /// §236 `day`
        day, set_day, INT_BASE + DAY_CODE
    );
    crate::eqtb_param!(
        /// §236 `month`
        month, set_month, INT_BASE + MONTH_CODE
    );
    crate::eqtb_param!(
        /// §236 `year`
        year, set_year, INT_BASE + YEAR_CODE
    );
    crate::eqtb_param!(
        /// §236 `show_box_breadth`
        show_box_breadth, set_show_box_breadth, INT_BASE + SHOW_BOX_BREADTH_CODE
    );
    crate::eqtb_param!(
        /// §236 `show_box_depth`
        show_box_depth, set_show_box_depth, INT_BASE + SHOW_BOX_DEPTH_CODE
    );
    crate::eqtb_param!(
        /// §236 `hbadness`
        hbadness, set_hbadness, INT_BASE + HBADNESS_CODE
    );
    crate::eqtb_param!(
        /// §236 `vbadness`
        vbadness, set_vbadness, INT_BASE + VBADNESS_CODE
    );
    crate::eqtb_param!(
        /// §236 `pausing`
        pausing, set_pausing, INT_BASE + PAUSING_CODE
    );
    crate::eqtb_param!(
        /// §236 `tracing_online`
        tracing_online, set_tracing_online, INT_BASE + TRACING_ONLINE_CODE
    );
    crate::eqtb_param!(
        /// §236 `tracing_macros`
        tracing_macros, set_tracing_macros, INT_BASE + TRACING_MACROS_CODE
    );
    crate::eqtb_param!(
        /// §236 `tracing_stats`
        tracing_stats, set_tracing_stats, INT_BASE + TRACING_STATS_CODE
    );
    crate::eqtb_param!(
        /// §236 `tracing_paragraphs`
        tracing_paragraphs, set_tracing_paragraphs, INT_BASE + TRACING_PARAGRAPHS_CODE
    );
    crate::eqtb_param!(
        /// §236 `tracing_pages`
        tracing_pages, set_tracing_pages, INT_BASE + TRACING_PAGES_CODE
    );
    crate::eqtb_param!(
        /// §236 `tracing_output`
        tracing_output, set_tracing_output, INT_BASE + TRACING_OUTPUT_CODE
    );
    crate::eqtb_param!(
        /// §236 `tracing_lost_chars`
        tracing_lost_chars, set_tracing_lost_chars, INT_BASE + TRACING_LOST_CHARS_CODE
    );
    crate::eqtb_param!(
        /// §236 `tracing_commands`
        tracing_commands, set_tracing_commands, INT_BASE + TRACING_COMMANDS_CODE
    );
    crate::eqtb_param!(
        /// §236 `tracing_restores`
        tracing_restores, set_tracing_restores, INT_BASE + TRACING_RESTORES_CODE
    );
    crate::eqtb_param!(
        /// §236 `uc_hyph`
        uc_hyph, set_uc_hyph, INT_BASE + UC_HYPH_CODE
    );
    crate::eqtb_param!(
        /// §236 `output_penalty`
        output_penalty, set_output_penalty, INT_BASE + OUTPUT_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `max_dead_cycles`
        max_dead_cycles, set_max_dead_cycles, INT_BASE + MAX_DEAD_CYCLES_CODE
    );
    crate::eqtb_param!(
        /// §236 `hang_after`
        hang_after, set_hang_after, INT_BASE + HANG_AFTER_CODE
    );
    crate::eqtb_param!(
        /// §236 `floating_penalty`
        floating_penalty, set_floating_penalty, INT_BASE + FLOATING_PENALTY_CODE
    );
    crate::eqtb_param!(
        /// §236 `global_defs`
        global_defs, set_global_defs, INT_BASE + GLOBAL_DEFS_CODE
    );
    crate::eqtb_param!(
        /// §236 `cur_fam`
        cur_fam, set_cur_fam, INT_BASE + CUR_FAM_CODE
    );
    crate::eqtb_param!(
        /// §236 `escape_char`
        escape_char, set_escape_char, INT_BASE + ESCAPE_CHAR_CODE
    );
    crate::eqtb_param!(
        /// §236 `default_hyphen_char`
        default_hyphen_char, set_default_hyphen_char, INT_BASE + DEFAULT_HYPHEN_CHAR_CODE
    );
    crate::eqtb_param!(
        /// §236 `default_skew_char`
        default_skew_char, set_default_skew_char, INT_BASE + DEFAULT_SKEW_CHAR_CODE
    );
    crate::eqtb_param!(
        /// §236 `end_line_char`
        end_line_char, set_end_line_char, INT_BASE + END_LINE_CHAR_CODE
    );
    crate::eqtb_param!(
        /// §236 `new_line_char`
        new_line_char, set_new_line_char, INT_BASE + NEW_LINE_CHAR_CODE
    );
    crate::eqtb_param!(
        /// §236 `language`
        language, set_language, INT_BASE + LANGUAGE_CODE
    );
    crate::eqtb_param!(
        /// §236 `left_hyphen_min`
        left_hyphen_min, set_left_hyphen_min, INT_BASE + LEFT_HYPHEN_MIN_CODE
    );
    crate::eqtb_param!(
        /// §236 `right_hyphen_min`
        right_hyphen_min, set_right_hyphen_min, INT_BASE + RIGHT_HYPHEN_MIN_CODE
    );
    crate::eqtb_param!(
        /// §236 `holding_inserts`
        holding_inserts, set_holding_inserts, INT_BASE + HOLDING_INSERTS_CODE
    );
    crate::eqtb_param!(
        /// §236 `error_context_lines`
        error_context_lines, set_error_context_lines, INT_BASE + ERROR_CONTEXT_LINES_CODE
    );
    crate::eqtb_param!(
        /// §236 (etex.ch) `tracing_assigns`
        tracing_assigns, set_tracing_assigns, INT_BASE + TRACING_ASSIGNS_CODE
    );
    crate::eqtb_param!(
        /// §236 (etex.ch) `tracing_groups`
        tracing_groups, set_tracing_groups, INT_BASE + TRACING_GROUPS_CODE
    );
    crate::eqtb_param!(
        /// §236 (etex.ch) `tracing_ifs`
        tracing_ifs, set_tracing_ifs, INT_BASE + TRACING_IFS_CODE
    );
    crate::eqtb_param!(
        /// §236 (etex.ch) `tracing_scan_tokens`
        tracing_scan_tokens, set_tracing_scan_tokens, INT_BASE + TRACING_SCAN_TOKENS_CODE
    );
    crate::eqtb_param!(
        /// §236 (etex.ch) `tracing_nesting`
        tracing_nesting, set_tracing_nesting, INT_BASE + TRACING_NESTING_CODE
    );
    crate::eqtb_param!(
        /// §236 (etex.ch) `pre_display_direction`
        pre_display_direction, set_pre_display_direction, INT_BASE + PRE_DISPLAY_DIRECTION_CODE
    );
    crate::eqtb_param!(
        /// §236 (etex.ch) `last_line_fit`
        last_line_fit, set_last_line_fit, INT_BASE + LAST_LINE_FIT_CODE
    );
    crate::eqtb_param!(
        /// §236 (etex.ch) `saving_vdiscards`
        saving_vdiscards, set_saving_vdiscards, INT_BASE + SAVING_VDISCARDS_CODE
    );
    crate::eqtb_param!(
        /// §236 (etex.ch) `saving_hyph_codes`
        saving_hyph_codes, set_saving_hyph_codes, INT_BASE + SAVING_HYPH_CODES_CODE
    );
    crate::eqtb_param!(
        /// §247 `par_indent`
        par_indent, set_par_indent, DIMEN_BASE + PAR_INDENT_CODE
    );
    crate::eqtb_param!(
        /// §247 `math_surround`
        math_surround, set_math_surround, DIMEN_BASE + MATH_SURROUND_CODE
    );
    crate::eqtb_param!(
        /// §247 `line_skip_limit`
        line_skip_limit, set_line_skip_limit, DIMEN_BASE + LINE_SKIP_LIMIT_CODE
    );
    crate::eqtb_param!(
        /// §247 `hsize`
        hsize, set_hsize, DIMEN_BASE + HSIZE_CODE
    );
    crate::eqtb_param!(
        /// §247 `vsize`
        vsize, set_vsize, DIMEN_BASE + VSIZE_CODE
    );
    crate::eqtb_param!(
        /// §247 `max_depth`
        max_depth, set_max_depth, DIMEN_BASE + MAX_DEPTH_CODE
    );
    crate::eqtb_param!(
        /// §247 `split_max_depth`
        split_max_depth, set_split_max_depth, DIMEN_BASE + SPLIT_MAX_DEPTH_CODE
    );
    crate::eqtb_param!(
        /// §247 `box_max_depth`
        box_max_depth, set_box_max_depth, DIMEN_BASE + BOX_MAX_DEPTH_CODE
    );
    crate::eqtb_param!(
        /// §247 `hfuzz`
        hfuzz, set_hfuzz, DIMEN_BASE + HFUZZ_CODE
    );
    crate::eqtb_param!(
        /// §247 `vfuzz`
        vfuzz, set_vfuzz, DIMEN_BASE + VFUZZ_CODE
    );
    crate::eqtb_param!(
        /// §247 `delimiter_shortfall`
        delimiter_shortfall, set_delimiter_shortfall, DIMEN_BASE + DELIMITER_SHORTFALL_CODE
    );
    crate::eqtb_param!(
        /// §247 `null_delimiter_space`
        null_delimiter_space, set_null_delimiter_space, DIMEN_BASE + NULL_DELIMITER_SPACE_CODE
    );
    crate::eqtb_param!(
        /// §247 `script_space`
        script_space, set_script_space, DIMEN_BASE + SCRIPT_SPACE_CODE
    );
    crate::eqtb_param!(
        /// §247 `pre_display_size`
        pre_display_size, set_pre_display_size, DIMEN_BASE + PRE_DISPLAY_SIZE_CODE
    );
    crate::eqtb_param!(
        /// §247 `display_width`
        display_width, set_display_width, DIMEN_BASE + DISPLAY_WIDTH_CODE
    );
    crate::eqtb_param!(
        /// §247 `display_indent`
        display_indent, set_display_indent, DIMEN_BASE + DISPLAY_INDENT_CODE
    );
    crate::eqtb_param!(
        /// §247 `overfull_rule`
        overfull_rule, set_overfull_rule, DIMEN_BASE + OVERFULL_RULE_CODE
    );
    crate::eqtb_param!(
        /// §247 `hang_indent`
        hang_indent, set_hang_indent, DIMEN_BASE + HANG_INDENT_CODE
    );
    crate::eqtb_param!(
        /// §247 `h_offset`
        h_offset, set_h_offset, DIMEN_BASE + H_OFFSET_CODE
    );
    crate::eqtb_param!(
        /// §247 `v_offset`
        v_offset, set_v_offset, DIMEN_BASE + V_OFFSET_CODE
    );
    crate::eqtb_param!(
        /// §247 `emergency_stretch`
        emergency_stretch, set_emergency_stretch, DIMEN_BASE + EMERGENCY_STRETCH_CODE
    );
}
