//! [21] Introduction to the syntactic routines (tex.web §297–§299).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §298 `print_cmd_chr`: prints a symbolic interpretation of a command
    /// code and its modifier, with every `Cases of print_cmd_chr` fragment
    /// (§227 … §1346) in place.
    /// Example: `(assign_int, int_base+mag_code)` -> `\mag`.
    pub fn print_cmd_chr(&mut self, cmd: i32, chr_code: i32) {
        // etex.ch adds `var n:integer` and every e-TeX `Cases of … for
        // print_cmd_chr` fragment below (§1381 … §1600)
        match cmd {
            LEFT_BRACE => self.chr_cmd("begin-group character ", chr_code),
            RIGHT_BRACE => self.chr_cmd("end-group character ", chr_code),
            MATH_SHIFT => self.chr_cmd("math shift character ", chr_code),
            MAC_PARAM => self.chr_cmd("macro parameter character ", chr_code),
            SUP_MARK => self.chr_cmd("superscript character ", chr_code),
            SUB_MARK => self.chr_cmd("subscript character ", chr_code),
            ENDV => self.print("end of alignment template"),
            SPACER => self.chr_cmd("blank space ", chr_code),
            LETTER => self.chr_cmd("the letter ", chr_code),
            OTHER_CHAR => self.chr_cmd("the character ", chr_code),
            // §227
            ASSIGN_GLUE | ASSIGN_MU_GLUE => {
                if chr_code < SKIP_BASE {
                    self.print_skip_param(chr_code - GLUE_BASE);
                } else if chr_code < MU_SKIP_BASE {
                    self.print_esc("skip");
                    self.print_int(chr_code - SKIP_BASE);
                } else {
                    self.print_esc("muskip");
                    self.print_int(chr_code - MU_SKIP_BASE);
                }
            }
            // §231
            ASSIGN_TOKS => {
                if chr_code >= TOKS_BASE {
                    self.print_esc("toks");
                    self.print_int(chr_code - TOKS_BASE);
                } else {
                    match chr_code {
                        OUTPUT_ROUTINE_LOC => self.print_esc("output"),
                        EVERY_PAR_LOC => self.print_esc("everypar"),
                        EVERY_MATH_LOC => self.print_esc("everymath"),
                        EVERY_DISPLAY_LOC => self.print_esc("everydisplay"),
                        EVERY_HBOX_LOC => self.print_esc("everyhbox"),
                        EVERY_VBOX_LOC => self.print_esc("everyvbox"),
                        EVERY_JOB_LOC => self.print_esc("everyjob"),
                        EVERY_CR_LOC => self.print_esc("everycr"),
                        // §1389 Cases of assign_toks for print_cmd_chr
                        EVERY_EOF_LOC => self.print_esc("everyeof"),
                        _ => self.print_esc("errhelp"),
                    }
                }
            }
            // §239
            ASSIGN_INT => {
                if chr_code < COUNT_BASE {
                    self.print_param(chr_code - INT_BASE);
                } else {
                    self.print_esc("count");
                    self.print_int(chr_code - COUNT_BASE);
                }
            }
            // §249
            ASSIGN_DIMEN => {
                if chr_code < SCALED_BASE {
                    self.print_length_param(chr_code - DIMEN_BASE);
                } else {
                    self.print_esc("dimen");
                    self.print_int(chr_code - SCALED_BASE);
                }
            }
            // §266
            ACCENT => self.print_esc("accent"),
            ADVANCE => self.print_esc("advance"),
            AFTER_ASSIGNMENT => self.print_esc("afterassignment"),
            AFTER_GROUP => self.print_esc("aftergroup"),
            ASSIGN_FONT_DIMEN => self.print_esc("fontdimen"),
            BEGIN_GROUP => self.print_esc("begingroup"),
            BREAK_PENALTY => self.print_esc("penalty"),
            CHAR_NUM => self.print_esc("char"),
            CS_NAME => self.print_esc("csname"),
            DEF_FONT => self.print_esc("font"),
            DELIM_NUM => self.print_esc("delimiter"),
            DIVIDE => self.print_esc("divide"),
            END_CS_NAME => self.print_esc("endcsname"),
            END_GROUP => self.print_esc("endgroup"),
            EX_SPACE => self.print_esc(" "),
            EXPAND_AFTER => {
                if chr_code == 0 {
                    self.print_esc("expandafter");
                } else {
                    // §1498 Cases of expandafter for print_cmd_chr
                    self.print_esc("unless");
                }
            }
            HALIGN => self.print_esc("halign"),
            HRULE => self.print_esc("hrule"),
            IGNORE_SPACES => self.print_esc("ignorespaces"),
            INSERT => self.print_esc("insert"),
            ITAL_CORR => self.print_esc("/"),
            MARK => {
                self.print_esc("mark");
                if chr_code > 0 {
                    self.print_char(b's' as i32);
                }
            }
            MATH_ACCENT => self.print_esc("mathaccent"),
            MATH_CHAR_NUM => self.print_esc("mathchar"),
            MATH_CHOICE => self.print_esc("mathchoice"),
            MULTIPLY => self.print_esc("multiply"),
            NO_ALIGN => self.print_esc("noalign"),
            NO_BOUNDARY => self.print_esc("noboundary"),
            NO_EXPAND => self.print_esc("noexpand"),
            NON_SCRIPT => self.print_esc("nonscript"),
            OMIT => self.print_esc("omit"),
            RADICAL => self.print_esc("radical"),
            READ_TO_CS => {
                if chr_code == 0 {
                    self.print_esc("read");
                } else {
                    // §1495 Cases of read for print_cmd_chr
                    self.print_esc("readline");
                }
            }
            RELAX => self.print_esc("relax"),
            SET_BOX => self.print_esc("setbox"),
            SET_PREV_GRAF => self.print_esc("prevgraf"),
            SET_SHAPE => match chr_code {
                PAR_SHAPE_LOC => self.print_esc("parshape"),
                // §1600 Cases of set_shape for print_cmd_chr
                INTER_LINE_PENALTIES_LOC => self.print_esc("interlinepenalties"),
                CLUB_PENALTIES_LOC => self.print_esc("clubpenalties"),
                WIDOW_PENALTIES_LOC => self.print_esc("widowpenalties"),
                DISPLAY_WIDOW_PENALTIES_LOC => self.print_esc("displaywidowpenalties"),
                _ => {} // there are no other cases
            },
            THE => {
                if chr_code == 0 {
                    self.print_esc("the");
                } else if chr_code == 1 {
                    // §1418 Cases of the for print_cmd_chr
                    self.print_esc("unexpanded");
                } else {
                    self.print_esc("detokenize");
                }
            }
            TOKS_REGISTER => {
                // §1568 Cases of toks_register for print_cmd_chr
                self.print_esc("toks");
                if chr_code != MEM_BOT {
                    self.print_sa_num(chr_code);
                }
            }
            VADJUST => self.print_esc("vadjust"),
            VALIGN => {
                if chr_code == 0 {
                    self.print_esc("valign");
                } else {
                    // §1433 Cases of valign for print_cmd_chr
                    match chr_code {
                        BEGIN_L_CODE => self.print_esc("beginL"),
                        END_L_CODE => self.print_esc("endL"),
                        BEGIN_R_CODE => self.print_esc("beginR"),
                        _ => self.print_esc("endR"),
                    }
                }
            }
            VCENTER => self.print_esc("vcenter"),
            VRULE => self.print_esc("vrule"),
            // §335
            PAR_END => self.print_esc("par"),
            // §377
            INPUT => {
                if chr_code == 0 {
                    self.print_esc("input");
                } else if chr_code == 2 {
                    // §1483 Cases of input for print_cmd_chr
                    self.print_esc("scantokens");
                } else {
                    self.print_esc("endinput");
                }
            }
            // §385
            TOP_BOT_MARK => {
                match chr_code % MARKS_CODE {
                    FIRST_MARK_CODE => self.print_esc("firstmark"),
                    BOT_MARK_CODE => self.print_esc("botmark"),
                    SPLIT_FIRST_MARK_CODE => self.print_esc("splitfirstmark"),
                    SPLIT_BOT_MARK_CODE => self.print_esc("splitbotmark"),
                    _ => self.print_esc("topmark"),
                }
                if chr_code >= MARKS_CODE {
                    self.print_char(b's' as i32);
                }
            }
            // §412
            REGISTER => {
                // §1567 Cases of register for print_cmd_chr
                let (cmd, chr_code) = if chr_code < MEM_BOT || chr_code > LO_MEM_STAT_MAX {
                    (self.sa_type(chr_code), chr_code)
                } else {
                    (chr_code - MEM_BOT, NULL)
                };
                if cmd == INT_VAL {
                    self.print_esc("count");
                } else if cmd == DIMEN_VAL {
                    self.print_esc("dimen");
                } else if cmd == GLUE_VAL {
                    self.print_esc("skip");
                } else {
                    self.print_esc("muskip");
                }
                if chr_code != NULL {
                    self.print_sa_num(chr_code);
                }
            }
            // §417
            SET_AUX => {
                if chr_code == VMODE {
                    self.print_esc("prevdepth");
                } else {
                    self.print_esc("spacefactor");
                }
            }
            SET_PAGE_INT => {
                if chr_code == 0 {
                    self.print_esc("deadcycles");
                } else if chr_code == 2 {
                    // §1424 Cases of set_page_int for print_cmd_chr
                    self.print_esc("interactionmode");
                } else {
                    self.print_esc("insertpenalties");
                }
            }
            SET_BOX_DIMEN => {
                if chr_code == WIDTH_OFFSET {
                    self.print_esc("wd");
                } else if chr_code == HEIGHT_OFFSET {
                    self.print_esc("ht");
                } else {
                    self.print_esc("dp");
                }
            }
            LAST_ITEM => match chr_code {
                INT_VAL => self.print_esc("lastpenalty"),
                DIMEN_VAL => self.print_esc("lastkern"),
                GLUE_VAL => self.print_esc("lastskip"),
                INPUT_LINE_NO_CODE => self.print_esc("inputlineno"),
                ELAPSED_TIME_CODE => self.print_esc("pdfelapsedtime"), // pdftex.web §443
                PDF_SHELL_ESCAPE_CODE => self.print_esc("pdfshellescape"), // pdftex.web §443
                // Cases of last_item for print_cmd_chr: §1381
                LAST_NODE_TYPE_CODE => self.print_esc("lastnodetype"),
                ETEX_VERSION_CODE => self.print_esc("eTeXversion"),
                // §1395
                CURRENT_GROUP_LEVEL_CODE => self.print_esc("currentgrouplevel"),
                CURRENT_GROUP_TYPE_CODE => self.print_esc("currentgrouptype"),
                // §1398
                CURRENT_IF_LEVEL_CODE => self.print_esc("currentiflevel"),
                CURRENT_IF_TYPE_CODE => self.print_esc("currentiftype"),
                CURRENT_IF_BRANCH_CODE => self.print_esc("currentifbranch"),
                // §1401
                FONT_CHAR_WD_CODE => self.print_esc("fontcharwd"),
                FONT_CHAR_HT_CODE => self.print_esc("fontcharht"),
                FONT_CHAR_DP_CODE => self.print_esc("fontchardp"),
                FONT_CHAR_IC_CODE => self.print_esc("fontcharic"),
                // §1404
                PAR_SHAPE_LENGTH_CODE => self.print_esc("parshapelength"),
                PAR_SHAPE_INDENT_CODE => self.print_esc("parshapeindent"),
                PAR_SHAPE_DIMEN_CODE => self.print_esc("parshapedimen"),
                // §1514
                c if c == ETEX_EXPR - INT_VAL + INT_VAL => self.print_esc("numexpr"),
                c if c == ETEX_EXPR - INT_VAL + DIMEN_VAL => self.print_esc("dimexpr"),
                c if c == ETEX_EXPR - INT_VAL + GLUE_VAL => self.print_esc("glueexpr"),
                c if c == ETEX_EXPR - INT_VAL + MU_VAL => self.print_esc("muexpr"),
                // §1537
                GLUE_STRETCH_ORDER_CODE => self.print_esc("gluestretchorder"),
                GLUE_SHRINK_ORDER_CODE => self.print_esc("glueshrinkorder"),
                GLUE_STRETCH_CODE => self.print_esc("gluestretch"),
                GLUE_SHRINK_CODE => self.print_esc("glueshrink"),
                // §1541
                MU_TO_GLUE_CODE => self.print_esc("mutoglue"),
                GLUE_TO_MU_CODE => self.print_esc("gluetomu"),
                _ => self.print_esc("badness"),
            },
            // §469
            CONVERT => match chr_code {
                NUMBER_CODE => self.print_esc("number"),
                ROMAN_NUMERAL_CODE => self.print_esc("romannumeral"),
                STRING_CODE => self.print_esc("string"),
                MEANING_CODE => self.print_esc("meaning"),
                FONT_NAME_CODE => self.print_esc("fontname"),
                ETEX_REVISION_CODE => self.print_esc("eTeXrevision"),
                // pdftex.web §495
                EXPANDED_CODE => self.print_esc("expanded"),
                PDF_STRCMP_CODE => self.print_esc("pdfstrcmp"),
                PDF_FILE_SIZE_CODE => self.print_esc("pdffilesize"),
                _ => self.print_esc("jobname"),
            },
            // §488
            IF_TEST => {
                if chr_code >= UNLESS_CODE {
                    self.print_esc("unless");
                }
                match chr_code % UNLESS_CODE {
                    IF_CAT_CODE => self.print_esc("ifcat"),
                    IF_INT_CODE => self.print_esc("ifnum"),
                    IF_DIM_CODE => self.print_esc("ifdim"),
                    IF_ODD_CODE => self.print_esc("ifodd"),
                    IF_VMODE_CODE => self.print_esc("ifvmode"),
                    IF_HMODE_CODE => self.print_esc("ifhmode"),
                    IF_MMODE_CODE => self.print_esc("ifmmode"),
                    IF_INNER_CODE => self.print_esc("ifinner"),
                    IF_VOID_CODE => self.print_esc("ifvoid"),
                    IF_HBOX_CODE => self.print_esc("ifhbox"),
                    IF_VBOX_CODE => self.print_esc("ifvbox"),
                    IFX_CODE => self.print_esc("ifx"),
                    IF_EOF_CODE => self.print_esc("ifeof"),
                    IF_TRUE_CODE => self.print_esc("iftrue"),
                    IF_FALSE_CODE => self.print_esc("iffalse"),
                    IF_CASE_CODE => self.print_esc("ifcase"),
                    // §1499 Cases of if_test for print_cmd_chr
                    IF_DEF_CODE => self.print_esc("ifdefined"),
                    IF_CS_CODE => self.print_esc("ifcsname"),
                    IF_FONT_CHAR_CODE => self.print_esc("iffontchar"),
                    _ => self.print_esc("if"),
                }
            }
            // §492
            FI_OR_ELSE => {
                if chr_code == FI_CODE {
                    self.print_esc("fi");
                } else if chr_code == OR_CODE {
                    self.print_esc("or");
                } else {
                    self.print_esc("else");
                }
            }
            // §781
            TAB_MARK => {
                if chr_code == SPAN_CODE {
                    self.print_esc("span");
                } else {
                    self.chr_cmd("alignment tab character ", chr_code);
                }
            }
            CAR_RET => {
                if chr_code == CR_CODE {
                    self.print_esc("cr");
                } else {
                    self.print_esc("crcr");
                }
            }
            // §984
            SET_PAGE_DIMEN => match chr_code {
                0 => self.print_esc("pagegoal"),
                1 => self.print_esc("pagetotal"),
                2 => self.print_esc("pagestretch"),
                3 => self.print_esc("pagefilstretch"),
                4 => self.print_esc("pagefillstretch"),
                5 => self.print_esc("pagefilllstretch"),
                6 => self.print_esc("pageshrink"),
                _ => self.print_esc("pagedepth"),
            },
            // §1053
            STOP => {
                if chr_code == 1 {
                    self.print_esc("dump");
                } else {
                    self.print_esc("end");
                }
            }
            // §1059
            HSKIP => match chr_code {
                SKIP_CODE => self.print_esc("hskip"),
                FIL_CODE => self.print_esc("hfil"),
                FILL_CODE => self.print_esc("hfill"),
                SS_CODE => self.print_esc("hss"),
                _ => self.print_esc("hfilneg"),
            },
            VSKIP => match chr_code {
                SKIP_CODE => self.print_esc("vskip"),
                FIL_CODE => self.print_esc("vfil"),
                FILL_CODE => self.print_esc("vfill"),
                SS_CODE => self.print_esc("vss"),
                _ => self.print_esc("vfilneg"),
            },
            MSKIP => self.print_esc("mskip"),
            KERN => self.print_esc("kern"),
            MKERN => self.print_esc("mkern"),
            // §1072
            HMOVE => {
                if chr_code == 1 {
                    self.print_esc("moveleft");
                } else {
                    self.print_esc("moveright");
                }
            }
            VMOVE => {
                if chr_code == 1 {
                    self.print_esc("raise");
                } else {
                    self.print_esc("lower");
                }
            }
            MAKE_BOX => {
                if chr_code == BOX_CODE {
                    self.print_esc("box");
                } else if chr_code == COPY_CODE {
                    self.print_esc("copy");
                } else if chr_code == LAST_BOX_CODE {
                    self.print_esc("lastbox");
                } else if chr_code == VSPLIT_CODE {
                    self.print_esc("vsplit");
                } else if chr_code == VTOP_CODE {
                    self.print_esc("vtop");
                } else if chr_code == VTOP_CODE + VMODE {
                    self.print_esc("vbox");
                } else {
                    self.print_esc("hbox");
                }
            }
            LEADER_SHIP => {
                if chr_code == A_LEADERS {
                    self.print_esc("leaders");
                } else if chr_code == C_LEADERS {
                    self.print_esc("cleaders");
                } else if chr_code == X_LEADERS {
                    self.print_esc("xleaders");
                } else {
                    self.print_esc("shipout");
                }
            }
            // §1089
            START_PAR => {
                if chr_code == 0 {
                    self.print_esc("noindent");
                } else {
                    self.print_esc("indent");
                }
            }
            // §1108
            REMOVE_ITEM => {
                if chr_code == GLUE_NODE {
                    self.print_esc("unskip");
                } else if chr_code == KERN_NODE {
                    self.print_esc("unkern");
                } else {
                    self.print_esc("unpenalty");
                }
            }
            UN_HBOX => {
                if chr_code == COPY_CODE {
                    self.print_esc("unhcopy");
                } else {
                    self.print_esc("unhbox");
                }
            }
            UN_VBOX => {
                if chr_code == COPY_CODE {
                    self.print_esc("unvcopy");
                } else if chr_code == LAST_BOX_CODE {
                    // §1597 Cases of un_vbox for print_cmd_chr
                    self.print_esc("pagediscards");
                } else if chr_code == VSPLIT_CODE {
                    self.print_esc("splitdiscards");
                } else {
                    self.print_esc("unvbox");
                }
            }
            // §1115
            DISCRETIONARY => {
                if chr_code == 1 {
                    self.print_esc("-");
                } else {
                    self.print_esc("discretionary");
                }
            }
            // §1143
            EQ_NO => {
                if chr_code == 1 {
                    self.print_esc("leqno");
                } else {
                    self.print_esc("eqno");
                }
            }
            // §1157
            MATH_COMP => match chr_code {
                ORD_NOAD => self.print_esc("mathord"),
                OP_NOAD => self.print_esc("mathop"),
                BIN_NOAD => self.print_esc("mathbin"),
                REL_NOAD => self.print_esc("mathrel"),
                OPEN_NOAD => self.print_esc("mathopen"),
                CLOSE_NOAD => self.print_esc("mathclose"),
                PUNCT_NOAD => self.print_esc("mathpunct"),
                INNER_NOAD => self.print_esc("mathinner"),
                UNDER_NOAD => self.print_esc("underline"),
                _ => self.print_esc("overline"),
            },
            LIMIT_SWITCH => {
                if chr_code == LIMITS {
                    self.print_esc("limits");
                } else if chr_code == NO_LIMITS {
                    self.print_esc("nolimits");
                } else {
                    self.print_esc("displaylimits");
                }
            }
            // §1170
            MATH_STYLE => self.print_style(chr_code),
            // §1179
            ABOVE => {
                if chr_code == OVER_CODE {
                    self.print_esc("over");
                } else if chr_code == ATOP_CODE {
                    self.print_esc("atop");
                } else if chr_code == DELIMITED_CODE + ABOVE_CODE {
                    self.print_esc("abovewithdelims");
                } else if chr_code == DELIMITED_CODE + OVER_CODE {
                    self.print_esc("overwithdelims");
                } else if chr_code == DELIMITED_CODE + ATOP_CODE {
                    self.print_esc("atopwithdelims");
                } else {
                    self.print_esc("above");
                }
            }
            // §1189
            LEFT_RIGHT => {
                if chr_code == LEFT_NOAD {
                    self.print_esc("left");
                } else if chr_code == MIDDLE_NOAD {
                    // §1429 Cases of left_right for print_cmd_chr
                    self.print_esc("middle");
                } else {
                    self.print_esc("right");
                }
            }
            // §1209
            PREFIX => {
                if chr_code == 1 {
                    self.print_esc("long");
                } else if chr_code == 2 {
                    self.print_esc("outer");
                } else if chr_code == 8 {
                    // §1506 Cases of prefix for print_cmd_chr
                    self.print_esc("protected");
                } else {
                    self.print_esc("global");
                }
            }
            DEF => {
                if chr_code == 0 {
                    self.print_esc("def");
                } else if chr_code == 1 {
                    self.print_esc("gdef");
                } else if chr_code == 2 {
                    self.print_esc("edef");
                } else {
                    self.print_esc("xdef");
                }
            }
            // §1220
            LET => {
                if chr_code != NORMAL {
                    self.print_esc("futurelet");
                } else {
                    self.print_esc("let");
                }
            }
            // §1223
            SHORTHAND_DEF => match chr_code {
                CHAR_DEF_CODE => self.print_esc("chardef"),
                MATH_CHAR_DEF_CODE => self.print_esc("mathchardef"),
                COUNT_DEF_CODE => self.print_esc("countdef"),
                DIMEN_DEF_CODE => self.print_esc("dimendef"),
                SKIP_DEF_CODE => self.print_esc("skipdef"),
                MU_SKIP_DEF_CODE => self.print_esc("muskipdef"),
                _ => self.print_esc("toksdef"),
            },
            CHAR_GIVEN => {
                self.print_esc("char");
                self.print_hex(chr_code);
            }
            MATH_GIVEN => {
                self.print_esc("mathchar");
                self.print_hex(chr_code);
            }
            // §1231
            DEF_CODE => {
                if chr_code == CAT_CODE_BASE {
                    self.print_esc("catcode");
                } else if chr_code == MATH_CODE_BASE {
                    self.print_esc("mathcode");
                } else if chr_code == LC_CODE_BASE {
                    self.print_esc("lccode");
                } else if chr_code == UC_CODE_BASE {
                    self.print_esc("uccode");
                } else if chr_code == SF_CODE_BASE {
                    self.print_esc("sfcode");
                } else {
                    self.print_esc("delcode");
                }
            }
            DEF_FAMILY => self.print_size(chr_code - MATH_FONT_BASE),
            // §1251
            HYPH_DATA => {
                if chr_code == 1 {
                    self.print_esc("patterns");
                } else {
                    self.print_esc("hyphenation");
                }
            }
            // §1255
            ASSIGN_FONT_INT => {
                if chr_code == 0 {
                    self.print_esc("hyphenchar");
                } else {
                    self.print_esc("skewchar");
                }
            }
            // §1261
            SET_FONT => {
                self.print("select font ");
                self.slow_print(self.font_name[chr_code]);
                if self.font_size[chr_code] != self.font_dsize[chr_code] {
                    self.print(" at ");
                    self.print_scaled(self.font_size[chr_code]);
                    self.print("pt");
                }
            }
            // §1263
            SET_INTERACTION => match chr_code {
                BATCH_MODE => self.print_esc("batchmode"),
                NONSTOP_MODE => self.print_esc("nonstopmode"),
                SCROLL_MODE => self.print_esc("scrollmode"),
                _ => self.print_esc("errorstopmode"),
            },
            // §1273
            IN_STREAM => {
                if chr_code == 0 {
                    self.print_esc("closein");
                } else {
                    self.print_esc("openin");
                }
            }
            // §1278
            MESSAGE => {
                if chr_code == 0 {
                    self.print_esc("message");
                } else {
                    self.print_esc("errmessage");
                }
            }
            // §1287
            CASE_SHIFT => {
                if chr_code == LC_CODE_BASE {
                    self.print_esc("lowercase");
                } else {
                    self.print_esc("uppercase");
                }
            }
            // §1292
            XRAY => match chr_code {
                SHOW_BOX_CODE => self.print_esc("showbox"),
                SHOW_THE_CODE => self.print_esc("showthe"),
                SHOW_LISTS_CODE => self.print_esc("showlists"),
                // Cases of xray for print_cmd_chr: §1407, §1416, §1421
                SHOW_GROUPS => self.print_esc("showgroups"),
                SHOW_TOKENS => self.print_esc("showtokens"),
                SHOW_IFS => self.print_esc("showifs"),
                _ => self.print_esc("show"),
            },
            // §1295
            UNDEFINED_CS => self.print("undefined"),
            CALL | LONG_CALL | OUTER_CALL | LONG_OUTER_CALL => {
                // etex.ch: protected macros
                let mut n = cmd - CALL;
                if self.info(self.link(chr_code)) == PROTECTED_TOKEN {
                    n += 4;
                }
                if odd(n / 4) {
                    self.print_esc("protected");
                }
                if odd(n) {
                    self.print_esc("long");
                }
                if odd(n / 2) {
                    self.print_esc("outer");
                }
                if n > 0 {
                    self.print_char(b' ' as i32);
                }
                self.print("macro");
            }
            END_TEMPLATE => self.print_esc("outer endtemplate"),
            // §1346
            EXTENSION => match chr_code {
                OPEN_NODE => self.print_esc("openout"),
                WRITE_NODE => self.print_esc("write"),
                CLOSE_NODE => self.print_esc("closeout"),
                SPECIAL_NODE => self.print_esc("special"),
                IMMEDIATE_CODE => self.print_esc("immediate"),
                SET_LANGUAGE_CODE => self.print_esc("setlanguage"),
                _ => self.print("[unknown extension!]"),
            },
            _ => self.print("[unknown command code!]"),
        }
    }

    /// §299 `show_cur_cmd_chr`: displays the current command (for
    /// `\tracingcommands`). Example: `{vertical mode: \relax}`.
    /// (etex.ch) With `\tracingifs>0` conditionals also show their level
    /// and line: `{\fi: \ifx (level 1) entered on line 3}`.
    pub fn show_cur_cmd_chr(&mut self) {
        self.begin_diagnostic();
        self.print_nl("{");
        if self.cur_list.mode_field != self.shown_mode {
            self.print_mode(self.cur_list.mode_field);
            self.print(": ");
            self.shown_mode = self.cur_list.mode_field;
        }
        self.print_cmd_chr(self.cur_cmd, self.cur_chr);
        if self.tracing_ifs() > 0 && self.cur_cmd >= IF_TEST && self.cur_cmd <= FI_OR_ELSE {
            self.print(": ");
            let mut n; // level of \if...\fi nesting
            let l; // line where \if started
            if self.cur_cmd == FI_OR_ELSE {
                self.print_cmd_chr(IF_TEST, self.cur_if);
                self.print_char(b' ' as i32);
                n = 0;
                l = self.if_line;
            } else {
                n = 1;
                l = self.line;
            }
            let mut p = self.cond_ptr;
            while p != NULL {
                n += 1;
                p = self.link(p);
            }
            self.print("(level ");
            self.print_int(n);
            self.print_char(b')' as i32);
            self.print_if_line(l);
        }
        self.print_char(b'}' as i32);
        self.end_diagnostic(false);
    }

    /// §298 `chr_cmd(#)`: prints `s` then the character `chr_code`.
    #[inline]
    fn chr_cmd(&mut self, s: &'static str, chr_code: i32) {
        self.print(s);
        self.print(chr_code);
    }
}
