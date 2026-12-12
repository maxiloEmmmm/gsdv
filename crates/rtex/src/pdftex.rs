//! The pdfTeX primitives that LaTeX requires of its engine: `\expanded`
//! and `\pdfstrcmp` for expl3, `\pdffilesize` for latex.ltx,
//! `\pdfelapsedtime` and `\pdfshellescape` for expl3's `l3sys`
//! (pdftex.web §442, §443, §450, §494–§498, §673, §680, §686, §687, §708,
//! §1537, §1555, §1584).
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
/// pdftex.web §494 `pdf_file_size_code=pdftex_first_expand_code+17`:
/// command code for `\pdffilesize`.
pub const PDF_FILE_SIZE_CODE: i32 = PDFTEX_FIRST_EXPAND_CODE + 17;
/// pdftex.web §494 `pdftex_convert_codes=pdftex_first_expand_code+26`: end
/// of pdfTeX's command codes (`job_name_code` follows them).
pub const PDFTEX_CONVERT_CODES: i32 = PDFTEX_FIRST_EXPAND_CODE + 26;

/// pdftex.web §442 `pdftex_first_rint_code=badness_code+1`: base for
/// pdfTeX's `last_item` codes.
pub const PDFTEX_FIRST_RINT_CODE: i32 = BADNESS_CODE + 1;
/// pdftex.web §442 `elapsed_time_code=pdftex_first_rint_code+10`: code
/// for `\pdfelapsedtime`.
pub const ELAPSED_TIME_CODE: i32 = PDFTEX_FIRST_RINT_CODE + 10;
/// pdftex.web §442 `pdf_shell_escape_code=pdftex_first_rint_code+11`:
/// code for `\pdfshellescape`.
pub const PDF_SHELL_ESCAPE_CODE: i32 = PDFTEX_FIRST_RINT_CODE + 11;
/// pdftex.web §442 `pdftex_last_item_codes=pdftex_first_rint_code+13`:
/// end of pdfTeX's `last_item` codes (`eTeX_int` follows them).
pub const PDFTEX_LAST_ITEM_CODES: i32 = PDFTEX_FIRST_RINT_CODE + 13;

/// pdftex.web §687 `max_integer=@"7FFFFFFF`: 2^31-1.
pub const MAX_INTEGER: i32 = 0x7FFF_FFFF;

/// pdfTeX's `seconds_and_micros(s,m)` (texmfmp.c): the system time as
/// whole seconds since the epoch and the microseconds past them.
/// Example: at 1700000000.25 s -> `(1700000000, 250000)`.
pub fn seconds_and_micros() -> (i32, i32) {
    let d = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    (d.as_secs() as i32, d.subsec_micros() as i32)
}

impl Globals {
    /// pdftex.web §1555 `get_microinterval`: time since `epochseconds`/
    /// `microseconds` in scaled seconds (1/65536 s), `max_integer` after
    /// 32767 s; the value of `\pdfelapsedtime`.
    /// Example: 1.5 s after the start -> `98304`.
    pub fn get_microinterval(&mut self) -> i32 {
        let (s, m) = seconds_and_micros();
        if s - self.epochseconds > 32767 {
            MAX_INTEGER
        } else if self.microseconds > m {
            ((s - 1 - self.epochseconds) * 65536)
                + (((m + 1000000 - self.microseconds) / 100) * 65536) / 10000
        } else {
            ((s - self.epochseconds) * 65536) + (((m - self.microseconds) / 100) * 65536) / 10000
        }
    }

    /// pdftex.web §497 `pdf_file_size_code` case of `Scan the argument for
    /// command c` in `conv_toks`: scans `{name}` with expansion and inserts
    /// the size of that file in bytes (nothing if it does not exist).
    /// Example: `\pdffilesize{latex.ltx}` -> `540518`.
    pub fn conv_pdf_file_size(&mut self) {
        let save_scanner_status = self.scanner_status;
        let save_warning_index = self.warning_index;
        let save_def_ref = self.def_ref;
        let mut u = 0;
        if self.str_start[self.str_ptr] < self.pool_ptr {
            u = self.make_string(); // save_cur_string
        }
        self.scan_pdf_ext_toks();
        let s = self.tokens_to_string(self.def_ref);
        self.delete_token_ref(self.def_ref);
        self.def_ref = save_def_ref;
        self.warning_index = save_warning_index;
        self.scanner_status = save_scanner_status;
        let b = self.pool_ptr;
        self.get_file_size(s);
        let t = self.str_toks(b);
        self.set_link(GARBAGE, t);
        self.flush_str(s);
        self.ins_list(self.link(TEMP_HEAD));
        if u != 0 {
            self.str_ptr -= 1; // restore_cur_string
        }
    }

