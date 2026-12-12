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
/// §687 (etex.ch) `middle_noad==1`: `subtype` of right noad representing
/// `\middle`
pub const MIDDLE_NOAD: i32 = 1;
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

/// §681 `nucleus(#)==#+1`: the `nucleus` field of a noad.
/// Example: `nucleus(100) -> 101`.
#[inline]
pub const fn nucleus(p: i32) -> i32 {
    p + 1
}
/// §681 `supscr(#)==#+2`: the `supscr` field of a noad.
/// Example: `supscr(100) -> 102`.
#[inline]
pub const fn supscr(p: i32) -> i32 {
    p + 2
}
/// §681 `subscr(#)==#+3`: the `subscr` field of a noad.
/// Example: `subscr(100) -> 103`.
#[inline]
pub const fn subscr(p: i32) -> i32 {
    p + 3
}
/// §683 `left_delimiter(#)==#+4`: first delimiter field of a noad.
/// Example: `left_delimiter(100) -> 104`.
#[inline]
pub const fn left_delimiter(p: i32) -> i32 {
    p + 4
}
/// §683 `right_delimiter(#)==#+5`: second delimiter field of a fraction noad.
/// Example: `right_delimiter(100) -> 105`.
#[inline]
pub const fn right_delimiter(p: i32) -> i32 {
    p + 5
}
/// §683 `numerator==supscr`: `numerator` field in a fraction noad.
/// Example: `numerator(100) -> 102`.
#[inline]
pub const fn numerator(p: i32) -> i32 {
    supscr(p)
}
/// §683 `denominator==subscr`: `denominator` field in a fraction noad.
/// Example: `denominator(100) -> 103`.
#[inline]
pub const fn denominator(p: i32) -> i32 {
    subscr(p)
}
/// §687 `accent_chr(#)==#+4`: the `accent_chr` field of an accent noad.
/// Example: `accent_chr(100) -> 104`.
#[inline]
pub const fn accent_chr(p: i32) -> i32 {
    p + 4
}
/// §687 `delimiter==nucleus`: `delimiter` field in left and right noads.
/// Example: `delimiter(100) -> 101`.
#[inline]
pub const fn delimiter(p: i32) -> i32 {
    nucleus(p)
}

impl Globals {
    crate::mem_field!(
        /// §681 `math_type==link`: kind of a noad field (`math_char`, `sub_box`, …).
        math_type, set_math_type, rh, set_rh, 0
    );
    crate::mem_field!(
        /// §681 `fam==font`: the family of a `math_char` noad field.
        fam, set_fam, b0, set_b0, 0
    );
    crate::mem_field!(
        /// §683 `small_fam(#)==mem[#].qqqq.b0`: `fam` for "small" delimiter.
        small_fam, set_small_fam, b0, set_b0, 0
    );
    crate::mem_field!(
        /// §683 `small_char(#)==mem[#].qqqq.b1`: `character` for "small" delimiter.
        small_char, set_small_char, b1, set_b1, 0
    );
    crate::mem_field!(
        /// §683 `large_fam(#)==mem[#].qqqq.b2`: `fam` for "large" delimiter.
        large_fam, set_large_fam, b2, set_b2, 0
    );
    crate::mem_field!(
        /// §683 `large_char(#)==mem[#].qqqq.b3`: `character` for "large" delimiter.
        large_char, set_large_char, b3, set_b3, 0
    );
    crate::mem_field!(
        /// §683 `thickness==width`: `thickness` field in a fraction noad.
        thickness, set_thickness, sc, set_sc, WIDTH_OFFSET
    );
    crate::mem_field!(
        /// §689 `display_mlist(#)==info(#+1)`: mlist to be used in display style.
        display_mlist, set_display_mlist, lh, set_lh, 1
    );
    crate::mem_field!(
        /// §689 `text_mlist(#)==link(#+1)`: mlist to be used in text style.
        text_mlist, set_text_mlist, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §689 `script_mlist(#)==info(#+2)`: mlist to be used in script style.
        script_mlist, set_script_mlist, lh, set_lh, 2
    );
    crate::mem_field!(
        /// §689 `script_script_mlist(#)==link(#+2)`: mlist to be used in scriptscript style.
        script_script_mlist, set_script_script_mlist, rh, set_rh, 2
    );

    /// §687 `scripts_allowed(#)==(type(#)>=ord_noad)and(type(#)<left_noad)`.
    /// Example: an `ord_noad` -> `true`; a `left_noad` -> `false`.
    #[inline]
    pub fn scripts_allowed(&self, p: i32) -> bool {
        self.type_(p) >= ORD_NOAD && self.type_(p) < LEFT_NOAD
    }

