//! [53a] e-TeX tracing of groups and conditionals: `\tracinggroups`,
//! `\showgroups`, `\showifs`, `\tracingnesting` (etex.web §1392–§1393,
//! §1406–§1412, §1420–§1422, §1508–§1512).
//!
//! The `Cases for show_whatever`, `Cases for print_cmd_chr` and the calls
//! from `new_save_level`, `unsave`, `pass_text`, `change_if_limit` etc.
//! live in the modules of the procedures that expand them.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1406 `show_groups=4`: `\showgroups`.
pub const SHOW_GROUPS: i32 = 4;
/// §1420 `show_ifs=6`: `\showifs`.
pub const SHOW_IFS: i32 = 6;

impl Globals {
    /// §1392 `print_group`: prints the current level of grouping and the
    /// name of `cur_group`; `e` selects "entered at line" wording.
    /// Example: `{\begingroup` -> `semi simple group (level 1)`.
    pub fn print_group(&mut self, e: bool) {
        let _ = e;
        self.unported(1392)
    }

    /// §1393 `group_trace` (stat): `{entering …}` / `{leaving …}` for
    /// `\tracinggroups>0`; `e` is true when the group ends.
    /// Example: `\tracinggroups=1 {}` -> `{entering simple group (level 1) at line 1}`.
    pub fn group_trace(&mut self, e: bool) {
        let _ = e;
        self.unported(1393)
    }

    /// §1410 `show_save_groups`: displays all currently active grouping
    /// levels (`\showgroups`, `final_cleanup`).
    /// Example: `\showgroups` inside `\hbox{` -> `### hbox group (level 1) …`.
    pub fn show_save_groups(&mut self) {
        self.unported(1410)
    }

    /// §1422 `print_if_line(#)`: ` entered on line #` unless `#=0`.
    /// Example: `print_if_line(3)` -> ` entered on line 3`.
    pub fn print_if_line(&mut self, l: i32) {
        if l != 0 {
            self.print(" entered on line ");
            self.print_int(l);
        }
    }

    /// §1509 `group_warning`: a group ends that was entered in a different
    /// file; updates `grp_stack` and warns if `\tracingnesting>0`.
    /// Example: `{` in a file, `}` after it -> `Warning: end of simple group …`.
    pub fn group_warning(&mut self) {
        self.unported(1509)
    }

    /// §1511 `if_warning`: a conditional ends that was started in a
    /// different file; updates `if_stack` and warns if `\tracingnesting>0`.
    /// Example: `\iftrue` in a file, `\fi` after it -> `Warning: end of \iftrue …`.
    pub fn if_warning(&mut self) {
        self.unported(1511)
    }

    /// §1512 `file_warning`: a file ends while groups or conditionals
    /// begun in it are incomplete.
    /// Example: file ending inside `{` -> `Warning: end of file when simple group … is incomplete`.
    pub fn file_warning(&mut self) {
        self.unported(1512)
    }
}
