//! [14] Copying boxes (tex.web §203–§206).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §204 `copy_node_list` — `function copy_node_list(p:pointer):pointer;`
    pub fn copy_node_list(&mut self, p: i32) -> i32 {
        let _ = (p,);
        self.unported(204)
    }
}

impl Globals {
    /// §203 `add_token_ref(#)==incr(token_ref_count(#))`: new reference to a token list.
    #[inline]
    pub fn add_token_ref(&mut self, p: i32) {
        self.set_token_ref_count(p, self.token_ref_count(p) + 1)
    }
    /// §203 `add_glue_ref(#)==incr(glue_ref_count(#))`: new reference to a glue spec.
    #[inline]
    pub fn add_glue_ref(&mut self, p: i32) {
        self.set_glue_ref_count(p, self.glue_ref_count(p) + 1)
    }
}
