//! [53a] e-TeX `\middle` and TeX--XeT, mixed-direction typesetting
//! (etex.web §1428–§1481).
//!
//! The many fragments of this range that tex.web procedures expand
//! (`hpack`, `hlist_out`, `ship_out`, `post_line_break`, `init_math`,
//! `after_math`, `mlist_to_hlist`, `math_left_right`, …) live in the
//! modules of those procedures; this module holds the constants, macros
//! and procedures that etex.ch declares in its own sections.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1450 `edge_node=style_node`: a `style_node` does not occur in hlists.
pub const EDGE_NODE: i32 = STYLE_NODE;
/// §1450 `edge_node_size=style_node_size`: number of words in an edge node.
pub const EDGE_NODE_SIZE: i32 = STYLE_NODE_SIZE;

impl Globals {
    /// §1431 `TeXXeT_state==eTeX_state(TeXXeT_code)`.
    /// Example: `\TeXXeTstate=1` -> `1`.
    #[inline]
    pub fn texxet_state(&self) -> i32 {
        self.etex_state(TEXXET_CODE)
    }

    /// §1431 `TeXXeT_en==(TeXXeT_state>0)`: is TeX--XeT enabled?
    /// Example: compatibility mode -> `false`.
    #[inline]
    pub fn texxet_en(&self) -> bool {
        self.texxet_state() > 0
    }

    /// §1436 `put_LR(#)`: pushes LR code `x` on the `LR_ptr` stack.
    /// Example: `put_LR(before)` -> `info(LR_ptr)=before`.
    #[inline]
    pub fn put_lr(&mut self, x: i32) {
        self.temp_ptr = self.get_avail();
        self.set_info(self.temp_ptr, x);
        self.set_link(self.temp_ptr, self.lr_ptr);
        self.lr_ptr = self.temp_ptr;
    }

    /// §1436 `push_LR(#)==put_LR(end_LR_type(#))`: pushes the end code
    /// matching math node `p`.
    /// Example: `\beginL` node -> pushes `end_L_code`.
    #[inline]
    pub fn push_lr(&mut self, p: i32) {
        let t = self.end_lr_type(p);
        self.put_lr(t);
    }

    /// §1436 `pop_LR`: pops the `LR_ptr` stack.
    /// Example: after `put_LR(x)` -> `LR_ptr` as before.
    #[inline]
    pub fn pop_lr(&mut self) {
        self.temp_ptr = self.lr_ptr;
        self.lr_ptr = self.link(self.temp_ptr);
        self.free_avail(self.temp_ptr);
    }

    /// §1448 `LR_dir(#)==(subtype(#) div R_code)`: text direction of a
    /// math node. Example: `\beginR` node -> `right_to_left`.
    #[inline]
    pub fn lr_dir(&self, p: i32) -> i32 {
        self.subtype(p) / R_CODE
    }

    /// §1450 `edge_dist(#)==depth(#)`: new `left_edge` position relative
    /// to `cur_h` (after `width` has been taken into account).
    #[inline]
    pub fn edge_dist(&self, p: i32) -> i32 {
        self.depth(p)
    }

    /// §1450 set `edge_dist(#)`.
    #[inline]
    pub fn set_edge_dist(&mut self, p: i32, v: i32) {
        self.set_depth(p, v)
    }

    /// §1450 `new_edge`: creates an edge node of subtype `s` and width `w`.
    /// Example: `new_edge(right_to_left, 0)` -> fresh edge node.
    pub fn new_edge(&mut self, s: i32, w: i32) -> i32 {
        let _ = (s, w);
        self.unported(1450)
    }

    /// §1454 `reverse`: reverses the hlist segment starting at `temp_ptr`
    /// onto tail `t` inside box `this_box`, updating the glue rounding
    /// state `cur_g`/`cur_glue` (Pascal `var` parameters).
    /// Example: R-text `abc` -> list `cba` followed by `t`.
    pub fn reverse(&mut self, this_box: i32, t: i32, cur_g: &mut i32, cur_glue: &mut f64) -> i32 {
        let _ = (this_box, t, cur_g, cur_glue);
        self.unported(1454)
    }

    /// §1468 `just_copy`: copies those nodes of hlist `p` that are needed
    /// for `\predisplaysize` to the list `h..t`.
    /// Example: used by `init_math` for the last line before a display.
    pub fn just_copy(&mut self, p: i32, h: i32, t: i32) {
        let _ = (p, h, t);
        self.unported(1468)
    }

    /// §1473 `just_reverse`: reverses the list after `p` for the
    /// natural-width computation of R-text.
    /// Example: used by `init_math` when the line ends with R-text.
    pub fn just_reverse(&mut self, p: i32) {
        let _ = p;
        self.unported(1473)
    }

    /// §1479 `app_display`: appends the displayed equation `b` with
    /// prototype box `j` and displacement `d` to the vertical list.
    /// Example: `after_math` -> `app_display(j,b,d)`.
    pub fn app_display(&mut self, j: i32, b: i32, d: i32) {
        let _ = (j, b, d);
        self.unported(1479)
    }
}