    /// §686 `new_noad` — `function new_noad:pointer;`
    /// Creates an `ord_noad` whose three fields are empty.
    /// Example: `new_noad() -> p` with `type(p)=ord_noad`, `math_type(nucleus(p))=empty`.
    pub fn new_noad(&mut self) -> i32 {
        let p = self.get_node(NOAD_SIZE);
        self.set_type(p, ORD_NOAD);
        self.set_subtype(p, NORMAL);
        self.mem[nucleus(p)] = self.empty_field;
        self.mem[subscr(p)] = self.empty_field;
        self.mem[supscr(p)] = self.empty_field;
        p
    }

    /// §688 `new_style` — `function new_style(s:small_number):pointer;`
    /// Creates a style node for `\displaystyle` and friends.
    /// Example: `new_style(text_style) -> p` with `subtype(p)=2`.
    pub fn new_style(&mut self, s: i32) -> i32 {
        let p = self.get_node(STYLE_NODE_SIZE);
        self.set_type(p, STYLE_NODE);
        self.set_subtype(p, s);
        self.set_width(p, 0);
        self.set_depth(p, 0); // the `width` and `depth` are not used
        p
    }

    /// §689 `new_choice` — `function new_choice:pointer;`
    /// Creates a choice node for `\mathchoice` with four null mlists.
    /// Example: `new_choice() -> p` with `display_mlist(p)=null`.
    pub fn new_choice(&mut self) -> i32 {
        let p = self.get_node(STYLE_NODE_SIZE);
        self.set_type(p, CHOICE_NODE);
        self.set_subtype(p, 0); // the `subtype` is not used
        self.set_display_mlist(p, NULL);
        self.set_text_mlist(p, NULL);
        self.set_script_mlist(p, NULL);
        self.set_script_script_mlist(p, NULL);
        p
    }

    /// §691 `print_fam_and_char` — `procedure print_fam_and_char(p:pointer);`
    /// Prints family and character of a `math_char` field.
    /// Example: fam 1, char `x` -> `\fam1 x`.
    pub fn print_fam_and_char(&mut self, p: i32) {
        self.print_esc("fam");
        self.print_int(self.fam(p));
        self.print_char(b' ' as i32);
        self.print(qo(self.character(p))); // §68 `print_ASCII == print`
    }

    /// §691 `print_delimiter` — `procedure print_delimiter(p:pointer);`
    /// Prints a delimiter field as a 24-bit hex value.
    /// Example: small (0,`(`) large (3,0) -> `"28300`.
    pub fn print_delimiter(&mut self, p: i32) {
        let mut a: i32; // accumulator
        a = self.small_fam(p) * 256 + qo(self.small_char(p));
        a = a * 0x1000 + self.large_fam(p) * 256 + qo(self.large_char(p));
        if a < 0 {
            self.print_int(a); // this should never happen
        } else {
            self.print_hex(a);
        }
    }

    /// §692 `print_subsidiary_data` — `procedure print_subsidiary_data(p:pointer;c:ASCII_code);`
    /// Displays a noad field, with `c` added to the recursion history.
    /// Example: a `math_char` supscr -> newline, `.^`, `\fam0 2`.
    pub fn print_subsidiary_data(&mut self, p: i32, c: i32) {
        if self.cur_length() >= self.depth_threshold {
            if self.math_type(p) != EMPTY {
                self.print(" []");
            }
        } else {
            self.append_char(c); // include `c` in the recursion history
            self.temp_ptr = p; // prepare for `show_info` if recursion is needed
            match self.math_type(p) {
                MATH_CHAR => {
                    self.print_ln();
                    self.print_current_string();
                    self.print_fam_and_char(p);
                }
                SUB_BOX => self.show_info(), // recursive call
                SUB_MLIST => {
                    if self.info(p) == NULL {
                        self.print_ln();
                        self.print_current_string();
                        self.print("{}");
                    } else {
                        self.show_info(); // recursive call
                    }
                }
                _ => {} // `empty`
            }
            self.flush_char(); // remove `c` from the recursion history
        }
    }

    /// §693 `show_info` — `procedure show_info;`
    /// Displays the list `info(temp_ptr)` (the `forward`-free recursion of §692).
    /// Example: `temp_ptr` at a `sub_box` field -> shows that box.
    pub fn show_info(&mut self) {
        self.show_node_list(self.info(self.temp_ptr));
    }

    /// §694 `print_style` — `procedure print_style(c:integer);`
    /// Prints the style primitive for style code `c`.
    /// Example: `print_style(3) -> \textstyle`.
    pub fn print_style(&mut self, c: i32) {
        match c / 2 {
            0 => self.print_esc("displaystyle"),      // `display_style=0`
            1 => self.print_esc("textstyle"),         // `text_style=2`
            2 => self.print_esc("scriptstyle"),       // `script_style=4`
            3 => self.print_esc("scriptscriptstyle"), // `script_script_style=6`
            _ => self.print("Unknown style!"),
        }
    }
}
