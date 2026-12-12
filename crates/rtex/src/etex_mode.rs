//! [53a] The extended features of e-TeX: compatibility and extended mode,
//! the e-TeX state variables, the e-TeX primitives and the codes of the
//! simple `\lastitem` extensions (etex.web §1379–§1391, §1394–§1405).
//!
//! Section numbers are those of etex.web (tex.web merged with etex.ch);
//! §1–§1378 coincide with tex.web, §1379–§1601 are e-TeX's chapter [53a].

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1380 `eTeX_state_base=int_base+eTeX_state_code`: `eqtb` location of
/// the first e-TeX state variable.
pub const ETEX_STATE_BASE: i32 = INT_BASE + ETEX_STATE_CODE;
/// §1380 `eTeX_version_code=eTeX_int`: code for `\eTeXversion`.
pub const ETEX_VERSION_CODE: i32 = ETEX_INT;
/// §1394 `current_group_level_code=eTeX_int+1`: code for
/// `\currentgrouplevel`.
pub const CURRENT_GROUP_LEVEL_CODE: i32 = ETEX_INT + 1;
/// §1394 `current_group_type_code=eTeX_int+2`: code for
/// `\currentgrouptype`.
pub const CURRENT_GROUP_TYPE_CODE: i32 = ETEX_INT + 2;
/// §1397 `current_if_level_code=eTeX_int+3`: code for `\currentiflevel`.
pub const CURRENT_IF_LEVEL_CODE: i32 = ETEX_INT + 3;
/// §1397 `current_if_type_code=eTeX_int+4`: code for `\currentiftype`.
pub const CURRENT_IF_TYPE_CODE: i32 = ETEX_INT + 4;
/// §1397 `current_if_branch_code=eTeX_int+5`: code for `\currentifbranch`.
pub const CURRENT_IF_BRANCH_CODE: i32 = ETEX_INT + 5;
/// §1400 `font_char_wd_code=eTeX_dim`: code for `\fontcharwd`.
pub const FONT_CHAR_WD_CODE: i32 = ETEX_DIM;
/// §1400 `font_char_ht_code=eTeX_dim+1`: code for `\fontcharht`.
pub const FONT_CHAR_HT_CODE: i32 = ETEX_DIM + 1;
/// §1400 `font_char_dp_code=eTeX_dim+2`: code for `\fontchardp`.
pub const FONT_CHAR_DP_CODE: i32 = ETEX_DIM + 2;
/// §1400 `font_char_ic_code=eTeX_dim+3`: code for `\fontcharic`.
pub const FONT_CHAR_IC_CODE: i32 = ETEX_DIM + 3;
/// §1403 `par_shape_length_code=eTeX_dim+4`: code for `\parshapelength`.
pub const PAR_SHAPE_LENGTH_CODE: i32 = ETEX_DIM + 4;
/// §1403 `par_shape_indent_code=eTeX_dim+5`: code for `\parshapeindent`.
pub const PAR_SHAPE_INDENT_CODE: i32 = ETEX_DIM + 5;
/// §1403 `par_shape_dimen_code=eTeX_dim+6`: code for `\parshapedimen`.
pub const PAR_SHAPE_DIMEN_CODE: i32 = ETEX_DIM + 6;

impl Globals {
    /// §1383 `eTeX_ex==(eTeX_mode=1)`: is this extended mode?
    /// Example: INITEX started with first line `*\relax` -> `true`.
    #[inline]
    pub fn etex_ex(&self) -> bool {
        self.etex_mode == 1
    }

    /// §1380 `eTeX_state(#)==eqtb[eTeX_state_base+#].int`: an e-TeX state
    /// variable. Example: `etex_state(TEXXET_CODE)` -> `\TeXXeTstate`.
    #[inline]
    pub fn etex_state(&self, j: i32) -> i32 {
        self.eqtb[ETEX_STATE_BASE + j].int()
    }

    /// §1380 set `eTeX_state(#)`. Example: `set_etex_state(0, 0)` disables
    /// TeX--XeT (§1385 does this before dumping).
    #[inline]
    pub fn set_etex_state(&mut self, j: i32, v: i32) {
        self.eqtb[ETEX_STATE_BASE + j].set_int(v)
    }

