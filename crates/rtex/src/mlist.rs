//! [36] Typesetting math formulas (tex.web §719–§767).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §720 `clean_box` — `function clean_box(p:pointer;s:small_number):pointer;`
    pub fn clean_box(&mut self, p: i32, s: i32) -> i32 {
        let _ = (p, s);
        self.unported(720)
    }

    /// §722 `fetch` — `procedure fetch(a:pointer);`
    pub fn fetch(&mut self, a: i32) {
        let _ = (a,);
        self.unported(722)
    }

    /// §726 `mlist_to_hlist` — `procedure mlist_to_hlist;`
    pub fn mlist_to_hlist(&mut self) {
        self.unported(726)
    }

    /// §734 `make_over` — `procedure make_over(q:pointer);`
    pub fn make_over(&mut self, q: i32) {
        let _ = (q,);
        self.unported(734)
    }

    /// §735 `make_under` — `procedure make_under(q:pointer);`
    pub fn make_under(&mut self, q: i32) {
        let _ = (q,);
        self.unported(735)
    }

    /// §736 `make_vcenter` — `procedure make_vcenter(q:pointer);`
    pub fn make_vcenter(&mut self, q: i32) {
        let _ = (q,);
        self.unported(736)
    }

    /// §737 `make_radical` — `procedure make_radical(q:pointer);`
    pub fn make_radical(&mut self, q: i32) {
        let _ = (q,);
        self.unported(737)
    }

    /// §738 `make_math_accent` — `procedure make_math_accent(q:pointer);`
    pub fn make_math_accent(&mut self, q: i32) {
        let _ = (q,);
        self.unported(738)
    }

    /// §743 `make_fraction` — `procedure make_fraction(q:pointer);`
    pub fn make_fraction(&mut self, q: i32) {
        let _ = (q,);
        self.unported(743)
    }

    /// §749 `make_op` — `function make_op(q:pointer):scaled;`
    pub fn make_op(&mut self, q: i32) -> i32 {
        let _ = (q,);
        self.unported(749)
    }

    /// §752 `make_ord` — `procedure make_ord(q:pointer);`
    pub fn make_ord(&mut self, q: i32) {
        let _ = (q,);
        self.unported(752)
    }

    /// §756 `make_scripts` — `procedure make_scripts(q:pointer;delta:scaled);`
    pub fn make_scripts(&mut self, q: i32, delta: i32) {
        let _ = (q, delta);
        self.unported(756)
    }

    /// §762 `make_left_right` — `function make_left_right(q:pointer;style:small_number; max_d,max_h:scaled):small_number;`
    pub fn make_left_right(&mut self, q: i32, style: i32, max_d: i32, max_h: i32) -> i32 {
        let _ = (q, style, max_d, max_h);
        self.unported(762)
    }
}