    /// pdfTeX's `getfilesize(s)` (utils.c, called by pdftex.web §497):
    /// appends the decimal size of file `s` to the current string, or
    /// nothing if the file is not found. `makecfilename` drops `"`
    /// characters; kpathsea's `kpse_find_tex` is replaced by rtex's input
    /// file lookup (§537: the name as given, then `TEX_area` when the name
    /// has no area). Example: `s="latex.ltx"` -> appends `540518`.
    pub fn get_file_size(&mut self, s: i32) {
        let name: Vec<u8> = (self.str_start[s]..self.str_start[s + 1])
            .map(|k| self.str_pool[k])
            .filter(|&c| c != b'"')
            .collect();
        let name = String::from_utf8_lossy(&name).into_owned();
        let mut paths = vec![name.clone()];
        if !name.contains('/') {
            paths.push(format!("{}{}", crate::files::TEX_AREA, name));
        }
        let size = paths
            .iter()
            .find_map(|p| std::fs::metadata(p).ok().filter(|m| m.is_file()));
        if let Some(m) = size {
            let digits = m.len().to_string();
            self.str_room(digits.len() as i32);
            for c in digits.bytes() {
                self.append_char(c as i32);
            }
        }
    }

    /// pdftex.web §1537 `scan_pdf_ext_toks`: scans a balanced text with
    /// expansion into `def_ref`, like `\special`.
    /// Example: `\expanded{\a}` -> `def_ref` holds the expansion of `\a`.
    pub fn scan_pdf_ext_toks(&mut self) {
        let _ = self.scan_toks(false, true); // like \special (call_func)
    }

    /// pdftex.web §1537 `compare_strings`: `\pdfstrcmp{a}{b}` sets
    /// `cur_val` to -1, 0 or 1 by comparing the expanded, `\detokenize`d
    /// texts.
    /// Example: `\pdfstrcmp{a}{b}` -> `cur_val=-1`.
    pub fn compare_strings(&mut self) {
        let save_cur_cs = self.cur_cs;
        let _ = self.scan_toks(false, true);
        let s1 = self.tokens_to_string(self.def_ref);
        self.delete_token_ref(self.def_ref);
        self.cur_cs = save_cur_cs;
        let _ = self.scan_toks(false, true);
        let s2 = self.tokens_to_string(self.def_ref);
        self.delete_token_ref(self.def_ref);
        let mut i1 = self.str_start[s1];
        let j1 = self.str_start[s1 + 1];
        let mut i2 = self.str_start[s2];
        let j2 = self.str_start[s2 + 1];
        'done: {
            while i1 < j1 && i2 < j2 {
                if self.str_pool[i1] < self.str_pool[i2] {
                    self.cur_val = -1;
                    break 'done;
                }
                if self.str_pool[i1] > self.str_pool[i2] {
                    self.cur_val = 1;
                    break 'done;
                }
                i1 += 1;
                i2 += 1;
            }
            if i1 == j1 && i2 == j2 {
                self.cur_val = 0;
            } else if i1 < j1 {
                self.cur_val = 1;
            } else {
                self.cur_val = -1;
            }
        }
        // done:
        self.flush_str(s2);
        self.flush_str(s1);
        self.cur_val_level = INT_VAL;
    }

    /// pdftex.web §686 `tokens_to_string`: the string shown by the token
    /// list `p` (with its reference count), as `\detokenize` would show it.
    /// Example: list `\a b` -> string `"\a b"`.
    pub fn tokens_to_string(&mut self, p: i32) -> i32 {
        if self.selector == NEW_STRING {
            self.pdf_error(
                "tokens",
                "tokens_to_string() called while selector = new_string",
            );
        }
        let old_setting = self.selector;
        self.selector = NEW_STRING;
        self.show_token_list(self.link(p), NULL, POOL_SIZE - self.pool_ptr);
        self.selector = old_setting;
        self.last_tokens_string = self.make_string();
        self.last_tokens_string
    }

    /// pdftex.web §686 `pdf_error`: a fatal pdfTeX error `t: p`.
    /// Example: `! pdfTeX error (tokens): …` then `succumb`.
    pub fn pdf_error(&mut self, t: &'static str, p: &'static str) -> ! {
        self.normalize_selector();
        self.print_err("pdfTeX error");
        if !t.is_empty() {
            self.print(" (");
            self.print(t);
            self.print(")");
        }
        self.print(": ");
        self.print(p);
        self.succumb()
    }

    /// pdftex.web §1555 `flush_str`: flushes string `s` if it is the last
    /// one (`flushable(#)==(#=str_ptr-1)`, pdftex.web §673).
    /// Example: `flush_str(str_ptr-1)` -> `str_ptr` decremented.
    pub fn flush_str(&mut self, s: i32) {
        if s == self.str_ptr - 1 {
            self.flush_string();
        }
    }
}
