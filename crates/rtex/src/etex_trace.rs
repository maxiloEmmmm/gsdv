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
    /// Example: `{\begingroup` -> `semi simple group (level 2) entered at line 1`.
    pub fn print_group(&mut self, e: bool) {
        match self.cur_group {
            BOTTOM_LEVEL => {
                self.print("bottom level");
                return;
            }
            SIMPLE_GROUP | SEMI_SIMPLE_GROUP => {
                if self.cur_group == SEMI_SIMPLE_GROUP {
                    self.print("semi ");
                }
                self.print("simple");
            }
            HBOX_GROUP | ADJUSTED_HBOX_GROUP => {
                if self.cur_group == ADJUSTED_HBOX_GROUP {
                    self.print("adjusted ");
                }
                self.print("hbox");
            }
            VBOX_GROUP => self.print("vbox"),
            VTOP_GROUP => self.print("vtop"),
            ALIGN_GROUP | NO_ALIGN_GROUP => {
                if self.cur_group == NO_ALIGN_GROUP {
                    self.print("no ");
                }
                self.print("align");
            }
            OUTPUT_GROUP => self.print("output"),
            DISC_GROUP => self.print("disc"),
            INSERT_GROUP => self.print("insert"),
            VCENTER_GROUP => self.print("vcenter"),
            MATH_GROUP | MATH_CHOICE_GROUP | MATH_SHIFT_GROUP | MATH_LEFT_GROUP => {
                self.print("math");
                if self.cur_group == MATH_CHOICE_GROUP {
                    self.print(" choice");
                } else if self.cur_group == MATH_SHIFT_GROUP {
                    self.print(" shift");
                } else if self.cur_group == MATH_LEFT_GROUP {
                    self.print(" left");
                }
            }
            _ => {} // there are no other cases
        }
        self.print(" group (level ");
        self.print_int(qo(self.cur_level));
        self.print_char(b')' as i32);
        if self.saved(-1) != 0 {
            if e {
                self.print(" entered at line ");
            } else {
                self.print(" at line ");
            }
            self.print_int(self.saved(-1));
        }
    }

    /// §1393 `group_trace` (stat): `{entering …}` / `{leaving …}` for
    /// `\tracinggroups>0`; `e` is true when the group ends.
    /// Example: `\tracinggroups=1 {}` -> `{entering simple group (level 1) at line 1}`.
    pub fn group_trace(&mut self, e: bool) {
        self.begin_diagnostic();
        self.print_char(b'{' as i32);
        if e {
            self.print("leaving ");
        } else {
            self.print("entering ");
        }
        self.print_group(e);
        self.print_char(b'}' as i32);
        self.end_diagnostic(false);
    }

    /// §1410 `show_save_groups`: displays all currently active grouping
    /// levels (`\showgroups`, `final_cleanup`), walking `save_stack` and
    /// the semantic nest together.
    /// Example: `\showgroups` inside `\hbox{` -> `### hbox group (level 1) entered at line 1 (\hbox{)`.
    pub fn show_save_groups(&mut self) {
        let mut p = self.nest_ptr; // index into nest
        self.nest[p] = self.cur_list; // put the top level into the array
        let v = self.save_ptr; // saved value of save_ptr
        let l = self.cur_level; // saved value of cur_level
        let c = self.cur_group; // saved value of cur_group
        self.save_ptr = self.cur_boundary;
        self.cur_level -= 1;
        let mut a: i32 = 1; // to keep track of alignments
        self.print_nl("");
        self.print_ln();
        loop {
            self.print_nl("### ");
            self.print_group(true);
            if self.cur_group == BOTTOM_LEVEL {
                break; // goto done
            }
            let mut m; // mode
            loop {
                m = self.nest[p].mode_field;
                if p > 0 {
                    p -= 1;
                } else {
                    m = VMODE;
                }
                if m != HMODE {
                    break;
                }
            }
            self.print(" (");
            'found: {
                'found2: {
                    let s: &'static str = 'found1: {
                        let s = match self.cur_group {
                            SIMPLE_GROUP => {
                                p += 1;
                                break 'found2;
                            }
                            HBOX_GROUP | ADJUSTED_HBOX_GROUP => "hbox",
                            VBOX_GROUP => "vbox",
                            VTOP_GROUP => "vtop",
                            ALIGN_GROUP => {
                                if a == 0 {
                                    let s = if m == -VMODE { "halign" } else { "valign" };
                                    a = 1;
                                    break 'found1 s;
                                }
                                if a == 1 {
                                    self.print("align entry");
                                } else {
                                    self.print_esc("cr");
                                }
                                if p >= a {
                                    p -= a;
                                }
                                a = 0;
                                break 'found;
                            }
                            NO_ALIGN_GROUP => {
                                p += 1;
                                a = -1;
                                self.print_esc("noalign");
                                break 'found2;
                            }
                            OUTPUT_GROUP => {
                                self.print_esc("output");
                                break 'found;
                            }
                            MATH_GROUP => break 'found2,
                            DISC_GROUP | MATH_CHOICE_GROUP => {
                                if self.cur_group == DISC_GROUP {
                                    self.print_esc("discretionary");
                                } else {
                                    self.print_esc("mathchoice");
                                }
                                for i in 1..=3 {
                                    if i <= self.saved(-2) {
                                        self.print("{}");
                                    }
                                }
                                break 'found2;
                            }
                            INSERT_GROUP => {
                                if self.saved(-2) == 255 {
                                    self.print_esc("vadjust");
                                } else {
                                    self.print_esc("insert");
                                    self.print_int(self.saved(-2));
                                }
                                break 'found2;
                            }
                            VCENTER_GROUP => break 'found1 "vcenter",
                            SEMI_SIMPLE_GROUP => {
                                p += 1;
                                self.print_esc("begingroup");
                                break 'found;
                            }
                            MATH_SHIFT_GROUP => {
                                if m == MMODE {
                                    self.print_char(b'$' as i32);
                                } else if self.nest[p].mode_field == MMODE {
                                    self.print_cmd_chr(EQ_NO, self.saved(-2));
                                    break 'found;
                                }
                                self.print_char(b'$' as i32);
                                break 'found;
                            }
                            MATH_LEFT_GROUP => {
                                if self.type_(self.nest[p + 1].etex_aux_field) == LEFT_NOAD {
                                    self.print_esc("left");
                                } else {
                                    self.print_esc("middle");
                                }
                                break 'found;
                            }
                            _ => unreachable!("§1410: there are no other cases"),
                        };
                        self.show_box_context(p);
                        s
                    };
                    // found1:
                    self.print_esc(s);
                    // §1412 Show the box packaging info
                    if self.saved(-2) != 0 {
                        self.print_char(b' ' as i32);
                        if self.saved(-3) == EXACTLY {
                            self.print("to");
                        } else {
                            self.print("spread");
                        }
                        self.print_scaled(self.saved(-2));
                        self.print("pt");
                    }
                }
                // found2:
                self.print_char(b'{' as i32);
            }
            // found:
            self.print_char(b')' as i32);
            self.cur_level -= 1;
            self.cur_group = self.save_level(self.save_ptr);
            self.save_ptr = self.save_index(self.save_ptr);
        }
        // done:
        self.save_ptr = v;
        self.cur_level = l;
        self.cur_group = c;
    }

    /// §1411 `Show the box context` of `show_save_groups`: the context
    /// `saved(-4)` of the box being built, in the mode `nest[p]`.
    /// Example: `\setbox3=\hbox{` -> `\setbox3=`; `\moveleft2pt\hbox{` -> `\moveleft 2.0pt`.
    fn show_box_context(&mut self, p: i32) {
        let mut i = self.saved(-4);
        if i != 0 {
            if i < BOX_FLAG {
                let j = if self.nest[p].mode_field.abs() == VMODE {
                    HMOVE
                } else {
                    VMOVE
                };
                if i > 0 {
                    self.print_cmd_chr(j, 0);
                } else {
                    self.print_cmd_chr(j, 1);
                }
                self.print_scaled(i.abs());
                self.print("pt");
            } else if i < SHIP_OUT_FLAG {
                if i >= GLOBAL_BOX_FLAG {
                    self.print_esc("global");
                    i -= GLOBAL_BOX_FLAG - BOX_FLAG;
                }
                self.print_esc("setbox");
                self.print_int(i - BOX_FLAG);
                self.print_char(b'=' as i32);
            } else {
                self.print_cmd_chr(LEADER_SHIP, i - (LEADER_FLAG - A_LEADERS));
            }
        }
    }

    /// §1422 `print_if_line(#)`: ` entered on line #` unless `#=0`.
    /// Example: `print_if_line(3)` -> ` entered on line 3`.
    pub fn print_if_line(&mut self, l: i32) {
        if l != 0 {
            self.print(" entered on line ");
            self.print_int(l);
        }
    }

    /// §1510 `Set variable w to indicate if this case should be
    /// reported`: when `\tracingnesting>0`, moves `base_ptr` down to the
    /// input file of level `i` and tells whether it is a real or pseudo
    /// file (`name>17`).
    /// Example: level `i` read by `\input` -> `true`; the terminal -> `false`.
    fn nesting_case_reported(&mut self, i: i32) -> bool {
        if self.tracing_nesting() > 0 {
            while self.input_stack[self.base_ptr].state_field == TOKEN_LIST
                || self.input_stack[self.base_ptr].index_field > i
            {
                self.base_ptr -= 1;
            }
            if self.input_stack[self.base_ptr].name_field > 17 {
                return true;
            }
        }
        false
    }

    /// §1509 `group_warning`: a group ends that was entered in a different
    /// file; updates `grp_stack` and warns if `\tracingnesting>0`.
    /// Example: `{` in a file, `}` after it ->
    /// `Warning: end of simple group (level 1) entered at line 1 of a different file`.
    pub fn group_warning(&mut self) {
        self.base_ptr = self.input_ptr;
        self.input_stack[self.base_ptr] = self.cur_input; // store current state
        let mut i = self.in_open; // index into grp_stack
        let mut w = false; // do we need a warning?
        while self.grp_stack[i] == self.cur_boundary && i > 0 {
            if self.nesting_case_reported(i) {
                w = true;
            }
            self.grp_stack[i] = self.save_index(self.save_ptr);
            i -= 1;
        }
        if w {
            self.print_nl("Warning: end of ");
            self.print_group(true);
            self.print(" of a different file");
            self.print_ln();
            if self.tracing_nesting() > 1 {
                self.show_context();
            }
            if self.history == SPOTLESS {
                self.history = WARNING_ISSUED;
            }
        }
    }

    /// §1511 `if_warning`: a conditional ends that was started in a
    /// different file; updates `if_stack` and warns if `\tracingnesting>0`.
    /// Example: `\iftrue` in a file, `\fi` after it ->
    /// `Warning: end of \iftrue entered on line 1 of a different file`.
    pub fn if_warning(&mut self) {
        self.base_ptr = self.input_ptr;
        self.input_stack[self.base_ptr] = self.cur_input; // store current state
        let mut i = self.in_open; // index into if_stack
        let mut w = false; // do we need a warning?
        while self.if_stack[i] == self.cond_ptr {
            if self.nesting_case_reported(i) {
                w = true;
            }
            self.if_stack[i] = self.link(self.cond_ptr);
            i -= 1;
        }
        if w {
            self.print_nl("Warning: end of ");
            self.print_cmd_chr(IF_TEST, self.cur_if);
            self.print_if_line(self.if_line);
            self.print(" of a different file");
            self.print_ln();
            if self.tracing_nesting() > 1 {
                self.show_context();
            }
            if self.history == SPOTLESS {
                self.history = WARNING_ISSUED;
            }
        }
    }

    /// §1512 `file_warning`: a file ends while groups or conditionals
    /// begun in it are incomplete.
    /// Example: file ending inside `{` ->
    /// `Warning: end of file when simple group (level 1) entered at line 1 is incomplete`.
    pub fn file_warning(&mut self) {
        let p = self.save_ptr; // saved value of save_ptr
        let l = self.cur_level; // saved value of cur_level
        let c = self.cur_group; // saved value of cur_group
        self.save_ptr = self.cur_boundary;
        while self.grp_stack[self.in_open] != self.save_ptr {
            self.cur_level -= 1;
            self.print_nl("Warning: end of file when ");
            self.print_group(true);
            self.print(" is incomplete");
            self.cur_group = self.save_level(self.save_ptr);
            self.save_ptr = self.save_index(self.save_ptr);
        }
        self.save_ptr = p;
        self.cur_level = l;
        self.cur_group = c; // restore old values
        let p = self.cond_ptr; // saved value of cond_ptr
        let l = self.if_limit; // saved value of if_limit
        let c = self.cur_if; // saved value of cur_if
        let i = self.if_line; // saved value of if_line
        while self.if_stack[self.in_open] != self.cond_ptr {
            self.print_nl("Warning: end of file when ");
            self.print_cmd_chr(IF_TEST, self.cur_if);
            if self.if_limit == FI_CODE {
                self.print_esc("else");
            }
            self.print_if_line(self.if_line);
            self.print(" is incomplete");
            self.if_line = self.if_line_field(self.cond_ptr);
            self.cur_if = self.subtype(self.cond_ptr);
            self.if_limit = self.type_(self.cond_ptr);
            self.cond_ptr = self.link(self.cond_ptr);
        }
        self.cond_ptr = p;
        self.if_limit = l;
        self.cur_if = c;
        self.if_line = i; // restore old values
        self.print_ln();
        if self.tracing_nesting() > 1 {
            self.show_context();
        }
        if self.history == SPOTLESS {
            self.history = WARNING_ISSUED;
        }
    }
}
