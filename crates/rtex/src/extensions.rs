//! [53] Extensions (tex.web §1340–§1378).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1341 `close_node`: `subtype` in whatsits that represent streams to .{closeout}
pub const CLOSE_NODE: i32 = 2;
/// §1341 `language_node`: `subtype` in whatsits that change the current language
pub const LANGUAGE_NODE: i32 = 4;
/// §1341 `open_node`: `subtype` in whatsits that represent files to .{openout}
pub const OPEN_NODE: i32 = 0;
/// §1341 `open_node_size`: number of words in an open/whatsit node
pub const OPEN_NODE_SIZE: i32 = 3;
/// §1341 `special_node`: `subtype` in whatsits that represent .{special} things
pub const SPECIAL_NODE: i32 = 3;
/// §1341 `write_node`: `subtype` in whatsits that represent things to .{write}
pub const WRITE_NODE: i32 = 1;
/// §1341 `write_node_size`: number of words in a write/whatsit node
pub const WRITE_NODE_SIZE: i32 = 2;
/// §1344 `immediate_code`: command modifier for .{immediate}
pub const IMMEDIATE_CODE: i32 = 4;
/// §1344 `set_language_code`: command modifier for .{setlanguage}
pub const SET_LANGUAGE_CODE: i32 = 5;
/// §1371 `end_write_token`.
pub const END_WRITE_TOKEN: i32 = CS_TOKEN_FLAG + END_WRITE;

impl Globals {
    crate::mem_field!(
        /// §1341 `what_lang(#)==link(#+1)`: language number, in the range `0..255`.
        what_lang, set_what_lang, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §1341 `what_lhm(#)==type(#+1)`: minimum left fragment, in the range `1..63`.
        what_lhm, set_what_lhm, b0, set_b0, 1
    );
    crate::mem_field!(
        /// §1341 `what_rhm(#)==subtype(#+1)`: minimum right fragment, in the range `1..63`.
        what_rhm, set_what_rhm, b1, set_b1, 1
    );
    crate::mem_field!(
        /// §1341 `write_tokens(#)==link(#+1)`: reference count of token list to write.
        write_tokens, set_write_tokens, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §1341 `write_stream(#)==info(#+1)`: stream number (0 to 17).
        write_stream, set_write_stream, lh, set_lh, 1
    );
    crate::mem_field!(
        /// §1341 `open_name(#)==link(#+1)`: string number of file name to open.
        open_name, set_open_name, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §1341 `open_area(#)==info(#+2)`: string number of file area for `open_name`.
        open_area, set_open_area, lh, set_lh, 2
    );
    crate::mem_field!(
        /// §1341 `open_ext(#)==link(#+2)`: string number of file extension for `open_name`.
        open_ext, set_open_ext, rh, set_rh, 2
    );

    /// §1362 `adv_past(#)`: a language whatsit `p` passed by the
    /// `line_break` (§866) or pre-hyphenation (§896) loop sets the current
    /// language and hyphen minima. Example: `\setlanguage1` node ->
    /// `cur_lang=1`, `l_hyf=what_lhm(p)`, `r_hyf=what_rhm(p)`.
    #[inline]
    pub fn adv_past(&mut self, p: i32) {
        if self.subtype(p) == LANGUAGE_NODE {
            self.cur_lang = self.what_lang(p);
            self.l_hyf = self.what_lhm(p);
            self.r_hyf = self.what_rhm(p);
        }
    }

    /// §1348 `do_extension` — `procedure do_extension;`
    pub fn do_extension(&mut self) {
        self.unported(1348)
    }

    /// §1349 `new_whatsit` — `procedure new_whatsit(s:small_number;w:small_number);`
    pub fn new_whatsit(&mut self, s: i32, w: i32) {
        let _ = (s, w);
        self.unported(1349)
    }

    /// §1350 `new_write_whatsit` — `procedure new_write_whatsit(w:small_number);`
    pub fn new_write_whatsit(&mut self, w: i32) {
        let _ = (w,);
        self.unported(1350)
    }

    /// §1355 `print_write_whatsit` — `procedure print_write_whatsit(s:str_number;p:pointer);`
    pub fn print_write_whatsit(&mut self, s: impl Into<PStr>, p: i32) {
        let _ = (s, p);
        self.unported(1355)
    }

    /// §1368 `special_out` — `procedure special_out(p:pointer);`
    pub fn special_out(&mut self, p: i32) {
        let _ = (p,);
        self.unported(1368)
    }

    /// §1370 `write_out` — `procedure write_out(p:pointer);`
    pub fn write_out(&mut self, p: i32) {
        let _ = (p,);
        self.unported(1370)
    }

    /// §1373 `out_what` — `procedure out_what(p:pointer);`
    pub fn out_what(&mut self, p: i32) {
        let _ = (p,);
        self.unported(1373)
    }

    /// §1376 `fix_language` — `procedure fix_language;`
    pub fn fix_language(&mut self) {
        self.unported(1376)
    }
}
