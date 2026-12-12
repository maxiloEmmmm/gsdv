//! [32] Shipping pages out (tex.web §592–§643).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §605 `movement_node_size`: number of words per entry in the down and right stacks
pub const MOVEMENT_NODE_SIZE: i32 = 3;
/// §608 `d_fixed`: `info` corresponding to a {down} that can't change
pub const D_FIXED: i32 = 6;
/// §608 `y_OK`: `info` corresponding to a {down} that can't become a `z`
pub const Y_OK: i32 = 4;
/// §608 `y_here`: `info` when the movement entry points to a `y` command
pub const Y_HERE: i32 = 1;
/// §608 `yz_OK`: `info` corresponding to an unconstrained {down} command
pub const YZ_OK: i32 = 3;
/// §608 `z_OK`: `info` corresponding to a {down} that can't become a `y`
pub const Z_OK: i32 = 5;
/// §608 `z_here`: `info` when the movement entry points to a `z` command
pub const Z_HERE: i32 = 2;
/// §611 `none_seen`: no `y_here` or `z_here` nodes have been encountered yet
pub const NONE_SEEN: i32 = 0;
/// §611 `y_seen`: we have seen `y_here` but not `z_here`
pub const Y_SEEN: i32 = 6;
/// §611 `z_seen`: we have seen `z_here` but not `y_here`
pub const Z_SEEN: i32 = 12;

impl Globals {
    /// §597 `write_dvi` — `procedure write_dvi(a,b:dvi_index);`
    pub fn write_dvi(&mut self, a: i32, b: i32) {
        let _ = (a, b);
        self.unported(597)
    }

    /// §598 `dvi_swap` — `procedure dvi_swap;`
    pub fn dvi_swap(&mut self) {
        self.unported(598)
    }

    /// §600 `dvi_four` — `procedure dvi_four(x:integer);`
    pub fn dvi_four(&mut self, x: i32) {
        let _ = (x,);
        self.unported(600)
    }

    /// §601 `dvi_pop` — `procedure dvi_pop(l:integer);`
    pub fn dvi_pop(&mut self, l: i32) {
        let _ = (l,);
        self.unported(601)
    }

    /// §602 `dvi_font_def` — `procedure dvi_font_def(f:internal_font_number);`
    pub fn dvi_font_def(&mut self, f: i32) {
        let _ = (f,);
        self.unported(602)
    }

    /// §607 `movement` — `procedure movement(w:scaled;o:eight_bits);`
    pub fn movement(&mut self, w: i32, o: i32) {
        let _ = (w, o);
        self.unported(607)
    }

    /// §615 `prune_movements` — `procedure prune_movements(l:integer);`
    pub fn prune_movements(&mut self, l: i32) {
        let _ = (l,);
        self.unported(615)
    }

    /// §619 `hlist_out` — `procedure hlist_out;`
    pub fn hlist_out(&mut self) {
        self.unported(619)
    }

    /// §629 `vlist_out` — `procedure vlist_out;`
    pub fn vlist_out(&mut self) {
        self.unported(629)
    }

    /// §638 `ship_out` — `procedure ship_out(p:pointer);`
    pub fn ship_out(&mut self, p: i32) {
        let _ = (p,);
        self.unported(638)
    }
}
