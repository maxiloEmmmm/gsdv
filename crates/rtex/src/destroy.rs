//! [13] Destroying boxes (tex.web §199–§202).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §200 `delete_token_ref` — `procedure delete_token_ref(p:pointer);`
    pub fn delete_token_ref(&mut self, p: i32) {
        let _ = (p,);
        self.unported(200)
    }

    /// §201 `delete_glue_ref` — `procedure delete_glue_ref(p:pointer);`
    pub fn delete_glue_ref(&mut self, p: i32) {
        let _ = (p,);
        self.unported(201)
    }

    /// §202 `flush_node_list` — `procedure flush_node_list(p:pointer);`
    pub fn flush_node_list(&mut self, p: i32) {
        let _ = (p,);
        self.unported(202)
    }
}

impl Globals {
    crate::mem_field!(
        /// §200 `token_ref_count(#) == info(#)`: reference count preceding a token list.
        token_ref_count, set_token_ref_count, lh, set_lh, 0
    );
}
