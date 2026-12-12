//! [38] Breaking paragraphs into lines (tex.web §813–§861).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §817 `decent_fit`: fitness classification for all other lines
pub const DECENT_FIT: i32 = 2;
/// §817 `loose_fit`: fitness classification for lines stretching 0.5 to 1.0 of their
pub const LOOSE_FIT: i32 = 1;
/// §817 `tight_fit`: fitness classification for lines shrinking 0.5 to 1.0 of their
pub const TIGHT_FIT: i32 = 3;
/// §817 `very_loose_fit`: fitness classification for lines stretching more than
pub const VERY_LOOSE_FIT: i32 = 0;
/// §819 `active_node_size`: number of words in active nodes
pub const ACTIVE_NODE_SIZE: i32 = 3;
/// §819 `hyphenated`: the `type` of an active node that breaks at a `disc_node`
pub const HYPHENATED: i32 = 1;
/// §819 `last_active`: the active list ends where it begins
pub const LAST_ACTIVE: i32 = ACTIVE;
/// §819 `unhyphenated`: the `type` of a normal active break node
pub const UNHYPHENATED: i32 = 0;
/// §821 `passive_node_size`: number of words in passive nodes
pub const PASSIVE_NODE_SIZE: i32 = 2;
/// §822 `delta_node`: `type` field in a delta node
pub const DELTA_NODE: i32 = 2;
/// §822 `delta_node_size`: number of words in a delta node
pub const DELTA_NODE_SIZE: i32 = 7;
/// §833 `awful_bad`: more than a billion demerits
pub const AWFUL_BAD: i32 = 0o7777777777;

impl Globals {
    /// §815 `line_break` — `procedure line_break(final_widow_penalty:integer);`
    pub fn line_break(&mut self, final_widow_penalty: i32) {
        let _ = (final_widow_penalty,);
        self.unported(815)
    }

    /// §826 `finite_shrink` — `function finite_shrink(p:pointer):pointer;`
    pub fn finite_shrink(&mut self, p: i32) -> i32 {
        let _ = (p,);
        self.unported(826)
    }

    /// §829 `try_break` — `procedure try_break(pi:integer;break_type:small_number);`
    pub fn try_break(&mut self, pi: i32, break_type: i32) {
        let _ = (pi, break_type);
        self.unported(829)
    }
}
