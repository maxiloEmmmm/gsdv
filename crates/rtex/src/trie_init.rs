//! [43] Initializing the hyphenation tables (tex.web §942–§966).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §944 `new_trie_op` — `function new_trie_op(d,n:small_number;v:quarterword):quarterword;`
    pub fn new_trie_op(&mut self, d: i32, n: i32, v: i32) -> i32 {
        let _ = (d, n, v);
        self.unported(944)
    }

    /// §948 `trie_node` — `function trie_node(p:trie_pointer):trie_pointer;`
    pub fn trie_node(&mut self, p: i32) -> i32 {
        let _ = (p,);
        self.unported(948)
    }

    /// §949 `compress_trie` — `function compress_trie(p:trie_pointer):trie_pointer;`
    pub fn compress_trie(&mut self, p: i32) -> i32 {
        let _ = (p,);
        self.unported(949)
    }

    /// §953 `first_fit` — `procedure first_fit(p:trie_pointer);`
    pub fn first_fit(&mut self, p: i32) {
        let _ = (p,);
        self.unported(953)
    }

    /// §957 `trie_pack` — `procedure trie_pack(p:trie_pointer);`
    pub fn trie_pack(&mut self, p: i32) {
        let _ = (p,);
        self.unported(957)
    }

    /// §959 `trie_fix` — `procedure trie_fix(p:trie_pointer);`
    pub fn trie_fix(&mut self, p: i32) {
        let _ = (p,);
        self.unported(959)
    }

    /// §960 `new_patterns` — `procedure new_patterns;`
    pub fn new_patterns(&mut self) {
        self.unported(960)
    }

    /// §966 `init_trie` — `procedure init_trie;`
    pub fn init_trie(&mut self) {
        self.unported(966)
    }
}
