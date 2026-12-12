//! [37] Alignment (tex.web §768–§812).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §770 `align_stack_node_size`: number of `mem` words to save alignment states
pub const ALIGN_STACK_NODE_SIZE: i32 = 5;
/// §780 `cr_code`: distinct from `span_code` and from any character
pub const CR_CODE: i32 = 257;
/// §780 `cr_cr_code`: this distinguishes .{crcr} from .{cr}
pub const CR_CR_CODE: i32 = CR_CODE + 1;
/// §780 `end_template_token`.
pub const END_TEMPLATE_TOKEN: i32 = CS_TOKEN_FLAG + FROZEN_END_TEMPLATE;
/// §780 `span_code`: distinct from any character
pub const SPAN_CODE: i32 = 256;
/// §797 `span_node_size`: number of `mem` words for a span node
pub const SPAN_NODE_SIZE: i32 = 2;

impl Globals {
    /// §772 `push_alignment` — `procedure push_alignment;`
    pub fn push_alignment(&mut self) {
        self.unported(772)
    }

    /// §772 `pop_alignment` — `procedure pop_alignment;`
    pub fn pop_alignment(&mut self) {
        self.unported(772)
    }

    /// §774 `init_align` — `procedure init_align;`
    pub fn init_align(&mut self) {
        self.unported(774)
    }

    /// §782 `get_preamble_token` — `procedure get_preamble_token;`
    pub fn get_preamble_token(&mut self) {
        self.unported(782)
    }

    /// §785 `align_peek` — `procedure align_peek;`
    pub fn align_peek(&mut self) {
        self.unported(785)
    }

    /// §786 `init_row` — `procedure init_row;`
    pub fn init_row(&mut self) {
        self.unported(786)
    }

    /// §787 `init_span` — `procedure init_span(p:pointer);`
    pub fn init_span(&mut self, p: i32) {
        let _ = (p,);
        self.unported(787)
    }

    /// §788 `init_col` — `procedure init_col;`
    pub fn init_col(&mut self) {
        self.unported(788)
    }

    /// §791 `fin_col` — `function fin_col:boolean;`
    pub fn fin_col(&mut self) -> bool {
        self.unported(791)
    }

    /// §799 `fin_row` — `procedure fin_row;`
    pub fn fin_row(&mut self) {
        self.unported(799)
    }

    /// §800 `fin_align` — `procedure fin_align;`
    pub fn fin_align(&mut self) {
        self.unported(800)
    }
}
