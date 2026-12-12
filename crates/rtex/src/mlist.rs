//! [36] Typesetting math formulas (tex.web §719–§767).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// §764 `math_spacing`: the 8×8 inter-element spacing table, preloaded as
/// one pool string; `magic_offset` (§765) indexes into it.
/// Example: digit for Ord followed by Op is `'1'`.
pub const MATH_SPACING: &str = "0234000122*4000133**3**344*0400400*000000234000111*1111112341011";

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[MATH_SPACING];

/// Where the first pass of `mlist_to_hlist` (§727) continues after a
/// node or noad has been processed: the WEB labels of §728.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FirstPassExit {
    /// `check_dimensions`: `new_hlist(q)` is set; update `max_h`, `max_d`.
    CheckDimensions,
    /// `done_with_noad`: a noad has been fully processed.
    DoneWithNoad,
    /// `done_with_node`: a node has been fully processed.
    DoneWithNode,
}

impl Globals {
    crate::mem_field!(
        /// §725 `new_hlist(#)==mem[nucleus(#)].int`: the translation of an mlist.
        new_hlist, set_new_hlist, int, set_int, 1
    );

    /// §720 `clean_box` — `function clean_box(p:pointer;s:small_number):pointer;`
    /// Puts noad field `p` into a box with zero `shift_amount`, in style `s`.
    /// Example: `clean_box(supscr(q), sup_style(cur_style)) -> box`.
    pub fn clean_box(&mut self, p: i32, s: i32) -> i32 {
        let mut q: i32; // beginning of a list to be boxed
        let save_style: i32; // `cur_style` to be restored
        let x: i32; // box to be returned
        let r: i32; // temporary pointer
        'found: {
            match self.math_type(p) {
                MATH_CHAR => {
                    self.cur_mlist = self.new_noad();
                    self.mem[nucleus(self.cur_mlist)] = self.mem[p];
                }
                SUB_BOX => {
                    q = self.info(p);
                    break 'found;
                }
                SUB_MLIST => self.cur_mlist = self.info(p),
                _ => {
                    q = self.new_null_box();
                    break 'found;
                }
            }
            save_style = self.cur_style;
            self.cur_style = s;
            self.mlist_penalties = false;
            self.mlist_to_hlist();
            q = self.link(TEMP_HEAD); // recursive call
            self.cur_style = save_style; // restore the style
            self.set_cur_size_and_mu();
        }
        // found:
        if self.is_char_node(q) || q == NULL {
            x = self.hpack(q, 0, ADDITIONAL);
        } else if self.link(q) == NULL && self.type_(q) <= VLIST_NODE && self.shift_amount(q) == 0 {
            x = q; // it's already clean
        } else {
            x = self.hpack(q, 0, ADDITIONAL);
        }
        // §721 Simplify a trivial box
        q = self.list_ptr(x);
        if self.is_char_node(q) {
            r = self.link(q);
            if r != NULL
                && self.link(r) == NULL
                && !self.is_char_node(r)
                && self.type_(r) == KERN_NODE
            {
                // unneeded italic correction
                self.free_node(r, SMALL_NODE_SIZE);
                self.set_link(q, NULL);
            }
        }
        x
    }

    /// §722 `fetch` — `procedure fetch(a:pointer);`
    /// Unpacks the `math_char` field `a` into `cur_f`, `cur_c`, `cur_i`,
    /// complaining about undefined families and missing characters.
    /// Example: `\fam1 x` at text size -> `cur_f=\textfont1`, `cur_c="x"`.
    pub fn fetch(&mut self, a: i32) {
        self.cur_c = self.character(a);
        self.cur_f = self.fam_fnt(self.fam(a) + self.cur_size);
        if self.cur_f == NULL_FONT {
            // §723 Complain about an undefined family and set cur_i null
            self.print_err("");
            self.print_size(self.cur_size);
            self.print_char(b' ' as i32);
            self.print_int(self.fam(a));
            self.print(" is undefined (character ");
            self.print(qo(self.cur_c)); // §68 `print_ASCII == print`
            self.print_char(b')' as i32);
            self.help(&[
                "Somewhere in the math formula just ended, you used the",
                "stated character from an undefined font family. For example,",
                "plain TeX doesn't allow \\it or \\sl in subscripts. Proceed,",
                "and I'll try to forget that I needed that character.",
            ]);
            self.error();
            self.cur_i = self.null_character;
            self.set_math_type(a, EMPTY);
        } else {
            if qo(self.cur_c) >= self.font_bc[self.cur_f]
                && qo(self.cur_c) <= self.font_ec[self.cur_f]
            {
                self.cur_i = self.char_info(self.cur_f, self.cur_c);
            } else {
                self.cur_i = self.null_character;
            }
            if !char_exists(self.cur_i) {
                self.char_warning(self.cur_f, qo(self.cur_c));
                self.set_math_type(a, EMPTY);
                self.cur_i = self.null_character;
            }
        }
    }

    /// §726 `mlist_to_hlist` — `procedure mlist_to_hlist;`
    /// Converts `cur_mlist` in `cur_style` to an hlist at `link(temp_head)`,
    /// inserting penalties if `mlist_penalties`.
    /// Example: `$a+b$` -> char, medium glue, `+`, penalty, glue, char.
    pub fn mlist_to_hlist(&mut self) {
        let mlist: i32; // beginning of the given list
        let penalties: bool; // should penalty nodes be inserted?
        let style: i32; // the given style
        let mut save_style: i32; // holds `cur_style` during recursion
        let mut q: i32; // runs through the mlist
        let mut r: i32; // the most recent noad preceding q
        let mut r_type: i32; // the type of noad r, or op_noad if r=null
        let mut t: i32; // the effective type of noad q during the second pass
        let mut p: i32 = NULL; // temporary register for list construction
        let mut x: i32; // temporary register for list construction
        let mut y: i32; // temporary register for list construction
        let mut z: i32; // temporary register for list construction
        let mut pen: i32; // a penalty to be inserted
        let mut s: i32; // the size of a noad to be deleted
        let mut max_h: i32; // maximum height of the list translated so far
        let mut max_d: i32; // maximum depth of the list translated so far
        let mut delta: i32; // offset between subscript and superscript
        mlist = self.cur_mlist;
        penalties = self.mlist_penalties;
        style = self.cur_style; // tuck global parameters away as local variables
        q = mlist;
        r = NULL;
        r_type = OP_NOAD;
        max_h = 0;
        max_d = 0;
        self.set_cur_size_and_mu();
        while q != NULL {
            // §727 Process node-or-noad q as much as possible in preparation
            // for the second pass of mlist_to_hlist, then move to the next
            // item in the mlist
            let exit = 'first: {
                // §728 Do first-pass processing based on type(q)
                'reswitch: loop {
                    delta = 0;
                    match self.type_(q) {
                        BIN_NOAD => match r_type {
                            BIN_NOAD | OP_NOAD | REL_NOAD | OPEN_NOAD | PUNCT_NOAD | LEFT_NOAD => {
                                self.set_type(q, ORD_NOAD);
                                continue 'reswitch;
                            }
                            _ => {}
                        },
                        REL_NOAD | CLOSE_NOAD | PUNCT_NOAD | RIGHT_NOAD => {
                            // §729 Convert a final bin_noad to an ord_noad
                            if r_type == BIN_NOAD {
                                self.set_type(r, ORD_NOAD);
                            }
                            if self.type_(q) == RIGHT_NOAD {
                                break 'first FirstPassExit::DoneWithNoad;
                            }
                        }
                        // §733 Cases for noads that can follow a bin_noad
                        LEFT_NOAD => break 'first FirstPassExit::DoneWithNoad,
                        FRACTION_NOAD => {
                            self.make_fraction(q);
                            break 'first FirstPassExit::CheckDimensions;
                        }
                        OP_NOAD => {
                            delta = self.make_op(q);
                            if self.subtype(q) == LIMITS {
                                break 'first FirstPassExit::CheckDimensions;
                            }
                        }
                        ORD_NOAD => self.make_ord(q),
                        OPEN_NOAD | INNER_NOAD => {}
                        RADICAL_NOAD => self.make_radical(q),
                        OVER_NOAD => self.make_over(q),
                        UNDER_NOAD => self.make_under(q),
                        ACCENT_NOAD => self.make_math_accent(q),
                        VCENTER_NOAD => self.make_vcenter(q),
                        // §730 Cases for nodes that can appear in an mlist,
                        // after which we goto done_with_node
                        STYLE_NODE => {
                            self.cur_style = self.subtype(q);
                            self.set_cur_size_and_mu();
                            break 'first FirstPassExit::DoneWithNode;
                        }
                        CHOICE_NODE => {
                            // §731 Change this node to a style node followed
                            // by the correct choice, then goto done_with_node
                            match self.cur_style / 2 {
                                0 => {
                                    p = self.display_mlist(q);
                                    self.set_display_mlist(q, NULL);
                                }
                                1 => {
                                    p = self.text_mlist(q);
                                    self.set_text_mlist(q, NULL);
                                }
                                2 => {
                                    p = self.script_mlist(q);
                                    self.set_script_mlist(q, NULL);
                                }
                                3 => {
                                    p = self.script_script_mlist(q);
                                    self.set_script_script_mlist(q, NULL);
                                }
                                _ => {} // there are no other cases
                            }
                            self.flush_node_list(self.display_mlist(q));
                            self.flush_node_list(self.text_mlist(q));
                            self.flush_node_list(self.script_mlist(q));
                            self.flush_node_list(self.script_script_mlist(q));
                            self.set_type(q, STYLE_NODE);
                            self.set_subtype(q, self.cur_style);
                            self.set_width(q, 0);
                            self.set_depth(q, 0);
                            if p != NULL {
                                z = self.link(q);
                                self.set_link(q, p);
                                while self.link(p) != NULL {
                                    p = self.link(p);
                                }
                                self.set_link(p, z);
                            }
                            break 'first FirstPassExit::DoneWithNode;
                        }
                        INS_NODE | MARK_NODE | ADJUST_NODE | WHATSIT_NODE | PENALTY_NODE
                        | DISC_NODE => break 'first FirstPassExit::DoneWithNode,
                        RULE_NODE => {
                            if self.height(q) > max_h {
                                max_h = self.height(q);
                            }
                            if self.depth(q) > max_d {
                                max_d = self.depth(q);
                            }
                            break 'first FirstPassExit::DoneWithNode;
                        }
                        GLUE_NODE => {
                            // §732 Convert math glue to ordinary glue
                            if self.subtype(q) == MU_GLUE {
                                x = self.glue_ptr(q);
                                y = self.math_glue(x, self.cur_mu);
                                self.delete_glue_ref(x);
                                self.set_glue_ptr(q, y);
                                self.set_subtype(q, NORMAL);
                            } else if self.cur_size != TEXT_SIZE
                                && self.subtype(q) == COND_MATH_GLUE
                            {
                                p = self.link(q);
                                if p != NULL
                                    && (self.type_(p) == GLUE_NODE || self.type_(p) == KERN_NODE)
                                {
                                    self.set_link(q, self.link(p));
                                    self.set_link(p, NULL);
                                    self.flush_node_list(p);
                                }
                            }
                            break 'first FirstPassExit::DoneWithNode;
                        }
                        KERN_NODE => {
                            self.math_kern(q, self.cur_mu);
                            break 'first FirstPassExit::DoneWithNode;
                        }
                        _ => self.confusion("mlist1"),
                    }
                    break;
                }
                // §754 Convert nucleus(q) to an hlist and attach the sub/superscripts
                match self.math_type(nucleus(q)) {
                    MATH_CHAR | MATH_TEXT_CHAR => {
                        // §755 Create a character node p for nucleus(q),
                        // possibly followed by a kern node for the italic
                        // correction, and set delta to the italic correction
                        // if a subscript is present
                        self.fetch(nucleus(q));
                        if char_exists(self.cur_i) {
                            delta = self.char_italic(self.cur_f, self.cur_i);
                            p = self.new_character(self.cur_f, qo(self.cur_c));
                            if self.math_type(nucleus(q)) == MATH_TEXT_CHAR
                                && self.space(self.cur_f) != 0
                            {
                                delta = 0; // no italic correction in mid-word of text font
                            }
                            if self.math_type(subscr(q)) == EMPTY && delta != 0 {
                                let k = self.new_kern(delta);
                                self.set_link(p, k);
                                delta = 0;
                            }
                        } else {
                            p = NULL;
                        }
                    }
                    EMPTY => p = NULL,
                    SUB_BOX => p = self.info(nucleus(q)),
                    SUB_MLIST => {
                        self.cur_mlist = self.info(nucleus(q));
                        save_style = self.cur_style;
                        self.mlist_penalties = false;
                        self.mlist_to_hlist(); // recursive call
                        self.cur_style = save_style;
                        self.set_cur_size_and_mu();
                        p = self.hpack(self.link(TEMP_HEAD), 0, ADDITIONAL);
                    }
                    _ => self.confusion("mlist2"),
                }
                self.set_new_hlist(q, p);
                if self.math_type(subscr(q)) == EMPTY && self.math_type(supscr(q)) == EMPTY {
                    break 'first FirstPassExit::CheckDimensions;
                }
                self.make_scripts(q, delta);
                FirstPassExit::CheckDimensions
            };
            if exit == FirstPassExit::CheckDimensions {
                z = self.hpack(self.new_hlist(q), 0, ADDITIONAL);
                if self.height(z) > max_h {
                    max_h = self.height(z);
                }
                if self.depth(z) > max_d {
                    max_d = self.depth(z);
                }
                self.free_node(z, BOX_NODE_SIZE);
            }
            if exit != FirstPassExit::DoneWithNode {
                // done_with_noad:
                r = q;
                r_type = self.type_(r);
                if r_type == RIGHT_NOAD {
                    // etex.ch: a `\middle` noad acts like `\left` for what follows
                    r_type = LEFT_NOAD;
                    self.cur_style = style;
                    self.set_cur_size_and_mu(); // §703
                }
            }
            // done_with_node:
            q = self.link(q);
        }
        // §729 Convert a final bin_noad to an ord_noad
        if r_type == BIN_NOAD {
            self.set_type(r, ORD_NOAD);
        }
        // §760 Make a second pass over the mlist, removing all noads and
        // inserting the proper spacing and penalties
        p = TEMP_HEAD;
        self.set_link(p, NULL);
        q = mlist;
        r_type = 0;
        self.cur_style = style;
        self.set_cur_size_and_mu();
        'done: while q != NULL {
            'delete_q: {
                // §761 If node q is a style node, change the style and goto
                // delete_q; otherwise if it is not a noad, put it into the
                // hlist, advance q, and goto done; otherwise set s to the
                // size of noad q, set t to the associated type
                // (ord_noad..inner_noad), and set pen to the associated penalty
                t = ORD_NOAD;
                s = NOAD_SIZE;
                pen = INF_PENALTY;
                match self.type_(q) {
                    OP_NOAD | OPEN_NOAD | CLOSE_NOAD | PUNCT_NOAD | INNER_NOAD => t = self.type_(q),
                    BIN_NOAD => {
                        t = BIN_NOAD;
                        pen = self.bin_op_penalty();
                    }
                    REL_NOAD => {
                        t = REL_NOAD;
                        pen = self.rel_penalty();
                    }
                    ORD_NOAD | VCENTER_NOAD | OVER_NOAD | UNDER_NOAD => {}
                    RADICAL_NOAD => s = RADICAL_NOAD_SIZE,
                    ACCENT_NOAD => s = ACCENT_NOAD_SIZE,
                    FRACTION_NOAD => s = FRACTION_NOAD_SIZE,
                    LEFT_NOAD | RIGHT_NOAD => t = self.make_left_right(q, style, max_d, max_h),
                    STYLE_NODE => {
                        // §763 Change the current style and goto delete_q
                        self.cur_style = self.subtype(q);
                        s = STYLE_NODE_SIZE;
                        self.set_cur_size_and_mu();
                        break 'delete_q;
                    }
                    WHATSIT_NODE | PENALTY_NODE | RULE_NODE | DISC_NODE | ADJUST_NODE
                    | INS_NODE | MARK_NODE | GLUE_NODE | KERN_NODE => {
                        self.set_link(p, q);
                        p = q;
                        q = self.link(q);
                        self.set_link(p, NULL);
                        continue 'done; // goto done
                    }
                    _ => self.confusion("mlist3"),
                }
                // §766 Append inter-element spacing based on r_type and t
                if r_type > 0 {
                    // not the first noad
                    match self.str_pool[r_type * 8 + t + self.magic_offset] {
                        b'0' => x = 0,
                        b'1' => {
                            if self.cur_style < SCRIPT_STYLE {
                                x = THIN_MU_SKIP_CODE
                            } else {
                                x = 0
                            }
                        }
                        b'2' => x = THIN_MU_SKIP_CODE,
                        b'3' => {
                            if self.cur_style < SCRIPT_STYLE {
                                x = MED_MU_SKIP_CODE
                            } else {
                                x = 0
                            }
                        }
                        b'4' => {
                            if self.cur_style < SCRIPT_STYLE {
                                x = THICK_MU_SKIP_CODE
                            } else {
                                x = 0
                            }
                        }
                        _ => self.confusion("mlist4"),
                    }
                    if x != 0 {
                        y = self.math_glue(self.glue_par(x), self.cur_mu);
                        z = self.new_glue(y);
                        self.set_glue_ref_count(y, NULL);
                        self.set_link(p, z);
                        p = z;
                        self.set_subtype(z, x + 1); // store a symbolic subtype
                    }
                }
                // §767 Append any new_hlist entries for q, and any
                // appropriate penalties
                if self.new_hlist(q) != NULL {
                    self.set_link(p, self.new_hlist(q));
                    loop {
                        p = self.link(p);
                        if self.link(p) == NULL {
                            break;
                        }
                    }
                }
                if penalties && self.link(q) != NULL && pen < INF_PENALTY {
                    r_type = self.type_(self.link(q));
                    if r_type != PENALTY_NODE && r_type != REL_NOAD {
                        z = self.new_penalty(pen);
                        self.set_link(p, z);
                        p = z;
                    }
                }
                if self.type_(q) == RIGHT_NOAD {
                    t = OPEN_NOAD; // etex.ch
                }
                r_type = t;
            }
            // delete_q:
            r = q;
            q = self.link(q);
            self.free_node(r, s);
            // done:
        }
    }

    /// §734 `make_over` — `procedure make_over(q:pointer);`
    /// Overlines the nucleus of noad `q`.
    /// Example: `\overline{x}` -> `sub_box` nucleus with a bar on top.
    pub fn make_over(&mut self, q: i32) {
        let b = self.clean_box(nucleus(q), cramped_style(self.cur_style));
        let t = self.default_rule_thickness();
        let v = self.overbar(b, 3 * t, t);
        self.set_info(nucleus(q), v);
        self.set_math_type(nucleus(q), SUB_BOX);
    }

    /// §735 `make_under` — `procedure make_under(q:pointer);`
    /// Underlines the nucleus of noad `q`.
    /// Example: `\underline{x}` -> `sub_box` nucleus with a bar below.
    pub fn make_under(&mut self, q: i32) {
        let p: i32; // temporary register for box construction
        let x: i32; // temporary register for box construction
        let y: i32; // temporary register for box construction
        let delta: i32; // overall height plus depth
        x = self.clean_box(nucleus(q), self.cur_style);
        p = self.new_kern(3 * self.default_rule_thickness());
        self.set_link(x, p);
        let r = self.fraction_rule(self.default_rule_thickness());
        self.set_link(p, r);
        y = self.vpack(x, 0, ADDITIONAL); // vpack(x,natural)
        delta = self.height(y) + self.depth(y) + self.default_rule_thickness();
        self.set_height(y, self.height(x));
        self.set_depth(y, delta - self.height(y));
        self.set_info(nucleus(q), y);
        self.set_math_type(nucleus(q), SUB_BOX);
    }

    /// §736 `make_vcenter` — `procedure make_vcenter(q:pointer);`
    /// Centers the vlist nucleus of a `vcenter_noad` on the axis.
    /// Example: `\vcenter{...}` -> height and depth balanced about the axis.
    pub fn make_vcenter(&mut self, q: i32) {
        let v: i32; // the box that should be centered vertically
        let delta: i32; // its height plus depth
        v = self.info(nucleus(q));
        if self.type_(v) != VLIST_NODE {
            self.confusion("vcenter");
        }
        delta = self.height(v) + self.depth(v);
        let h = self.axis_height(self.cur_size) + self.half(delta);
        self.set_height(v, h);
        self.set_depth(v, delta - self.height(v));
    }

    /// §737 `make_radical` — `procedure make_radical(q:pointer);`
    /// Builds a square root sign with a rule above the nucleus of `q`.
    /// Example: `\sqrt{x}` -> hbox of radical sign and overbarred `x`.
    pub fn make_radical(&mut self, q: i32) {
        let x: i32; // temporary register for box construction
        let y: i32; // temporary register for box construction
        let delta: i32; // dimension involved in the calculation
        let mut clr: i32; // dimension involved in the calculation
        x = self.clean_box(nucleus(q), cramped_style(self.cur_style));
        if self.cur_style < TEXT_STYLE {
            // display style
            clr = self.default_rule_thickness() + (self.math_x_height(self.cur_size).abs() / 4);
        } else {
            clr = self.default_rule_thickness();
            clr += clr.abs() / 4;
        }
        y = self.var_delimiter(
            left_delimiter(q),
            self.cur_size,
            self.height(x) + self.depth(x) + clr + self.default_rule_thickness(),
        );
        delta = self.depth(y) - (self.height(x) + self.depth(x) + clr);
        if delta > 0 {
            clr += self.half(delta); // increase the actual clearance
        }
        self.set_shift_amount(y, -(self.height(x) + clr));
        let o = self.overbar(x, clr, self.height(y));
        self.set_link(y, o);
        let h = self.hpack(y, 0, ADDITIONAL);
        self.set_info(nucleus(q), h);
        self.set_math_type(nucleus(q), SUB_BOX);
    }

    /// §738 `make_math_accent` — `procedure make_math_accent(q:pointer);`
    /// Places the accent of `accent_noad` `q` over its nucleus.
    /// Example: `\hat x` -> vbox with the hat skewed over `x`.
    pub fn make_math_accent(&mut self, q: i32) {
        let mut p: i32; // temporary register for box construction
        let mut x: i32; // temporary register for box construction
        let mut y: i32; // temporary register for box construction
        let mut a: i32; // address of lig/kern instruction
        let mut c: i32; // accent character
        let f: i32; // its font
        let mut i: FourQuarters; // its char_info
        let mut s: i32; // amount to skew the accent to the right
        let mut h: i32; // height of character being accented
        let mut delta: i32; // space to remove between accent and accentee
        let w: i32; // width of the accentee, not including sub/superscripts
        self.fetch(accent_chr(q));
        if char_exists(self.cur_i) {
            i = self.cur_i;
            c = self.cur_c;
            f = self.cur_f;
            // §741 Compute the amount of skew
            s = 0;
            'done1: {
                if self.math_type(nucleus(q)) == MATH_CHAR {
                    self.fetch(nucleus(q));
                    if char_tag(self.cur_i) == LIG_TAG {
                        a = self.lig_kern_start(self.cur_f, self.cur_i);
                        self.cur_i = self.font_info[a];
                        if skip_byte(self.cur_i) > STOP_FLAG {
                            a = self.lig_kern_restart(self.cur_f, self.cur_i);
                            self.cur_i = self.font_info[a];
                        }
                        loop {
                            if qo(next_char(self.cur_i)) == self.skew_char[self.cur_f] {
                                if op_byte(self.cur_i) >= KERN_FLAG
                                    && skip_byte(self.cur_i) <= STOP_FLAG
                                {
                                    s = self.char_kern(self.cur_f, self.cur_i);
                                }
                                break 'done1;
                            }
                            if skip_byte(self.cur_i) >= STOP_FLAG {
                                break 'done1;
                            }
                            a = a + qo(skip_byte(self.cur_i)) + 1;
                            self.cur_i = self.font_info[a];
                        }
                    }
                }
            }
            // done1:
            x = self.clean_box(nucleus(q), cramped_style(self.cur_style));
            w = self.width(x);
            h = self.height(x);
            // §740 Switch to a larger accent if available and appropriate
            loop {
                if char_tag(i) != LIST_TAG {
                    break;
                }
                y = rem_byte(i);
                i = self.char_info(f, y);
                if !char_exists(i) {
                    break;
                }
                if self.char_width(f, i) > w {
                    break;
                }
                c = y;
            }
            // done:
            if h < self.x_height(f) {
                delta = h;
            } else {
                delta = self.x_height(f);
            }
            if (self.math_type(supscr(q)) != EMPTY || self.math_type(subscr(q)) != EMPTY)
                && self.math_type(nucleus(q)) == MATH_CHAR
            {
                // §742 Swap the subscript and superscript into box x
                self.flush_node_list(x);
                x = self.new_noad();
                self.mem[nucleus(x)] = self.mem[nucleus(q)];
                self.mem[supscr(x)] = self.mem[supscr(q)];
                self.mem[subscr(x)] = self.mem[subscr(q)];
                self.mem[supscr(q)] = self.empty_field;
                self.mem[subscr(q)] = self.empty_field;
                self.set_math_type(nucleus(q), SUB_MLIST);
                self.set_info(nucleus(q), x);
                x = self.clean_box(nucleus(q), self.cur_style);
                delta = delta + self.height(x) - h;
                h = self.height(x);
            }
            y = self.char_box(f, c);
            let sh = s + self.half(w - self.width(y));
            self.set_shift_amount(y, sh);
            self.set_width(y, 0);
            p = self.new_kern(-delta);
            self.set_link(p, x);
            self.set_link(y, p);
            y = self.vpack(y, 0, ADDITIONAL); // vpack(y,natural)
            self.set_width(y, self.width(x));
            if self.height(y) < h {
                // §739 Make the height of box y equal to h
                p = self.new_kern(h - self.height(y));
                self.set_link(p, self.list_ptr(y));
                self.set_list_ptr(y, p);
                self.set_height(y, h);
            }
            self.set_info(nucleus(q), y);
            self.set_math_type(nucleus(q), SUB_BOX);
        }
    }

    /// §743 `make_fraction` — `procedure make_fraction(q:pointer);`
    /// Builds the generalized fraction `q` and sets `new_hlist(q)`.
    /// Example: `a\over b` -> hbox of delimiters around a vbox `a`/rule/`b`.
    pub fn make_fraction(&mut self, q: i32) {
        let mut p: i32; // temporary register for box construction
        let v: i32; // temporary register for box construction
        let mut x: i32; // temporary register for box construction
        let y: i32; // temporary register for box construction
        let mut z: i32; // temporary register for box construction
        let mut delta: i32; // dimension for box calculations
        let delta1: i32; // dimension for box calculations
        let delta2: i32; // dimension for box calculations
        let mut shift_up: i32; // dimension for box calculations
        let mut shift_down: i32; // dimension for box calculations
        let clr: i32; // dimension for box calculations
        if self.thickness(q) == DEFAULT_CODE {
            self.set_thickness(q, self.default_rule_thickness());
        }
        // §744 Create equal-width boxes x and z for the numerator and
        // denominator, and compute the default amounts shift_up and
        // shift_down by which they are displaced from the baseline
        x = self.clean_box(numerator(q), num_style(self.cur_style));
        z = self.clean_box(denominator(q), denom_style(self.cur_style));
        if self.width(x) < self.width(z) {
            x = self.rebox(x, self.width(z));
        } else {
            z = self.rebox(z, self.width(x));
        }
        if self.cur_style < TEXT_STYLE {
            // display style
            shift_up = self.num1(self.cur_size);
            shift_down = self.denom1(self.cur_size);
        } else {
            shift_down = self.denom2(self.cur_size);
            if self.thickness(q) != 0 {
                shift_up = self.num2(self.cur_size);
            } else {
                shift_up = self.num3(self.cur_size);
            }
        }
        if self.thickness(q) == 0 {
            // §745 Adjust shift_up and shift_down for the case of no fraction line
            if self.cur_style < TEXT_STYLE {
                clr = 7 * self.default_rule_thickness();
            } else {
                clr = 3 * self.default_rule_thickness();
            }
            delta = self.half(clr - ((shift_up - self.depth(x)) - (self.height(z) - shift_down)));
            if delta > 0 {
                shift_up += delta;
                shift_down += delta;
            }
        } else {
            // §746 Adjust shift_up and shift_down for the case of a fraction line
            if self.cur_style < TEXT_STYLE {
                clr = 3 * self.thickness(q);
            } else {
                clr = self.thickness(q);
            }
            delta = self.half(self.thickness(q));
            delta1 = clr - ((shift_up - self.depth(x)) - (self.axis_height(self.cur_size) + delta));
            delta2 =
                clr - ((self.axis_height(self.cur_size) - delta) - (self.height(z) - shift_down));
            if delta1 > 0 {
                shift_up += delta1;
            }
            if delta2 > 0 {
                shift_down += delta2;
            }
        }
        // §747 Construct a vlist box for the fraction, according to
        // shift_up and shift_down
        v = self.new_null_box();
        self.set_type(v, VLIST_NODE);
        self.set_height(v, shift_up + self.height(x));
        self.set_depth(v, self.depth(z) + shift_down);
        self.set_width(v, self.width(x)); // this also equals width(z)
        if self.thickness(q) == 0 {
            p = self.new_kern((shift_up - self.depth(x)) - (self.height(z) - shift_down));
            self.set_link(p, z);
        } else {
            y = self.fraction_rule(self.thickness(q));
            p = self.new_kern(
                (self.axis_height(self.cur_size) - delta) - (self.height(z) - shift_down),
            );
            self.set_link(y, p);
            self.set_link(p, z);
            p = self
                .new_kern((shift_up - self.depth(x)) - (self.axis_height(self.cur_size) + delta));
            self.set_link(p, y);
        }
        self.set_link(x, p);
        self.set_list_ptr(v, x);
        // §748 Put the fraction into a box with its delimiters, and make
        // new_hlist(q) point to it
        if self.cur_style < TEXT_STYLE {
            delta = self.delim1(self.cur_size);
        } else {
            delta = self.delim2(self.cur_size);
        }
        x = self.var_delimiter(left_delimiter(q), self.cur_size, delta);
        self.set_link(x, v);
        z = self.var_delimiter(right_delimiter(q), self.cur_size, delta);
        self.set_link(v, z);
        let h = self.hpack(x, 0, ADDITIONAL);
        self.set_new_hlist(q, h);
    }

    /// §749 `make_op` — `function make_op(q:pointer):scaled;`
    /// Prepares the large operator `q` (and its limits, if displayed);
    /// returns the offset between subscript and superscript.
    /// Example: `\sum` in display style -> enlarged, limits above/below.
    pub fn make_op(&mut self, q: i32) -> i32 {
        let delta: i32; // offset between subscript and superscript
        let mut p: i32; // temporary register for box construction
        let v: i32; // temporary register for box construction
        let mut x: i32; // temporary register for box construction
        let mut y: i32; // temporary register for box construction
        let mut z: i32; // temporary register for box construction
        let c: i32; // register for character examination
        let i: FourQuarters; // register for character examination
        let mut shift_up: i32; // dimension for box calculation
        let mut shift_down: i32; // dimension for box calculation
        if self.subtype(q) == NORMAL && self.cur_style < TEXT_STYLE {
            self.set_subtype(q, LIMITS);
        }
        if self.math_type(nucleus(q)) == MATH_CHAR {
            self.fetch(nucleus(q));
            if self.cur_style < TEXT_STYLE && char_tag(self.cur_i) == LIST_TAG {
                // make it larger
                c = rem_byte(self.cur_i);
                i = self.char_info(self.cur_f, c);
                if char_exists(i) {
                    self.cur_c = c;
                    self.cur_i = i;
                    self.set_character(nucleus(q), c);
                }
            }
            delta = self.char_italic(self.cur_f, self.cur_i);
            x = self.clean_box(nucleus(q), self.cur_style);
            if self.math_type(subscr(q)) != EMPTY && self.subtype(q) != LIMITS {
                self.set_width(x, self.width(x) - delta); // remove italic correction
            }
            let sh = self.half(self.height(x) - self.depth(x)) - self.axis_height(self.cur_size);
            self.set_shift_amount(x, sh); // center vertically
            self.set_math_type(nucleus(q), SUB_BOX);
            self.set_info(nucleus(q), x);
        } else {
            delta = 0;
        }
        if self.subtype(q) == LIMITS {
            // §750 Construct a box with limits above and below it, skewed by delta
            x = self.clean_box(supscr(q), sup_style(self.cur_style));
            y = self.clean_box(nucleus(q), self.cur_style);
            z = self.clean_box(subscr(q), sub_style(self.cur_style));
            v = self.new_null_box();
            self.set_type(v, VLIST_NODE);
            self.set_width(v, self.width(y));
            if self.width(x) > self.width(v) {
                self.set_width(v, self.width(x));
            }
            if self.width(z) > self.width(v) {
                self.set_width(v, self.width(z));
            }
            x = self.rebox(x, self.width(v));
            y = self.rebox(y, self.width(v));
            z = self.rebox(z, self.width(v));
            let h = self.half(delta);
            self.set_shift_amount(x, h);
            self.set_shift_amount(z, -self.shift_amount(x));
            self.set_height(v, self.height(y));
            self.set_depth(v, self.depth(y));
            // §751 Attach the limits to y and adjust height(v), depth(v) to
            // account for their presence
            if self.math_type(supscr(q)) == EMPTY {
                self.free_node(x, BOX_NODE_SIZE);
                self.set_list_ptr(v, y);
            } else {
                shift_up = self.big_op_spacing3() - self.depth(x);
                if shift_up < self.big_op_spacing1() {
                    shift_up = self.big_op_spacing1();
                }
                p = self.new_kern(shift_up);
                self.set_link(p, y);
                self.set_link(x, p);
                p = self.new_kern(self.big_op_spacing5());
                self.set_link(p, x);
                self.set_list_ptr(v, p);
                let hv = self.height(v)
                    + self.big_op_spacing5()
                    + self.height(x)
                    + self.depth(x)
                    + shift_up;
                self.set_height(v, hv);
            }
            if self.math_type(subscr(q)) == EMPTY {
                self.free_node(z, BOX_NODE_SIZE);
            } else {
                shift_down = self.big_op_spacing4() - self.height(z);
                if shift_down < self.big_op_spacing2() {
                    shift_down = self.big_op_spacing2();
                }
                p = self.new_kern(shift_down);
                self.set_link(y, p);
                self.set_link(p, z);
                p = self.new_kern(self.big_op_spacing5());
                self.set_link(z, p);
                let dv = self.depth(v)
                    + self.big_op_spacing5()
                    + self.height(z)
                    + self.depth(z)
                    + shift_down;
                self.set_depth(v, dv);
            }
            self.set_new_hlist(q, v);
        }
        delta
    }

    /// §752 `make_ord` — `procedure make_ord(q:pointer);`
    /// Applies ligatures and kerns between `ord_noad` `q` and the
    /// following character noad of the same family.
    /// Example: `ff` in a math font with that ligature -> one noad.
    pub fn make_ord(&mut self, q: i32) {
        let mut a: i32; // address of lig/kern instruction
        let mut p: i32; // temporary register for list manipulation
        let mut r: i32; // temporary register for list manipulation
        'restart: loop {
            if self.math_type(subscr(q)) == EMPTY
                && self.math_type(supscr(q)) == EMPTY
                && self.math_type(nucleus(q)) == MATH_CHAR
            {
                p = self.link(q);
                if p != NULL
                    && self.type_(p) >= ORD_NOAD
                    && self.type_(p) <= PUNCT_NOAD
                    && self.math_type(nucleus(p)) == MATH_CHAR
                    && self.fam(nucleus(p)) == self.fam(nucleus(q))
                {
                    self.set_math_type(nucleus(q), MATH_TEXT_CHAR);
                    self.fetch(nucleus(q));
                    if char_tag(self.cur_i) == LIG_TAG {
                        a = self.lig_kern_start(self.cur_f, self.cur_i);
                        self.cur_c = self.character(nucleus(p));
                        self.cur_i = self.font_info[a];
                        if skip_byte(self.cur_i) > STOP_FLAG {
                            a = self.lig_kern_restart(self.cur_f, self.cur_i);
                            self.cur_i = self.font_info[a];
                        }
                        loop {
                            // §753 If instruction cur_i is a kern with cur_c,
                            // attach the kern after q; or if it is a ligature
                            // with cur_c, combine noads q and p appropriately;
                            // then return if the cursor has moved past a
                            // noad, or goto restart
                            if next_char(self.cur_i) == self.cur_c
                                && skip_byte(self.cur_i) <= STOP_FLAG
                            {
                                if op_byte(self.cur_i) >= KERN_FLAG {
                                    p = self.new_kern(self.char_kern(self.cur_f, self.cur_i));
                                    self.set_link(p, self.link(q));
                                    self.set_link(q, p);
                                    return;
                                } else {
                                    self.check_interrupt(); // allow a way out of infinite ligature loop
                                    let ob = op_byte(self.cur_i);
                                    if ob == qi(1) || ob == qi(5) {
                                        // =:|, =:|>
                                        self.set_character(nucleus(q), rem_byte(self.cur_i));
                                    } else if ob == qi(2) || ob == qi(6) {
                                        // |=:, |=:>
                                        self.set_character(nucleus(p), rem_byte(self.cur_i));
                                    } else if ob == qi(3) || ob == qi(7) || ob == qi(11) {
                                        // |=:|, |=:|>, |=:|>>
                                        r = self.new_noad();
                                        self.set_character(nucleus(r), rem_byte(self.cur_i));
                                        self.set_fam(nucleus(r), self.fam(nucleus(q)));
                                        self.set_link(q, r);
                                        self.set_link(r, p);
                                        if op_byte(self.cur_i) < qi(11) {
                                            self.set_math_type(nucleus(r), MATH_CHAR);
                                        } else {
                                            // prevent combination
                                            self.set_math_type(nucleus(r), MATH_TEXT_CHAR);
                                        }
                                    } else {
                                        self.set_link(q, self.link(p));
                                        self.set_character(nucleus(q), rem_byte(self.cur_i)); // =:
                                        self.mem[subscr(q)] = self.mem[subscr(p)];
                                        self.mem[supscr(q)] = self.mem[supscr(p)];
                                        self.free_node(p, NOAD_SIZE);
                                    }
                                    if op_byte(self.cur_i) > qi(3) {
                                        return;
                                    }
                                    self.set_math_type(nucleus(q), MATH_CHAR);
                                    continue 'restart;
                                }
                            }
                            if skip_byte(self.cur_i) >= STOP_FLAG {
                                return;
                            }
                            a = a + qo(skip_byte(self.cur_i)) + 1;
                            self.cur_i = self.font_info[a];
                        }
                    }
                }
            }
            return;
        }
    }

    /// §756 `make_scripts` — `procedure make_scripts(q:pointer;delta:scaled);`
    /// Attaches the subscript and/or superscript of noad `q` to
    /// `new_hlist(q)`, the superscript `delta` to the right of the subscript.
    /// Example: `x_1^2` -> nucleus followed by a sub/superscript vbox.
    pub fn make_scripts(&mut self, q: i32, delta: i32) {
        let mut p: i32; // temporary register for box construction
        let mut x: i32; // temporary register for box construction
        let y: i32; // temporary register for box construction
        let z: i32; // temporary register for box construction
        let mut shift_up: i32; // dimension in the calculation
        let mut shift_down: i32; // dimension in the calculation
        let mut clr: i32; // dimension in the calculation
        let t: i32; // subsidiary size code
        p = self.new_hlist(q);
        if self.is_char_node(p) {
            shift_up = 0;
            shift_down = 0;
        } else {
            z = self.hpack(p, 0, ADDITIONAL);
            if self.cur_style < SCRIPT_STYLE {
                t = SCRIPT_SIZE;
            } else {
                t = SCRIPT_SCRIPT_SIZE;
            }
            shift_up = self.height(z) - self.sup_drop(t);
            shift_down = self.depth(z) + self.sub_drop(t);
            self.free_node(z, BOX_NODE_SIZE);
        }
        if self.math_type(supscr(q)) == EMPTY {
            // §757 Construct a subscript box x when there is no superscript
            x = self.clean_box(subscr(q), sub_style(self.cur_style));
            self.set_width(x, self.width(x) + self.script_space());
            if shift_down < self.sub1(self.cur_size) {
                shift_down = self.sub1(self.cur_size);
            }
            clr = self.height(x) - ((self.math_x_height(self.cur_size) * 4).abs() / 5);
            if shift_down < clr {
                shift_down = clr;
            }
            self.set_shift_amount(x, shift_down);
        } else {
            // §758 Construct a superscript box x
            x = self.clean_box(supscr(q), sup_style(self.cur_style));
            self.set_width(x, self.width(x) + self.script_space());
            if odd(self.cur_style) {
                clr = self.sup3(self.cur_size);
            } else if self.cur_style < TEXT_STYLE {
                clr = self.sup1(self.cur_size);
            } else {
                clr = self.sup2(self.cur_size);
            }
            if shift_up < clr {
                shift_up = clr;
            }
            clr = self.depth(x) + (self.math_x_height(self.cur_size).abs() / 4);
            if shift_up < clr {
                shift_up = clr;
            }
            if self.math_type(subscr(q)) == EMPTY {
                self.set_shift_amount(x, -shift_up);
            } else {
                // §759 Construct a sub/superscript combination box x, with
                // the superscript offset by delta
                y = self.clean_box(subscr(q), sub_style(self.cur_style));
                self.set_width(y, self.width(y) + self.script_space());
                if shift_down < self.sub2(self.cur_size) {
                    shift_down = self.sub2(self.cur_size);
                }
                clr = 4 * self.default_rule_thickness()
                    - ((shift_up - self.depth(x)) - (self.height(y) - shift_down));
                if clr > 0 {
                    shift_down += clr;
                    clr = ((self.math_x_height(self.cur_size) * 4).abs() / 5)
                        - (shift_up - self.depth(x));
                    if clr > 0 {
                        shift_up += clr;
                        shift_down -= clr;
                    }
                }
                self.set_shift_amount(x, delta); // superscript is delta to the right of the subscript
                p = self.new_kern((shift_up - self.depth(x)) - (self.height(y) - shift_down));
                self.set_link(x, p);
                self.set_link(p, y);
                x = self.vpack(x, 0, ADDITIONAL); // vpack(x,natural)
                self.set_shift_amount(x, shift_down);
            }
        }
        if self.new_hlist(q) == NULL {
            self.set_new_hlist(q, x);
        } else {
            p = self.new_hlist(q);
            while self.link(p) != NULL {
                p = self.link(p);
            }
            self.set_link(p, x);
        }
    }

    /// §762 (etex.ch) `make_left_right` — `function make_left_right(q:pointer;style:small_number; max_d,max_h:scaled):small_number;`
    /// Builds the `\left`/`\right` delimiter of noad `q` to cover
    /// `max_h`/`max_d`; returns `open_noad` or `close_noad`.
    /// Example: `\left(` around a tall fraction -> big paren, `open_noad`.
    pub fn make_left_right(&mut self, q: i32, style: i32, max_d: i32, max_h: i32) -> i32 {
        let mut delta: i32; // dimension used in the calculation
        let mut delta1: i32; // dimension used in the calculation
        let mut delta2: i32; // dimension used in the calculation
        self.cur_style = style; // etex.ch
        self.set_cur_size_and_mu(); // §703
        delta2 = max_d + self.axis_height(self.cur_size);
        delta1 = max_h + max_d - delta2;
        if delta2 > delta1 {
            delta1 = delta2; // delta1 is max distance from axis
        }
        delta = (delta1 / 500) * self.delimiter_factor();
        delta2 = delta1 + delta1 - self.delimiter_shortfall();
        if delta < delta2 {
            delta = delta2;
        }
        let b = self.var_delimiter(delimiter(q), self.cur_size, delta);
        self.set_new_hlist(q, b);
        self.type_(q) - (LEFT_NOAD - OPEN_NOAD) // open_noad or close_noad
    }
}
