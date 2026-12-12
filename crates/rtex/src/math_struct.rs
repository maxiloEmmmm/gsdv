//! [34] Data structures for math mode (tex.web §680–§698).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §681 `math_char`: `math_type` when the attribute is simple
pub const MATH_CHAR: i32 = 1;
/// §681 `math_text_char`: `math_type` when italic correction is dubious
pub const MATH_TEXT_CHAR: i32 = 4;
/// §681 `noad_size`: number of words in a normal noad
pub const NOAD_SIZE: i32 = 4;
/// §681 `sub_box`: `math_type` when the attribute is a box
pub const SUB_BOX: i32 = 2;
/// §681 `sub_mlist`: `math_type` when the attribute is a formula
pub const SUB_MLIST: i32 = 3;
/// §682 `bin_noad`: `type` of a noad classified Bin
pub const BIN_NOAD: i32 = ORD_NOAD + 2;
/// §682 `close_noad`: `type` of a noad classified Close
pub const CLOSE_NOAD: i32 = ORD_NOAD + 5;
/// §682 `inner_noad`: `type` of a noad classified Inner
pub const INNER_NOAD: i32 = ORD_NOAD + 7;
/// §682 `limits`: `subtype` of `op_noad` whose scripts are to be above, below
pub const LIMITS: i32 = 1;
/// §682 `no_limits`: `subtype` of `op_noad` whose scripts are to be normal
pub const NO_LIMITS: i32 = 2;
/// §682 `op_noad`: `type` of a noad classified Op
pub const OP_NOAD: i32 = ORD_NOAD + 1;
/// §682 `open_noad`: `type` of a noad classified Open
pub const OPEN_NOAD: i32 = ORD_NOAD + 4;
/// §682 `ord_noad`: `type` of a noad classified Ord
pub const ORD_NOAD: i32 = UNSET_NODE + 3;
/// §682 `punct_noad`: `type` of a noad classified Punct
pub const PUNCT_NOAD: i32 = ORD_NOAD + 6;
/// §682 `rel_noad`: `type` of a noad classified Rel
pub const REL_NOAD: i32 = ORD_NOAD + 3;
/// §683 `default_code`: denotes `default_rule_thickness`
pub const DEFAULT_CODE: i32 = 0o10000000000;
/// §683 `fraction_noad`: `type` of a noad for generalized fractions
pub const FRACTION_NOAD: i32 = RADICAL_NOAD + 1;
/// §683 `fraction_noad_size`: number of `mem` words in a fraction noad
pub const FRACTION_NOAD_SIZE: i32 = 6;
/// §683 `radical_noad`: `type` of a noad for square roots
pub const RADICAL_NOAD: i32 = INNER_NOAD + 1;
/// §683 `radical_noad_size`: number of `mem` words in a radical noad
pub const RADICAL_NOAD_SIZE: i32 = 5;
/// §687 `accent_noad`: `type` of a noad for accented subformulas
pub const ACCENT_NOAD: i32 = OVER_NOAD + 1;
/// §687 `accent_noad_size`: number of `mem` words in an accent noad
pub const ACCENT_NOAD_SIZE: i32 = 5;
/// §687 `left_noad`: `type` of a noad for .{left}
pub const LEFT_NOAD: i32 = VCENTER_NOAD + 1;
/// §687 `over_noad`: `type` of a noad for overlining
pub const OVER_NOAD: i32 = UNDER_NOAD + 1;
/// §687 `right_noad`: `type` of a noad for .{right}
pub const RIGHT_NOAD: i32 = LEFT_NOAD + 1;
/// §687 `under_noad`: `type` of a noad for underlining
pub const UNDER_NOAD: i32 = FRACTION_NOAD + 1;
/// §687 `vcenter_noad`: `type` of a noad for .{vcenter}
pub const VCENTER_NOAD: i32 = ACCENT_NOAD + 1;
/// §688 `cramped`: add this to an uncramped style if you want to cramp it
pub const CRAMPED: i32 = 1;
/// §688 `display_style`: `subtype` for .{displaystyle}
pub const DISPLAY_STYLE: i32 = 0;
/// §688 `script_script_style`: `subtype` for .{scriptscriptstyle}
pub const SCRIPT_SCRIPT_STYLE: i32 = 6;
/// §688 `script_style`: `subtype` for .{scriptstyle}
pub const SCRIPT_STYLE: i32 = 4;
/// §688 `style_node`: `type` of a style node
pub const STYLE_NODE: i32 = UNSET_NODE + 1;
/// §688 `style_node_size`: number of words in a style node
pub const STYLE_NODE_SIZE: i32 = 3;
/// §688 `text_style`: `subtype` for .{textstyle}
pub const TEXT_STYLE: i32 = 2;
/// §689 `choice_node`: `type` of a choice node
pub const CHOICE_NODE: i32 = UNSET_NODE + 2;

impl Globals {
    /// §686 `new_noad` — `function new_noad:pointer;`
    pub fn new_noad(&mut self) -> i32 {
        self.unported(686)
    }

    /// §688 `new_style` — `function new_style(s:small_number):pointer;`
    pub fn new_style(&mut self, s: i32) -> i32 {
        let _ = (s,);
        self.unported(688)
    }

    /// §689 `new_choice` — `function new_choice:pointer;`
    pub fn new_choice(&mut self) -> i32 {
        self.unported(689)
    }

    /// §691 `print_fam_and_char` — `procedure print_fam_and_char(p:pointer);`
    pub fn print_fam_and_char(&mut self, p: i32) {
        let _ = (p,);
        self.unported(691)
    }

    /// §691 `print_delimiter` — `procedure print_delimiter(p:pointer);`
    pub fn print_delimiter(&mut self, p: i32) {
        let _ = (p,);
        self.unported(691)
    }

    /// §692 `print_subsidiary_data` — `procedure print_subsidiary_data(p:pointer;c:ASCII_code);`
    pub fn print_subsidiary_data(&mut self, p: i32, c: i32) {
        let _ = (p, c);
        self.unported(692)
    }

    /// §693 `show_info` — `procedure show_info;`
    pub fn show_info(&mut self) {
        self.unported(693)
    }

    /// §694 `print_style` — `procedure print_style(c:integer);`
    pub fn print_style(&mut self, c: i32) {
        let _ = (c,);
        self.unported(694)
    }
}
