//! [33] Packaging (tex.web §644–§679).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §644 `additional`: a box dimension is increased from the natural one
pub const ADDITIONAL: i32 = 1;
/// §644 `exactly`: a box dimension is pre-specified
pub const EXACTLY: i32 = 0;

impl Globals {
    /// §645 `scan_spec`: scans a box specification (`to <dimen>`,
    /// `spread <dimen>` or nothing) and the left brace that follows,
    /// leaving `saved(0)=spec_code`, `saved(1)=dimen` (above the context
    /// code when `three_codes`) and entering group `c`.
    /// `scan_normal_dimen` (§448) is expanded as `scan_dimen(false,false,false)`.
    ///
    /// Example: input `to 100pt{` -> `saved(0)=exactly`, `saved(1)=6553600`.
    pub fn scan_spec(&mut self, c: i32, three_codes: bool) {
        // s: temporarily saved value (only read when `three_codes`)
        let mut s: i32 = 0;
        // spec_code: `exactly..additional`
        let spec_code: i32;
        if three_codes {
            s = self.saved(0);
        }
        'found: {
            if self.scan_keyword("to") {
                spec_code = EXACTLY;
            } else if self.scan_keyword("spread") {
                spec_code = ADDITIONAL;
            } else {
                spec_code = ADDITIONAL;
                self.cur_val = 0;
                break 'found;
            }
            self.scan_dimen(false, false, false);
        }
        // found:
        if three_codes {
            self.set_saved(0, s);
            self.save_ptr += 1;
        }
        self.set_saved(0, spec_code);
        self.set_saved(1, self.cur_val);
        self.save_ptr += 2;
        self.new_save_level(c);
        self.scan_left_brace();
    }

    /// §649 `hpack`: packages the hlist `p` into an `hlist_node` of width
    /// `w` (`m=exactly`) or natural width plus `w` (`m=additional`),
    /// setting the glue and reporting bad boxes (§660–§667); moves
    /// insertions, marks and adjusts to `adjust_tail` when it is non-null.
    /// `natural` (§644) is written as `0, ADDITIONAL` by callers.
    ///
    /// Example: `hpack(p, 0, ADDITIONAL)` -> box with the natural width of `p`.
    pub fn hpack(&mut self, mut p: i32, mut w: i32, m: i32) -> i32 {
        // r: the box node that will be returned
        // q: trails behind `p`
        // h, d, x: height, depth, and natural width
        // s: shift amount; g: glue spec; o: order of infinity
        // f: the font in a char node; i: font information; hd: height/depth indices
        self.last_badness = 0;
        let r = self.get_node(BOX_NODE_SIZE);
        self.set_type(r, HLIST_NODE);
        self.set_subtype(r, MIN_QUARTERWORD);
        self.set_shift_amount(r, 0);
        let mut q = r + LIST_OFFSET;
        self.set_link(q, p);
        let mut h: i32 = 0;
        // §650 Clear dimensions to zero
        let mut d: i32 = 0;
        let mut x: i32 = 0;
        self.clear_dimensions_to_zero();
        if self.texxet_en() {
            self.put_lr(BEFORE); // §1441 Initialize the LR stack (etex.ch)
        }
        let mut s: i32;
        let mut g: i32;
        let mut o: i32;
        while p != NULL {
            // §651 Examine node p in the hlist, taking account of its effect
            // on the dimensions of the new box, or moving it to the
            // adjustment list; then advance p to the next node
            'reswitch: loop {
                while self.is_char_node(p) {
                    // §654 Incorporate character dimensions into the
                    // dimensions of the hbox that will contain it, then
                    // move to the next node
                    let f = self.font(p);
                    let i = self.char_info(f, self.character(p));
                    let hd = height_depth(i);
                    x = x + self.char_width(f, i);
                    s = self.char_height(f, hd);
                    if s > h {
                        h = s;
                    }
                    s = self.char_depth(f, hd);
                    if s > d {
                        d = s;
                    }
                    p = self.link(p);
                }
                if p != NULL {
                    match self.type_(p) {
                        HLIST_NODE | VLIST_NODE | RULE_NODE | UNSET_NODE => {
                            // §653 Incorporate box dimensions into the
                            // dimensions of the hbox that will contain it
                            x = x + self.width(p);
                            if self.type_(p) >= RULE_NODE {
                                s = 0;
                            } else {
                                s = self.shift_amount(p);
                            }
                            if self.height(p) - s > h {
                                h = self.height(p) - s;
                            }
                            if self.depth(p) + s > d {
                                d = self.depth(p) + s;
                            }
                        }
                        INS_NODE | MARK_NODE | ADJUST_NODE => {
                            if self.adjust_tail != NULL {
                                // §655 Transfer node p to the adjustment list
                                while self.link(q) != p {
                                    q = self.link(q);
                                }
                                if self.type_(p) == ADJUST_NODE {
                                    self.set_link(self.adjust_tail, self.adjust_ptr(p));
                                    while self.link(self.adjust_tail) != NULL {
                                        self.adjust_tail = self.link(self.adjust_tail);
                                    }
                                    p = self.link(p);
                                    self.free_node(self.link(q), SMALL_NODE_SIZE);
                                } else {
                                    self.set_link(self.adjust_tail, p);
                                    self.adjust_tail = p;
                                    p = self.link(p);
                                }
                                self.set_link(q, p);
                                p = q;
                            }
                        }
                        WHATSIT_NODE => {
                            // §1360 Incorporate a whatsit node into an hbox: do_nothing
                        }
                        GLUE_NODE => {
                            // §656 Incorporate glue into the horizontal totals
                            g = self.glue_ptr(p);
                            x = x + self.width(g);
                            o = self.stretch_order(g);
                            self.total_stretch[o as usize] += self.stretch(g);
                            o = self.shrink_order(g);
                            self.total_shrink[o as usize] += self.shrink(g);
                            if self.subtype(p) >= A_LEADERS {
                                g = self.leader_ptr(p);
                                if self.height(g) > h {
                                    h = self.height(g);
                                }
                                if self.depth(g) > d {
                                    d = self.depth(g);
                                }
                            }
                        }
                        KERN_NODE => {
                            x = x + self.width(p);
                        }
                        MATH_NODE => {
                            x = x + self.width(p);
                            if self.texxet_en() {
                                // §1442 Adjust the LR stack for the `hpack` routine
                                if self.end_lr(p) {
                                    if self.info(self.lr_ptr) == self.end_lr_type(p) {
                                        self.pop_lr();
                                    } else {
                                        self.lr_problems += 1;
                                        self.set_type(p, KERN_NODE);
                                        self.set_subtype(p, EXPLICIT);
                                    }
                                } else {
                                    self.push_lr(p);
                                }
                            }
                        }
                        LIGATURE_NODE => {
                            // §652 Make node p look like a char_node and
                            // goto reswitch
                            self.mem[LIG_TRICK] = self.mem[self.lig_char(p)];
                            self.set_link(LIG_TRICK, self.link(p));
                            p = LIG_TRICK;
                            continue 'reswitch;
                        }
                        _ => {}
                    }
                    p = self.link(p);
                }
                break 'reswitch;
            }
        }
        if self.adjust_tail != NULL {
            self.set_link(self.adjust_tail, NULL);
        }
        self.set_height(r, h);
        self.set_depth(r, d);
        // §657 Determine the value of width(r) and the appropriate glue
        // setting; then return or goto common_ending
        // (`return` becomes `goto exit`, since etex.ch's §1443 at `exit`
        // may in turn `goto common_ending`)
        let mut goto_common_ending = 'exit: {
            'common_ending: {
                if m == ADDITIONAL {
                    w = x + w;
                }
                self.set_width(r, w);
                x = w - x; // now x is the excess to be made up
                if x == 0 {
                    self.set_glue_sign(r, NORMAL);
                    self.set_glue_order(r, NORMAL);
                    self.glue_set_zero(r);
                    break 'exit false;
                } else if x > 0 {
                    // §658 Determine horizontal glue stretch setting, then
                    // return or goto common_ending
                    o = self.stretch_order_of_totals();
                    self.set_glue_order(r, o);
                    self.set_glue_sign(r, STRETCHING);
                    if self.total_stretch[o as usize] != 0 {
                        self.set_glue_set(
                            r,
                            unfloat(x as f64 / self.total_stretch[o as usize] as f64),
                        );
                    } else {
                        self.set_glue_sign(r, NORMAL);
                        self.glue_set_zero(r); // there's nothing to stretch
                    }
                    if o == NORMAL {
                        if self.list_ptr(r) != NULL {
                            // §660 Report an underfull hbox and goto
                            // common_ending, if this box is sufficiently bad
                            self.last_badness =
                                self.badness(x, self.total_stretch[NORMAL as usize]);
                            if self.last_badness > self.hbadness() {
                                self.print_ln();
                                if self.last_badness > 100 {
                                    self.print_nl("Underfull");
                                } else {
                                    self.print_nl("Loose");
                                }
                                self.print(" \\hbox (badness ");
                                self.print_int(self.last_badness);
                                break 'common_ending;
                            }
                        }
                    }
                    break 'exit false;
                } else {
                    // §664 Determine horizontal glue shrink setting, then
                    // return or goto common_ending
                    o = self.shrink_order_of_totals();
                    self.set_glue_order(r, o);
                    self.set_glue_sign(r, SHRINKING);
                    if self.total_shrink[o as usize] != 0 {
                        self.set_glue_set(
                            r,
                            unfloat((-x) as f64 / self.total_shrink[o as usize] as f64),
                        );
                    } else {
                        self.set_glue_sign(r, NORMAL);
                        self.glue_set_zero(r); // there's nothing to shrink
                    }
                    if (self.total_shrink[o as usize] < -x)
                        && (o == NORMAL)
                        && (self.list_ptr(r) != NULL)
                    {
                        self.last_badness = 1000000;
                        self.glue_set_one(r); // use the maximum shrinkage
                        // §666 Report an overfull hbox and goto common_ending,
                        // if this box is sufficiently bad
                        if (-x - self.total_shrink[NORMAL as usize] > self.hfuzz())
                            || (self.hbadness() < 100)
                        {
                            if (self.overfull_rule() > 0)
                                && (-x - self.total_shrink[NORMAL as usize] > self.hfuzz())
                            {
                                while self.link(q) != NULL {
                                    q = self.link(q);
                                }
                                let nr = self.new_rule();
                                self.set_link(q, nr);
                                self.set_width(self.link(q), self.overfull_rule());
                            }
                            self.print_ln();
                            self.print_nl("Overfull \\hbox (");
                            self.print_scaled(-x - self.total_shrink[NORMAL as usize]);
                            self.print("pt too wide");
                            break 'common_ending;
                        }
                    } else if o == NORMAL {
                        if self.list_ptr(r) != NULL {
                            // §667 Report a tight hbox and goto common_ending,
                            // if this box is sufficiently bad
                            self.last_badness =
                                self.badness(-x, self.total_shrink[NORMAL as usize]);
                            if self.last_badness > self.hbadness() {
                                self.print_ln();
                                self.print_nl("Tight \\hbox (badness ");
                                self.print_int(self.last_badness);
                                break 'common_ending;
                            }
                        }
                    }
                    break 'exit false;
                }
            }
            true
        };
        loop {
            if goto_common_ending {
                // common_ending: §663 Finish issuing a diagnostic message for an
                // overfull or underfull hbox
                if self.output_active {
                    self.print(") has occurred while \\output is active");
                } else {
                    if self.pack_begin_line != 0 {
                        if self.pack_begin_line > 0 {
                            self.print(") in paragraph at lines ");
                        } else {
                            self.print(") in alignment at lines ");
                        }
                        self.print_int(self.pack_begin_line.abs());
                        self.print("--");
                    } else {
                        self.print(") detected at line ");
                    }
                    self.print_int(self.line);
                }
                self.print_ln();
                self.font_in_short_display = NULL_FONT;
                self.short_display(self.list_ptr(r));
                self.print_ln();
                self.begin_diagnostic();
                self.show_box(r);
                self.end_diagnostic(true);
            }
            // exit:
            if self.texxet_en() {
                // §1443 Check for LR anomalies at the end of `hpack`
                if self.info(self.lr_ptr) != BEFORE {
                    while self.link(q) != NULL {
                        q = self.link(q);
                    }
                    loop {
                        self.temp_ptr = q;
                        q = self.new_math(0, self.info(self.lr_ptr));
                        self.set_link(self.temp_ptr, q);
                        self.lr_problems += 10000;
                        self.pop_lr();
                        if self.info(self.lr_ptr) == BEFORE {
                            break;
                        }
                    }
                }
                if self.lr_problems > 0 {
                    self.report_lr_problems();
                    goto_common_ending = true;
                    continue;
                }
                self.pop_lr();
                if self.lr_ptr != NULL {
                    self.confusion("LR1");
                }
            }
            return r;
        }
    }

    /// §668 `vpack(#)==vpackage(#,max_dimen)`: `vpackage` with
    /// unconstrained depth. Example: `vpack(p, 0, ADDITIONAL)` -> natural vbox.
    #[inline]
    pub fn vpack(&mut self, p: i32, h: i32, m: i32) -> i32 {
        self.vpackage(p, h, m, MAX_DIMEN)
    }

    /// §668 `vpackage`: packages the vlist `p` into a `vlist_node` of
    /// height `h` (`m=exactly`) or natural height plus `h`
    /// (`m=additional`), with depth at most `l` (the reference point moves
    /// down when the natural depth exceeds `l`); reports bad boxes
    /// (§674–§678).
    ///
    /// Example: `vpackage(p, 0, ADDITIONAL, MAX_DIMEN)` -> natural vbox.
    pub fn vpackage(&mut self, mut p: i32, mut h: i32, m: i32, l: i32) -> i32 {
        // r: the box node that will be returned
        // w, d, x: width, depth, and natural height
        // s: shift amount; g: glue spec; o: order of infinity
        self.last_badness = 0;
        let r = self.get_node(BOX_NODE_SIZE);
        self.set_type(r, VLIST_NODE);
        self.set_subtype(r, MIN_QUARTERWORD);
        self.set_shift_amount(r, 0);
        self.set_list_ptr(r, p);
        let mut w: i32 = 0;
        // §650 Clear dimensions to zero
        let mut d: i32 = 0;
        let mut x: i32 = 0;
        self.clear_dimensions_to_zero();
        let mut s: i32;
        let mut g: i32;
        let mut o: i32;
        while p != NULL {
            // §669 Examine node p in the vlist, taking account of its
            // effect on the dimensions of the new box; then advance p to
            // the next node
            if self.is_char_node(p) {
                self.confusion("vpack");
            } else {
                match self.type_(p) {
                    HLIST_NODE | VLIST_NODE | RULE_NODE | UNSET_NODE => {
                        // §670 Incorporate box dimensions into the
                        // dimensions of the vbox that will contain it
                        x = x + d + self.height(p);
                        d = self.depth(p);
                        if self.type_(p) >= RULE_NODE {
                            s = 0;
                        } else {
                            s = self.shift_amount(p);
                        }
                        if self.width(p) + s > w {
                            w = self.width(p) + s;
                        }
                    }
                    WHATSIT_NODE => {
                        // §1359 Incorporate a whatsit node into a vbox: do_nothing
                    }
                    GLUE_NODE => {
                        // §671 Incorporate glue into the vertical totals
                        x = x + d;
                        d = 0;
                        g = self.glue_ptr(p);
                        x = x + self.width(g);
                        o = self.stretch_order(g);
                        self.total_stretch[o as usize] += self.stretch(g);
                        o = self.shrink_order(g);
                        self.total_shrink[o as usize] += self.shrink(g);
                        if self.subtype(p) >= A_LEADERS {
                            g = self.leader_ptr(p);
                            if self.width(g) > w {
                                w = self.width(g);
                            }
                        }
                    }
                    KERN_NODE => {
                        x = x + d + self.width(p);
                        d = 0;
                    }
                    _ => {}
                }
            }
            p = self.link(p);
        }
        self.set_width(r, w);
        if d > l {
            x = x + d - l;
            self.set_depth(r, l);
        } else {
            self.set_depth(r, d);
        }
        // §672 Determine the value of height(r) and the appropriate glue
        // setting; then return or goto common_ending
        'common_ending: {
            if m == ADDITIONAL {
                h = x + h;
            }
            self.set_height(r, h);
            x = h - x; // now x is the excess to be made up
            if x == 0 {
                self.set_glue_sign(r, NORMAL);
                self.set_glue_order(r, NORMAL);
                self.glue_set_zero(r);
                return r;
            } else if x > 0 {
                // §673 Determine vertical glue stretch setting, then
                // return or goto common_ending
                o = self.stretch_order_of_totals();
                self.set_glue_order(r, o);
                self.set_glue_sign(r, STRETCHING);
                if self.total_stretch[o as usize] != 0 {
                    self.set_glue_set(r, unfloat(x as f64 / self.total_stretch[o as usize] as f64));
                } else {
                    self.set_glue_sign(r, NORMAL);
                    self.glue_set_zero(r); // there's nothing to stretch
                }
                if o == NORMAL {
                    if self.list_ptr(r) != NULL {
                        // §674 Report an underfull vbox and goto
                        // common_ending, if this box is sufficiently bad
                        self.last_badness = self.badness(x, self.total_stretch[NORMAL as usize]);
                        if self.last_badness > self.vbadness() {
                            self.print_ln();
                            if self.last_badness > 100 {
                                self.print_nl("Underfull");
                            } else {
                                self.print_nl("Loose");
                            }
                            self.print(" \\vbox (badness ");
                            self.print_int(self.last_badness);
                            break 'common_ending;
                        }
                    }
                }
                return r;
            } else {
                // §676 Determine vertical glue shrink setting, then return
                // or goto common_ending
                o = self.shrink_order_of_totals();
                self.set_glue_order(r, o);
                self.set_glue_sign(r, SHRINKING);
                if self.total_shrink[o as usize] != 0 {
                    self.set_glue_set(
                        r,
                        unfloat((-x) as f64 / self.total_shrink[o as usize] as f64),
                    );
                } else {
                    self.set_glue_sign(r, NORMAL);
                    self.glue_set_zero(r); // there's nothing to shrink
                }
                if (self.total_shrink[o as usize] < -x)
                    && (o == NORMAL)
                    && (self.list_ptr(r) != NULL)
                {
                    self.last_badness = 1000000;
                    self.glue_set_one(r); // use the maximum shrinkage
                    // §677 Report an overfull vbox and goto common_ending,
                    // if this box is sufficiently bad
                    if (-x - self.total_shrink[NORMAL as usize] > self.vfuzz())
                        || (self.vbadness() < 100)
                    {
                        self.print_ln();
                        self.print_nl("Overfull \\vbox (");
                        self.print_scaled(-x - self.total_shrink[NORMAL as usize]);
                        self.print("pt too high");
                        break 'common_ending;
                    }
                } else if o == NORMAL {
                    if self.list_ptr(r) != NULL {
                        // §678 Report a tight vbox and goto common_ending,
                        // if this box is sufficiently bad
                        self.last_badness = self.badness(-x, self.total_shrink[NORMAL as usize]);
                        if self.last_badness > self.vbadness() {
                            self.print_ln();
                            self.print_nl("Tight \\vbox (badness ");
                            self.print_int(self.last_badness);
                            break 'common_ending;
                        }
                    }
                }
                return r;
            }
        }
        // common_ending: §675 Finish issuing a diagnostic message for an
        // overfull or underfull vbox
        if self.output_active {
            self.print(") has occurred while \\output is active");
        } else {
            if self.pack_begin_line != 0 {
                // it's actually negative
                self.print(") in alignment at lines ");
                self.print_int(self.pack_begin_line.abs());
                self.print("--");
            } else {
                self.print(") detected at line ");
            }
            self.print_int(self.line);
            self.print_ln();
        }
        self.begin_diagnostic();
        self.show_box(r);
        self.end_diagnostic(true);
        // exit:
        r
    }

    /// §679 `append_to_vlist`: appends box `b` to the current vertical
    /// list, preceded by `\baselineskip` or `\lineskip` glue unless
    /// `prev_depth` is `ignore_depth`. `prev_depth` (§213) is expanded as
    /// `cur_list.aux_field.sc`; `tail` as `cur_list.tail_field`.
    ///
    /// Example: `prev_depth=2pt`, `baselineskip=12pt`, `height(b)=7pt` ->
    /// glue of 3pt, then `b`; `prev_depth:=depth(b)`.
    pub fn append_to_vlist(&mut self, b: i32) {
        // d: deficiency of space between baselines; p: a new glue node
        let d: i32;
        let p: i32;
        if self.cur_list.aux_field.sc() > IGNORE_DEPTH {
            d = self.width(self.baseline_skip()) - self.cur_list.aux_field.sc() - self.height(b);
            if d < self.line_skip_limit() {
                p = self.new_param_glue(LINE_SKIP_CODE);
            } else {
                p = self.new_skip_param(BASELINE_SKIP_CODE);
                self.set_width(self.temp_ptr, d); // temp_ptr=glue_ptr(p)
            }
            self.set_link(self.cur_list.tail_field, p);
            self.cur_list.tail_field = p;
        }
        self.set_link(self.cur_list.tail_field, b);
        self.cur_list.tail_field = b;
        self.cur_list.aux_field.set_sc(self.depth(b));
    }

    /// §650 `Clear dimensions to zero` (the part on `total_stretch` and
    /// `total_shrink`; `d:=0; x:=0` stay in the callers, whose locals they
    /// are). Shared by `hpack` and `vpackage` as in tex.web.
    /// Example: after the call every `total_stretch[o]` is 0.
    fn clear_dimensions_to_zero(&mut self) {
        self.total_stretch[NORMAL as usize] = 0;
        self.total_shrink[NORMAL as usize] = 0;
        self.total_stretch[FIL as usize] = 0;
        self.total_shrink[FIL as usize] = 0;
        self.total_stretch[FILL as usize] = 0;
        self.total_shrink[FILL as usize] = 0;
        self.total_stretch[FILLL as usize] = 0;
        self.total_shrink[FILLL as usize] = 0;
    }

    /// §659 `Determine the stretch order`: highest order with nonzero
    /// `total_stretch`. Example: only `fil` stretch -> `FIL`.
    fn stretch_order_of_totals(&self) -> i32 {
        if self.total_stretch[FILLL as usize] != 0 {
            FILLL
        } else if self.total_stretch[FILL as usize] != 0 {
            FILL
        } else if self.total_stretch[FIL as usize] != 0 {
            FIL
        } else {
            NORMAL
        }
    }

    /// §665 `Determine the shrink order`: highest order with nonzero
    /// `total_shrink`. Example: no shrink at all -> `NORMAL`.
    fn shrink_order_of_totals(&self) -> i32 {
        if self.total_shrink[FILLL as usize] != 0 {
            FILLL
        } else if self.total_shrink[FILL as usize] != 0 {
            FILL
        } else if self.total_shrink[FIL as usize] != 0 {
            FIL
        } else {
            NORMAL
        }
    }

    /// §109 `set_glue_ratio_zero(glue_set(r))` applied to the field of
    /// box `r`. Example: afterwards `glue_set(r) == 0.0`.
    fn glue_set_zero(&mut self, r: i32) {
        let mut g = self.glue_set(r);
        set_glue_ratio_zero(&mut g);
        self.set_glue_set(r, g);
    }

    /// §109 `set_glue_ratio_one(glue_set(r))` applied to the field of
    /// box `r`. Example: afterwards `glue_set(r) == 1.0`.
    fn glue_set_one(&mut self, r: i32) {
        let mut g = self.glue_set(r);
        set_glue_ratio_one(&mut g);
        self.set_glue_set(r, g);
    }
}
