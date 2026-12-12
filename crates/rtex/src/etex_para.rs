//! [53a] e-TeX paragraph and page extensions: `\lastlinefit`,
//! `\savinghyphcodes`, `\savingvdiscards` (`\pagediscards`,
//! `\splitdiscards`) and the penalties arrays `\interlinepenalties` …
//! (etex.web §1577–§1601).
//!
//! The fragments of this range are spliced into `line_break`/`try_break`
//! (linebreak.rs), `post_line_break`, `new_patterns`/`init_trie`
//! (trie_init.rs), `prune_page_top`/`vsplit`, the page builder, `unpackage`
//! and `scan_something_internal`; this module holds the constants and
//! macros declared in the range.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1577 `active_node_size_extended=5`: number of words in extended
/// active nodes.
pub const ACTIVE_NODE_SIZE_EXTENDED: i32 = 5;

impl Globals {
    crate::mem_field!(
        /// §1577 `active_short(#)==mem[#+3].sc`: `shortfall` of this line.
        active_short, set_active_short, sc, set_sc, 3
    );
    crate::mem_field!(
        /// §1577 `active_glue(#)==mem[#+4].sc`: corresponding glue stretch
        /// or shrink.
        active_glue, set_active_glue, sc, set_sc, 4
    );

    /// §1589 `hyph_root==trie_r[0]`: root of the linked trie for
    /// `hyph_codes`.
    #[inline]
    pub fn hyph_root(&self) -> i32 {
        self.trie_r[0]
    }

    /// §1589 set `hyph_root`.
    #[inline]
    pub fn set_hyph_root(&mut self, v: i32) {
        self.trie_r[0] = v;
    }

    /// §1593 `set_hyph_index`: sets `hyph_index` for `cur_lang` (0 when
    /// no hyphenation codes were saved for it). Used wherever `cur_lang`
    /// changes before hyphenation (§891, §934, §1362).
    /// Example: no `\savinghyphcodes` -> `hyph_index=0`; codes saved for
    /// language 1 and `cur_lang=1` -> `hyph_index=trie_link(hyph_start+1)`.
    pub fn set_hyph_index(&mut self) {
        if self.trie_char(self.hyph_start + self.cur_lang) != qi(self.cur_lang) {
            self.hyph_index = 0; // no hyphenation codes for cur_lang
        } else {
            self.hyph_index = self.trie_link(self.hyph_start + self.cur_lang);
        }
    }

    /// §1593 `set_lc_code(#)`: sets `hc[0]` to the hyphenation code or
    /// `lc_code` of character `c`, replacing `lc_code(c)` in the
    /// hyphenation routines (§896–§898, §937).
    /// Example: `hyph_index=0` -> `hc[0]=lc_code(c)`; saved code table
    /// without `c` -> `hc[0]=0`.
    pub fn set_lc_code(&mut self, c: i32) {
        if self.hyph_index == 0 {
            self.hc[0] = self.lc_code(c);
        } else if self.trie_char(self.hyph_index + c) != qi(c) {
            self.hc[0] = 0;
        } else {
            self.hc[0] = qo(self.trie_op(self.hyph_index + c));
        }
    }

    /// §1594 `tail_page_disc==disc_ptr[copy_code]`: last item removed by
    /// page builder.
    #[inline]
    pub fn tail_page_disc(&self) -> i32 {
        self.disc_ptr[COPY_CODE]
    }

    /// §1594 set `tail_page_disc`.
    #[inline]
    pub fn set_tail_page_disc(&mut self, v: i32) {
        self.disc_ptr[COPY_CODE] = v;
    }

    /// §1594 `page_disc==disc_ptr[last_box_code]`: first item removed by
    /// page builder.
    #[inline]
    pub fn page_disc(&self) -> i32 {
        self.disc_ptr[LAST_BOX_CODE]
    }

    /// §1594 set `page_disc`.
    #[inline]
    pub fn set_page_disc(&mut self, v: i32) {
        self.disc_ptr[LAST_BOX_CODE] = v;
    }

    /// §1594 `split_disc==disc_ptr[vsplit_code]`: first item removed by
    /// `\vsplit`.
    #[inline]
    pub fn split_disc(&self) -> i32 {
        self.disc_ptr[VSPLIT_CODE]
    }

    /// §1594 set `split_disc`.
    #[inline]
    pub fn set_split_disc(&mut self, v: i32) {
        self.disc_ptr[VSPLIT_CODE] = v;
    }
}