    /// §1387 `eTeX_enabled`: returns `b`; when an optional e-TeX feature is
    /// disabled (`b=false`) it complains about command `(j,k)` first.
    /// Example: `\beginL` with `\TeXXeTstate=0` -> `! Improper \beginL.`
    pub fn etex_enabled(&mut self, b: bool, j: i32, k: i32) -> bool {
        if !b {
            self.print_err("Improper ");
            self.print_cmd_chr(j, k);
            self.help(&["Sorry, this optional e-TeX feature has been disabled."]);
            self.error();
        }
        b
    }

    /// §1379 `Generate all \eTeX\ primitives`: every fragment of that name
    /// (§1380 … §1599) in section order, plus rtex's pdfTeX additions
    /// (`\expanded`, `\pdfstrcmp`, `\pdffilesize`, `\pdfelapsedtime`,
    /// `\pdfshellescape`, see `pdftex.rs`), which rtex also
    /// generates only in extended mode so that compatibility mode keeps
    /// tex.web's hash table. Runs from §1379 when INITEX's first line
    /// starts with `*`. Example: afterwards `\numexpr` is `last_item`.
    pub fn generate_etex_primitives(&mut self) {
        // §1380
        self.primitive("lastnodetype", LAST_ITEM, LAST_NODE_TYPE_CODE);
        self.primitive("eTeXversion", LAST_ITEM, ETEX_VERSION_CODE);
        self.primitive("eTeXrevision", CONVERT, ETEX_REVISION_CODE);
        // §1388
        self.primitive("everyeof", ASSIGN_TOKS, EVERY_EOF_LOC);
        self.primitive(
            "tracingassigns",
            ASSIGN_INT,
            INT_BASE + TRACING_ASSIGNS_CODE,
        );
        self.primitive("tracinggroups", ASSIGN_INT, INT_BASE + TRACING_GROUPS_CODE);
        self.primitive("tracingifs", ASSIGN_INT, INT_BASE + TRACING_IFS_CODE);
        self.primitive(
            "tracingscantokens",
            ASSIGN_INT,
            INT_BASE + TRACING_SCAN_TOKENS_CODE,
        );
        self.primitive(
            "tracingnesting",
            ASSIGN_INT,
            INT_BASE + TRACING_NESTING_CODE,
        );
        self.primitive(
            "predisplaydirection",
            ASSIGN_INT,
            INT_BASE + PRE_DISPLAY_DIRECTION_CODE,
        );
        self.primitive("lastlinefit", ASSIGN_INT, INT_BASE + LAST_LINE_FIT_CODE);
        self.primitive(
            "savingvdiscards",
            ASSIGN_INT,
            INT_BASE + SAVING_VDISCARDS_CODE,
        );
        self.primitive(
            "savinghyphcodes",
            ASSIGN_INT,
            INT_BASE + SAVING_HYPH_CODES_CODE,
        );
        // §1394
        self.primitive("currentgrouplevel", LAST_ITEM, CURRENT_GROUP_LEVEL_CODE);
        self.primitive("currentgrouptype", LAST_ITEM, CURRENT_GROUP_TYPE_CODE);
        // §1397
        self.primitive("currentiflevel", LAST_ITEM, CURRENT_IF_LEVEL_CODE);
        self.primitive("currentiftype", LAST_ITEM, CURRENT_IF_TYPE_CODE);
        self.primitive("currentifbranch", LAST_ITEM, CURRENT_IF_BRANCH_CODE);
        // §1400
        self.primitive("fontcharwd", LAST_ITEM, FONT_CHAR_WD_CODE);
        self.primitive("fontcharht", LAST_ITEM, FONT_CHAR_HT_CODE);
        self.primitive("fontchardp", LAST_ITEM, FONT_CHAR_DP_CODE);
        self.primitive("fontcharic", LAST_ITEM, FONT_CHAR_IC_CODE);
        // §1403
        self.primitive("parshapelength", LAST_ITEM, PAR_SHAPE_LENGTH_CODE);
        self.primitive("parshapeindent", LAST_ITEM, PAR_SHAPE_INDENT_CODE);
        self.primitive("parshapedimen", LAST_ITEM, PAR_SHAPE_DIMEN_CODE);
        // §1406
        self.primitive("showgroups", XRAY, SHOW_GROUPS);
        // §1415
        self.primitive("showtokens", XRAY, SHOW_TOKENS);
        // §1417
        self.primitive("unexpanded", THE, 1);
        self.primitive("detokenize", THE, SHOW_TOKENS);
        // §1420
        self.primitive("showifs", XRAY, SHOW_IFS);
        // §1423
        self.primitive("interactionmode", SET_PAGE_INT, 2);
        // §1428
        self.primitive("middle", LEFT_RIGHT, MIDDLE_NOAD);
        // §1432
        self.primitive("TeXXeTstate", ASSIGN_INT, ETEX_STATE_BASE + TEXXET_CODE);
        self.primitive("beginL", VALIGN, BEGIN_L_CODE);
        self.primitive("endL", VALIGN, END_L_CODE);
        self.primitive("beginR", VALIGN, BEGIN_R_CODE);
        self.primitive("endR", VALIGN, END_R_CODE);
        // §1482
        self.primitive("scantokens", INPUT, 2);
        // §1494
        self.primitive("readline", READ_TO_CS, 1);
        // §1497
        self.primitive("unless", EXPAND_AFTER, 1);
        self.primitive("ifdefined", IF_TEST, IF_DEF_CODE);
        self.primitive("ifcsname", IF_TEST, IF_CS_CODE);
        self.primitive("iffontchar", IF_TEST, IF_FONT_CHAR_CODE);
        // §1505
        self.primitive("protected", PREFIX, 8);
        // §1513
        self.primitive("numexpr", LAST_ITEM, ETEX_EXPR - INT_VAL + INT_VAL);
        self.primitive("dimexpr", LAST_ITEM, ETEX_EXPR - INT_VAL + DIMEN_VAL);
        self.primitive("glueexpr", LAST_ITEM, ETEX_EXPR - INT_VAL + GLUE_VAL);
        self.primitive("muexpr", LAST_ITEM, ETEX_EXPR - INT_VAL + MU_VAL);
        // §1536
        self.primitive("gluestretchorder", LAST_ITEM, GLUE_STRETCH_ORDER_CODE);
        self.primitive("glueshrinkorder", LAST_ITEM, GLUE_SHRINK_ORDER_CODE);
        self.primitive("gluestretch", LAST_ITEM, GLUE_STRETCH_CODE);
        self.primitive("glueshrink", LAST_ITEM, GLUE_SHRINK_CODE);
        // §1540
        self.primitive("mutoglue", LAST_ITEM, MU_TO_GLUE_CODE);
        self.primitive("gluetomu", LAST_ITEM, GLUE_TO_MU_CODE);
        // §1544
        self.primitive("marks", MARK, MARKS_CODE);
        self.primitive("topmarks", TOP_BOT_MARK, TOP_MARK_CODE + MARKS_CODE);
        self.primitive("firstmarks", TOP_BOT_MARK, FIRST_MARK_CODE + MARKS_CODE);
        self.primitive("botmarks", TOP_BOT_MARK, BOT_MARK_CODE + MARKS_CODE);
        self.primitive(
            "splitfirstmarks",
            TOP_BOT_MARK,
            SPLIT_FIRST_MARK_CODE + MARKS_CODE,
        );
        self.primitive(
            "splitbotmarks",
            TOP_BOT_MARK,
            SPLIT_BOT_MARK_CODE + MARKS_CODE,
        );
        // §1596
        self.primitive("pagediscards", UN_VBOX, LAST_BOX_CODE);
        self.primitive("splitdiscards", UN_VBOX, VSPLIT_CODE);
        // §1599
        self.primitive("interlinepenalties", SET_SHAPE, INTER_LINE_PENALTIES_LOC);
        self.primitive("clubpenalties", SET_SHAPE, CLUB_PENALTIES_LOC);
        self.primitive("widowpenalties", SET_SHAPE, WIDOW_PENALTIES_LOC);
        self.primitive(
            "displaywidowpenalties",
            SET_SHAPE,
            DISPLAY_WIDOW_PENALTIES_LOC,
        );
        // pdftex.web: the pdfTeX primitives that LaTeX3 requires
        self.primitive("expanded", CONVERT, EXPANDED_CODE);
        self.primitive("pdfstrcmp", CONVERT, PDF_STRCMP_CODE);
        self.primitive("pdffilesize", CONVERT, PDF_FILE_SIZE_CODE);
        self.primitive("pdfelapsedtime", LAST_ITEM, ELAPSED_TIME_CODE);
        self.primitive("pdfshellescape", LAST_ITEM, PDF_SHELL_ESCAPE_CODE);
    }
}
