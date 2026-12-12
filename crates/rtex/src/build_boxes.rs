//! [47] Building boxes and lists (tex.web §1055–§1135).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1058 `fil_code`: identifies .{hfil} and .{vfil}
pub const FIL_CODE: i32 = 0;
/// §1058 `fil_neg_code`: identifies .{hfilneg} and .{vfilneg}
pub const FIL_NEG_CODE: i32 = 3;
/// §1058 `fill_code`: identifies .{hfill} and .{vfill}
pub const FILL_CODE: i32 = 1;
/// §1058 `mskip_code`: identifies .{mskip}
pub const MSKIP_CODE: i32 = 5;
/// §1058 `skip_code`: identifies .{hskip} and .{vskip}
pub const SKIP_CODE: i32 = 4;
/// §1058 `ss_code`: identifies .{hss} and .{vss}
pub const SS_CODE: i32 = 2;
/// §1071 `box_code`: `chr_code` for `.{box}'
pub const BOX_CODE: i32 = 0;
/// §1071 `box_flag`: context code for `.{setbox0}'
pub const BOX_FLAG: i32 = 0o10000000000;
/// §1071 `copy_code`: `chr_code` for `.{copy}'
pub const COPY_CODE: i32 = 1;
/// §1071 `last_box_code`: `chr_code` for `.{lastbox}'
pub const LAST_BOX_CODE: i32 = 2;
/// §1071 `leader_flag`: context code for `.{leaders}'
pub const LEADER_FLAG: i32 = BOX_FLAG + 513;
/// §1071 `ship_out_flag`: context code for `.{shipout}'
pub const SHIP_OUT_FLAG: i32 = BOX_FLAG + 512;
/// §1071 `vsplit_code`: `chr_code` for `.{vsplit}'
pub const VSPLIT_CODE: i32 = 3;
/// §1071 `vtop_code`: `chr_code` for `.{vtop}'
pub const VTOP_CODE: i32 = 4;

impl Globals {
    /// §1060 `append_glue` — `procedure append_glue;`
    pub fn append_glue(&mut self) {
        self.unported(1060)
    }

    /// §1061 `append_kern` — `procedure append_kern;`
    pub fn append_kern(&mut self) {
        self.unported(1061)
    }

    /// §1064 `off_save` — `procedure off_save;`
    pub fn off_save(&mut self) {
        self.unported(1064)
    }

    /// §1068 `handle_right_brace` — `procedure handle_right_brace;`
    pub fn handle_right_brace(&mut self) {
        self.unported(1068)
    }

    /// §1069 `extra_right_brace` — `procedure extra_right_brace;`
    pub fn extra_right_brace(&mut self) {
        self.unported(1069)
    }

    /// §1070 `normal_paragraph` — `procedure normal_paragraph;`
    pub fn normal_paragraph(&mut self) {
        self.unported(1070)
    }

    /// §1075 `box_end` — `procedure box_end(box_context:integer);`
    pub fn box_end(&mut self, box_context: i32) {
        let _ = (box_context,);
        self.unported(1075)
    }

    /// §1079 `begin_box` — `procedure begin_box(box_context:integer);`
    pub fn begin_box(&mut self, box_context: i32) {
        let _ = (box_context,);
        self.unported(1079)
    }

    /// §1084 `scan_box` — `procedure scan_box(box_context:integer);`
    pub fn scan_box(&mut self, box_context: i32) {
        let _ = (box_context,);
        self.unported(1084)
    }

    /// §1086 `package` — `procedure package(c:small_number);`
    pub fn package(&mut self, c: i32) {
        let _ = (c,);
        self.unported(1086)
    }

    /// §1091 `norm_min` — `function norm_min(h:integer):small_number;`
    pub fn norm_min(&mut self, h: i32) -> i32 {
        let _ = (h,);
        self.unported(1091)
    }

    /// §1091 `new_graf` — `procedure new_graf(indented:boolean);`
    pub fn new_graf(&mut self, indented: bool) {
        let _ = (indented,);
        self.unported(1091)
    }

    /// §1093 `indent_in_hmode` — `procedure indent_in_hmode;`
    pub fn indent_in_hmode(&mut self) {
        self.unported(1093)
    }

    /// §1095 `head_for_vmode` — `procedure head_for_vmode;`
    pub fn head_for_vmode(&mut self) {
        self.unported(1095)
    }

    /// §1096 `end_graf` — `procedure end_graf;`
    pub fn end_graf(&mut self) {
        self.unported(1096)
    }

    /// §1099 `begin_insert_or_adjust` — `procedure begin_insert_or_adjust;`
    pub fn begin_insert_or_adjust(&mut self) {
        self.unported(1099)
    }

    /// §1101 `make_mark` — `procedure make_mark;`
    pub fn make_mark(&mut self) {
        self.unported(1101)
    }

    /// §1103 `append_penalty` — `procedure append_penalty;`
    pub fn append_penalty(&mut self) {
        self.unported(1103)
    }

    /// §1105 `delete_last` — `procedure delete_last;`
    pub fn delete_last(&mut self) {
        self.unported(1105)
    }

    /// §1110 `unpackage` — `procedure unpackage;`
    pub fn unpackage(&mut self) {
        self.unported(1110)
    }

    /// §1113 `append_italic_correction` — `procedure append_italic_correction;`
    pub fn append_italic_correction(&mut self) {
        self.unported(1113)
    }

    /// §1117 `append_discretionary` — `procedure append_discretionary;`
    pub fn append_discretionary(&mut self) {
        self.unported(1117)
    }

    /// §1119 `build_discretionary` — `procedure build_discretionary;`
    pub fn build_discretionary(&mut self) {
        self.unported(1119)
    }

    /// §1123 `make_accent` — `procedure make_accent;`
    pub fn make_accent(&mut self) {
        self.unported(1123)
    }

    /// §1127 `align_error` — `procedure align_error;`
    pub fn align_error(&mut self) {
        self.unported(1127)
    }

    /// §1129 `no_align_error` — `procedure no_align_error;`
    pub fn no_align_error(&mut self) {
        self.unported(1129)
    }

    /// §1129 `omit_error` — `procedure omit_error;`
    pub fn omit_error(&mut self) {
        self.unported(1129)
    }

    /// §1131 `do_endv` — `procedure do_endv;`
    pub fn do_endv(&mut self) {
        self.unported(1131)
    }

    /// §1135 `cs_error` — `procedure cs_error;`
    pub fn cs_error(&mut self) {
        self.unported(1135)
    }
}
