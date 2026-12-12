//! The pdfTeX primitives that LaTeX3 requires of its engine: `\expanded`
//! and `\pdfstrcmp` (pdftex.web §494–§498, §686, §1537).
//!
//! Section numbers in this module are those of pdftex.web (pdfTeX
//! 1.40), prefixed `pdftex.web`; everything else in rtex uses etex.web
//! numbers. rtex generates these primitives in extended mode only (see
//! `generate_etex_primitives`). The conversion cases themselves are
//! spliced into `conv_toks` (build_tokens.rs) as pdftex.web §497/§498 do.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// pdftex.web §494 `expanded_code=etex_convert_codes`: command code for
/// `\expanded`.
pub const EXPANDED_CODE: i32 = ETEX_CONVERT_CODES;
/// pdftex.web §494 `pdftex_first_expand_code=expanded_code+1`: base for
/// pdfTeX's command codes.
pub const PDFTEX_FIRST_EXPAND_CODE: i32 = EXPANDED_CODE + 1;
/// pdftex.web §494 `pdf_strcmp_code=pdftex_first_expand_code+11`: command
/// code for `\pdfstrcmp`.
pub const PDF_STRCMP_CODE: i32 = PDFTEX_FIRST_EXPAND_CODE + 11;
/// pdftex.web §494 `pdftex_convert_codes=pdftex_first_expand_code+26`: end
/// of pdfTeX's command codes (`job_name_code` follows them).
pub const PDFTEX_CONVERT_CODES: i32 = PDFTEX_FIRST_EXPAND_CODE + 26;

impl Globals {
    /// pdftex.web §1537 `scan_pdf_ext_toks`: scans a balanced text with
    /// expansion into `def_ref`, like `\special`.
    /// Example: `\expanded{\a}` -> `def_ref` holds the expansion of `\a`.
    pub fn scan_pdf_ext_toks(&mut self) {
        self.unported(1537)
    }

    /// pdftex.web §1537 `compare_strings`: `\pdfstrcmp{a}{b}` sets
    /// `cur_val` to -1, 0 or 1 by comparing the expanded, `\detokenize`d
    /// texts.
    /// Example: `\pdfstrcmp{a}{b}` -> `cur_val=-1`.
    pub fn compare_strings(&mut self) {
        self.unported(1537)
    }
}
