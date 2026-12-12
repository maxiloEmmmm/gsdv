//! [38] Breaking paragraphs into lines (tex.web §813–§861).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §817 `decent_fit`: fitness classification for all other lines
pub const DECENT_FIT: i32 = 2;
/// §817 `loose_fit`: fitness classification for lines stretching 0.5 to 1.0 of their
pub const LOOSE_FIT: i32 = 1;
/// §817 `tight_fit`: fitness classification for lines shrinking 0.5 to 1.0 of their
pub const TIGHT_FIT: i32 = 3;
/// §817 `very_loose_fit`: fitness classification for lines stretching more than
pub const VERY_LOOSE_FIT: i32 = 0;
/// §819 (etex.ch) `active_node_size_normal`: number of words in normal
/// active nodes (the global `active_node_size` of §1577 says which size
/// the current paragraph uses)
pub const ACTIVE_NODE_SIZE_NORMAL: i32 = 3;
/// §819 `hyphenated`: the `type` of an active node that breaks at a `disc_node`
pub const HYPHENATED: i32 = 1;
/// §819 `last_active`: the active list ends where it begins
pub const LAST_ACTIVE: i32 = ACTIVE;
/// §819 `unhyphenated`: the `type` of a normal active break node
pub const UNHYPHENATED: i32 = 0;
/// §821 `passive_node_size`: number of words in passive nodes
pub const PASSIVE_NODE_SIZE: i32 = 2;
/// §822 `delta_node`: `type` field in a delta node
pub const DELTA_NODE: i32 = 2;
/// §822 `delta_node_size`: number of words in a delta node
pub const DELTA_NODE_SIZE: i32 = 7;
/// §833 `awful_bad`: more than a billion demerits
pub const AWFUL_BAD: i32 = 0o7777777777;

impl Globals {
    crate::mem_field!(
        /// §819 `fitness == subtype`: `very_loose_fit..tight_fit` on final
        /// line for this break.
        fitness, set_fitness, b1, set_b1, 0
    );
    crate::mem_field!(
        /// §819 `break_node == rlink`: pointer to the corresponding passive node.
        break_node, set_break_node, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §819 `line_number == llink`: line that begins at this breakpoint.
        line_number, set_line_number, lh, set_lh, 1
    );
    crate::mem_field!(
        /// §819 `total_demerits(#) == mem[#+2].int`: the quantity that TeX minimizes.
        total_demerits, set_total_demerits, int, set_int, 2
    );
    crate::mem_field!(
        /// §821 `cur_break == rlink`: in passive node, points to position of
        /// this breakpoint.
        cur_break, set_cur_break, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §821 `prev_break == llink`: points to passive node that should
        /// precede this one.
        prev_break, set_prev_break, lh, set_lh, 1
    );
    crate::mem_field!(
        /// §821 `serial == info`: serial number for symbolic identification.
        serial, set_serial, lh, set_lh, 0
    );

    /// §815 `line_break`: breaks the hlist starting at `link(head)` into
    /// lines and appends them to the enclosing vertical list; sets
    /// `just_box` to the last line. Runs the fragments §816, §827, §834,
    /// §848 (get ready), §863 (find optimal breakpoints), §876 and §865.
    /// Example: a paragraph `a b c` with `\hsize` wide enough ->
    /// one line box appended, `prev_graf` advanced by 1.
    /// etex.ch §814: `d` is true for partial paragraphs preceding display
    /// math mode (`\displaywidowpenalty`/`\displaywidowpenalties` apply).
    pub fn line_break(&mut self, d: bool) {
        // §862 Local variables for line breaking
        let mut auto_breaking: bool; // is node `cur_p` outside a formula?
        let mut prev_p: i32; // helps to determine when glue nodes are breakpoints
        let mut q: i32; // miscellaneous nodes of temporary interest
        let mut r: i32;
        let mut s: i32;
        let mut prev_s: i32;
        let mut f: i32; // used when calculating character widths
        let mut j: i32; // §893 an index into `hc` or `hu`
        let mut c: i32; // §893 character being considered for hyphenation

        self.pack_begin_line = self.cur_list.ml_field; // this is for over/underfull box messages

        // §816 Get ready to start line breaking
        let head = self.cur_list.head_field;
        let x = self.link(head);
        self.set_link(TEMP_HEAD, x);
        let tail = self.cur_list.tail_field;
        if self.is_char_node(tail) {
            let x = self.new_penalty(INF_PENALTY);
            self.tail_append(x);
        } else if self.type_(tail) != GLUE_NODE {
            let x = self.new_penalty(INF_PENALTY);
            self.tail_append(x);
        } else {
            self.set_type(tail, PENALTY_NODE);
            let x = self.glue_ptr(tail);
            self.delete_glue_ref(x);
            let x = self.leader_ptr(tail);
            self.flush_node_list(x);
            self.set_penalty(tail, INF_PENALTY);
        }
        let x = self.new_param_glue(PAR_FILL_SKIP_CODE);
        let tail = self.cur_list.tail_field;
        self.set_link(tail, x);
        self.last_line_fill = self.link(tail); // etex.ch
        self.init_cur_lang = self.cur_list.pg_field % 0o200000;
        self.init_l_hyf = self.cur_list.pg_field / 0o20000000;
        self.init_r_hyf = (self.cur_list.pg_field / 0o200000) % 0o100;
        self.pop_nest();

        // §827 Get ready to start (continued)
        self.no_shrink_error_yet = true;
        // check_shrinkage(left_skip)
        let x = self.left_skip();
        if self.shrink_order(x) != NORMAL && self.shrink(x) != 0 {
            let y = self.finite_shrink(x);
            self.set_left_skip(y);
        }
        // check_shrinkage(right_skip)
        let x = self.right_skip();
        if self.shrink_order(x) != NORMAL && self.shrink(x) != 0 {
            let y = self.finite_shrink(x);
            self.set_right_skip(y);
        }
        q = self.left_skip();
        r = self.right_skip();
        self.background[1] = self.width(q) + self.width(r);
        self.background[2] = 0;
        self.background[3] = 0;
        self.background[4] = 0;
        self.background[5] = 0;
        self.background[(2 + self.stretch_order(q)) as usize] = self.stretch(q);
        self.background[(2 + self.stretch_order(r)) as usize] += self.stretch(r);
        self.background[6] = self.shrink(q) + self.shrink(r);
        // §1578 Check for special treatment of last line of paragraph
        // (etex.ch)
        self.do_last_line_fit = false;
        self.active_node_size = ACTIVE_NODE_SIZE_NORMAL; // just in case
        if self.last_line_fit() > 0 {
            q = self.glue_ptr(self.last_line_fill);
            if self.stretch(q) > 0
                && self.stretch_order(q) > NORMAL
                && self.background[3] == 0
                && self.background[4] == 0
                && self.background[5] == 0
            {
                self.do_last_line_fit = true;
                self.active_node_size = ACTIVE_NODE_SIZE_EXTENDED;
                self.fill_width[0] = 0;
                self.fill_width[1] = 0;
                self.fill_width[2] = 0;
                self.fill_width[(self.stretch_order(q) - 1) as usize] = self.stretch(q);
            }
        }

        // §834 Get ready to start (continued)
        self.minimum_demerits = AWFUL_BAD;
        self.minimal_demerits[TIGHT_FIT as usize] = AWFUL_BAD;
        self.minimal_demerits[DECENT_FIT as usize] = AWFUL_BAD;
        self.minimal_demerits[LOOSE_FIT as usize] = AWFUL_BAD;
        self.minimal_demerits[VERY_LOOSE_FIT as usize] = AWFUL_BAD;

        // §848 Get ready to start (continued)
        if self.par_shape_ptr() == NULL {
            if self.hang_indent() == 0 {
                self.last_special_line = 0;
                self.second_width = self.hsize();
                self.second_indent = 0;
            } else {
                // §849 Set line length parameters in preparation for hanging indentation
                self.last_special_line = self.hang_after().abs();
                if self.hang_after() < 0 {
                    self.first_width = self.hsize() - self.hang_indent().abs();
                    if self.hang_indent() >= 0 {
                        self.first_indent = self.hang_indent();
                    } else {
                        self.first_indent = 0;
                    }
                    self.second_width = self.hsize();
                    self.second_indent = 0;
                } else {
                    self.first_width = self.hsize();
                    self.first_indent = 0;
                    self.second_width = self.hsize() - self.hang_indent().abs();
                    if self.hang_indent() >= 0 {
                        self.second_indent = self.hang_indent();
                    } else {
                        self.second_indent = 0;
                    }
                }
            }
        } else {
            let psp = self.par_shape_ptr();
            self.last_special_line = self.info(psp) - 1;
            self.second_width = self.mem[psp + 2 * (self.last_special_line + 1)].sc();
            self.second_indent = self.mem[psp + 2 * self.last_special_line + 1].sc();
        }
        if self.looseness() == 0 {
            self.easy_line = self.last_special_line;
        } else {
            self.easy_line = MAX_HALFWORD;
        }

        // §863 Find optimal breakpoints
        self.threshold = self.pretolerance();
        if self.threshold >= 0 {
            if self.tracing_paragraphs() > 0 {
                self.begin_diagnostic();
                self.print_nl("@firstpass");
            }
            self.second_pass = false;
            self.final_pass = false;
        } else {
            self.threshold = self.tolerance();
            self.second_pass = true;
            self.final_pass = self.emergency_stretch() <= 0;
            if self.tracing_paragraphs() > 0 {
                self.begin_diagnostic();
            }
        }
        'done: loop {
            if self.threshold > INF_BAD {
                self.threshold = INF_BAD;
            }
            if self.second_pass {
                // §891 Initialize for hyphenating a paragraph
                if self.trie_not_ready {
                    self.init_trie();
                }
                self.cur_lang = self.init_cur_lang;
                self.l_hyf = self.init_l_hyf;
                self.r_hyf = self.init_r_hyf;
                self.set_hyph_index(); // etex.ch
            }
            // §864 Create an active breakpoint representing the beginning of the paragraph
            q = self.get_node(self.active_node_size);
            self.set_type(q, UNHYPHENATED);
            self.set_fitness(q, DECENT_FIT);
            self.set_link(q, LAST_ACTIVE);
            self.set_break_node(q, NULL);
            let pg = self.cur_list.pg_field;
            self.set_line_number(q, pg + 1);
            self.set_total_demerits(q, 0);
            self.set_link(ACTIVE, q);
            if self.do_last_line_fit {
                // §1580 Initialize additional fields of the first active
                // node (etex.ch)
                self.set_active_short(q, 0);
                self.set_active_glue(q, 0);
            }
            for k in 1..=6 {
                self.active_width[k] = self.background[k]; // store_background
            }
            self.passive = NULL;
            self.printed_node = TEMP_HEAD;
            self.pass_number = 0;
            self.font_in_short_display = NULL_FONT;

            self.cur_p = self.link(TEMP_HEAD);
            auto_breaking = true;
            prev_p = self.cur_p; // glue at beginning is not a legal breakpoint
            while self.cur_p != NULL && self.link(ACTIVE) != LAST_ACTIVE {
                // §866 Call try_break if cur_p is a legal breakpoint; on the
                // second pass, also try to hyphenate the next word, if cur_p
                // is a glue node; then advance cur_p to the next node of the
                // paragraph that could possibly be a legal breakpoint
                'done5: {
                    if self.is_char_node(self.cur_p) {
                        // §867 Advance cur_p to the node following the present string of characters
                        prev_p = self.cur_p;
                        loop {
                            f = self.font(self.cur_p);
                            let ci = self.char_info(f, self.character(self.cur_p));
                            self.active_width[1] += self.char_width(f, ci);
                            self.cur_p = self.link(self.cur_p);
                            if !self.is_char_node(self.cur_p) {
                                break;
                            }
                        }
                    }
                    let cur_p = self.cur_p;
                    match self.type_(cur_p) {
                        HLIST_NODE | VLIST_NODE | RULE_NODE => {
                            self.active_width[1] += self.width(cur_p);
                        }
                        WHATSIT_NODE => {
                            // §1362 Advance past a whatsit node in the line_break loop
                            self.adv_past(cur_p);
                        }
                        GLUE_NODE => {
                            // §868 If node cur_p is a legal breakpoint, call
                            // try_break; then update the active widths by
                            // including the glue in glue_ptr(cur_p)
                            if auto_breaking {
                                if self.is_char_node(prev_p) {
                                    self.try_break(0, UNHYPHENATED);
                                } else if self.precedes_break(prev_p) {
                                    self.try_break(0, UNHYPHENATED);
                                } else if self.type_(prev_p) == KERN_NODE
                                    && self.subtype(prev_p) != EXPLICIT
                                {
                                    self.try_break(0, UNHYPHENATED);
                                }
                            }
                            // check_shrinkage(glue_ptr(cur_p))
                            let g = self.glue_ptr(cur_p);
                            if self.shrink_order(g) != NORMAL && self.shrink(g) != 0 {
                                let y = self.finite_shrink(g);
                                self.set_glue_ptr(cur_p, y);
                            }
                            q = self.glue_ptr(cur_p);
                            self.active_width[1] += self.width(q);
                            self.active_width[(2 + self.stretch_order(q)) as usize] +=
                                self.stretch(q);
                            self.active_width[6] += self.shrink(q);
                            if self.second_pass && auto_breaking {
                                // §894 Try to hyphenate the following word
                                'done1: {
                                    prev_s = self.cur_p;
                                    s = self.link(prev_s);
                                    if s != NULL {
                                        // §896 Skip to node ha, or goto done1 if no
                                        // hyphenation should be attempted
                                        'done2: loop {
                                            'continue_: {
                                                if self.is_char_node(s) {
                                                    c = qo(self.character(s));
                                                    self.hf = self.font(s);
                                                } else if self.type_(s) == LIGATURE_NODE {
                                                    if self.lig_ptr(s) == NULL {
                                                        break 'continue_;
                                                    } else {
                                                        q = self.lig_ptr(s);
                                                        c = qo(self.character(q));
                                                        self.hf = self.font(q);
                                                    }
                                                } else if self.type_(s) == KERN_NODE
                                                    && self.subtype(s) == NORMAL
                                                {
                                                    break 'continue_;
                                                } else if self.type_(s) == MATH_NODE
                                                    && self.subtype(s) >= L_CODE
                                                {
                                                    break 'continue_; // etex.ch
                                                } else if self.type_(s) == WHATSIT_NODE {
                                                    // §1363 Advance past a whatsit node in
                                                    // the pre-hyphenation loop
                                                    self.adv_past(s);
                                                    break 'continue_;
                                                } else {
                                                    break 'done1;
                                                }
                                                self.set_lc_code(c); // etex.ch
                                                if self.hc[0] != 0 {
                                                    if self.hc[0] == c || self.uc_hyph() > 0 {
                                                        break 'done2;
                                                    } else {
                                                        break 'done1;
                                                    }
                                                }
                                            }
                                            // continue:
                                            prev_s = s;
                                            s = self.link(prev_s);
                                        }
                                        // done2:
                                        self.hyf_char = self.hyphen_char[self.hf];
                                        if self.hyf_char < 0 {
                                            break 'done1;
                                        }
                                        if self.hyf_char > 255 {
                                            break 'done1;
                                        }
                                        self.ha = prev_s;

                                        if self.l_hyf + self.r_hyf > 63 {
                                            break 'done1;
                                        }
                                        // §897 Skip to node hb, putting letters into hu and hc
                                        self.hn = 0;
                                        'done3: loop {
                                            if self.is_char_node(s) {
                                                if self.font(s) != self.hf {
                                                    break 'done3;
                                                }
                                                self.hyf_bchar = self.character(s);
                                                c = qo(self.hyf_bchar);
                                                self.set_lc_code(c); // etex.ch
                                                if self.hc[0] == 0 {
                                                    break 'done3;
                                                }
                                                if self.hn == 63 {
                                                    break 'done3;
                                                }
                                                self.hb = s;
                                                self.hn += 1;
                                                self.hu[self.hn as usize] = c;
                                                self.hc[self.hn as usize] = self.hc[0];
                                                self.hyf_bchar = NON_CHAR;
                                            } else if self.type_(s) == LIGATURE_NODE {
                                                // §898 Move the characters of a ligature
                                                // node to hu and hc; but goto done3 if
                                                // they are not all letters
                                                if self.font(self.lig_char(s)) != self.hf {
                                                    break 'done3;
                                                }
                                                j = self.hn;
                                                q = self.lig_ptr(s);
                                                if q > NULL {
                                                    self.hyf_bchar = self.character(q);
                                                }
                                                while q > NULL {
                                                    c = qo(self.character(q));
                                                    self.set_lc_code(c); // etex.ch
                                                    if self.hc[0] == 0 {
                                                        break 'done3;
                                                    }
                                                    if j == 63 {
                                                        break 'done3;
                                                    }
                                                    j += 1;
                                                    self.hu[j as usize] = c;
                                                    self.hc[j as usize] = self.hc[0];
                                                    q = self.link(q);
                                                }
                                                self.hb = s;
                                                self.hn = j;
                                                if odd(self.subtype(s)) {
                                                    self.hyf_bchar = self.font_bchar[self.hf];
                                                } else {
                                                    self.hyf_bchar = NON_CHAR;
                                                }
                                            } else if self.type_(s) == KERN_NODE
                                                && self.subtype(s) == NORMAL
                                            {
                                                self.hb = s;
                                                self.hyf_bchar = self.font_bchar[self.hf];
                                            } else {
                                                break 'done3;
                                            }
                                            s = self.link(s);
                                        }
                                        // done3:
                                        // §899 Check that the nodes following hb permit
                                        // hyphenation and that at least l_hyf+r_hyf
                                        // letters have been found, otherwise goto done1
                                        if self.hn < self.l_hyf + self.r_hyf {
                                            break 'done1; // l_hyf and r_hyf are >=1
                                        }
                                        'done4: loop {
                                            if !self.is_char_node(s) {
                                                match self.type_(s) {
                                                    LIGATURE_NODE => {}
                                                    KERN_NODE => {
                                                        if self.subtype(s) != NORMAL {
                                                            break 'done4;
                                                        }
                                                    }
                                                    WHATSIT_NODE | GLUE_NODE | PENALTY_NODE
                                                    | INS_NODE | ADJUST_NODE | MARK_NODE => {
                                                        break 'done4;
                                                    }
                                                    MATH_NODE => {
                                                        // etex.ch
                                                        if self.subtype(s) >= L_CODE {
                                                            break 'done4;
                                                        } else {
                                                            break 'done1;
                                                        }
                                                    }
                                                    _ => break 'done1,
                                                }
                                            }
                                            s = self.link(s);
                                        }
                                        // done4:
                                        self.hyphenate();
                                    }
                                }
                                // done1:
                            }
                        }
                        KERN_NODE => {
                            if self.subtype(cur_p) == EXPLICIT {
                                self.kern_break(auto_breaking);
                            } else {
                                self.active_width[1] += self.width(cur_p);
                            }
                        }
                        LIGATURE_NODE => {
                            f = self.font(self.lig_char(cur_p));
                            let ci = self.char_info(f, self.character(self.lig_char(cur_p)));
                            self.active_width[1] += self.char_width(f, ci);
                        }
                        DISC_NODE => {
                            // §869 Try to break after a discretionary fragment, then goto done5
                            s = self.pre_break(cur_p);
                            self.disc_width = 0;
                            if s == NULL {
                                self.try_break(self.ex_hyphen_penalty(), HYPHENATED);
                            } else {
                                loop {
                                    // §870 Add the width of node s to disc_width
                                    self.disc_width += self.disc_piece_width(s, "disc3");
                                    s = self.link(s);
                                    if s == NULL {
                                        break;
                                    }
                                }
                                self.active_width[1] += self.disc_width;
                                self.try_break(self.hyphen_penalty(), HYPHENATED);
                                self.active_width[1] -= self.disc_width;
                            }
                            r = self.replace_count(self.cur_p);
                            s = self.link(self.cur_p);
                            while r > 0 {
                                // §871 Add the width of node s to act_width
                                self.active_width[1] += self.disc_piece_width(s, "disc4");
                                r -= 1;
                                s = self.link(s);
                            }
                            prev_p = self.cur_p;
                            self.cur_p = s;
                            break 'done5;
                        }
                        MATH_NODE => {
                            // etex.ch: text direction nodes keep `auto_breaking`
                            if self.subtype(cur_p) < L_CODE {
                                auto_breaking = (self.subtype(cur_p) & 1) == 1; // odd
                            }
                            self.kern_break(auto_breaking);
                        }
                        PENALTY_NODE => {
                            self.try_break(self.penalty(cur_p), UNHYPHENATED);
                        }
                        MARK_NODE | INS_NODE | ADJUST_NODE => {}
                        _ => self.confusion("paragraph"),
                    }
                    prev_p = self.cur_p;
                    self.cur_p = self.link(self.cur_p);
                }
                // done5:
            }
            if self.cur_p == NULL {
                // §873 Try the final line break at the end of the paragraph,
                // and goto done if the desired breakpoints have been found
                self.try_break(EJECT_PENALTY, HYPHENATED);
                if self.link(ACTIVE) != LAST_ACTIVE {
                    // §874 Find an active node with fewest demerits
                    r = self.link(ACTIVE);
                    self.fewest_demerits = AWFUL_BAD;
                    loop {
                        if self.type_(r) != DELTA_NODE
                            && self.total_demerits(r) < self.fewest_demerits
                        {
                            self.fewest_demerits = self.total_demerits(r);
                            self.best_bet = r;
                        }
                        r = self.link(r);
                        if r == LAST_ACTIVE {
                            break;
                        }
                    }
                    self.best_line = self.line_number(self.best_bet);
                    if self.looseness() == 0 {
                        break 'done;
                    }
                    // §875 Find the best active node for the desired looseness
                    r = self.link(ACTIVE);
                    self.actual_looseness = 0;
                    loop {
                        if self.type_(r) != DELTA_NODE {
                            self.line_diff = self.line_number(r) - self.best_line;
                            if (self.line_diff < self.actual_looseness
                                && self.looseness() <= self.line_diff)
                                || (self.line_diff > self.actual_looseness
                                    && self.looseness() >= self.line_diff)
                            {
                                self.best_bet = r;
                                self.actual_looseness = self.line_diff;
                                self.fewest_demerits = self.total_demerits(r);
                            } else if self.line_diff == self.actual_looseness
                                && self.total_demerits(r) < self.fewest_demerits
                            {
                                self.best_bet = r;
                                self.fewest_demerits = self.total_demerits(r);
                            }
                        }
                        r = self.link(r);
                        if r == LAST_ACTIVE {
                            break;
                        }
                    }
                    self.best_line = self.line_number(self.best_bet);
                    if self.actual_looseness == self.looseness() || self.final_pass {
                        break 'done;
                    }
                }
            }
            // §865 Clean up the memory by removing the break nodes
            self.clean_up_break_nodes();
            if !self.second_pass {
                if self.tracing_paragraphs() > 0 {
                    self.print_nl("@secondpass");
                }
                self.threshold = self.tolerance();
                self.second_pass = true;
                self.final_pass = self.emergency_stretch() <= 0;
            } else {
                // if at first you don't succeed, ...
                if self.tracing_paragraphs() > 0 {
                    self.print_nl("@emergencypass");
                }
                self.background[2] += self.emergency_stretch();
                self.final_pass = true;
            }
        }
        // done:
        if self.tracing_paragraphs() > 0 {
            self.end_diagnostic(true);
            self.normalize_selector();
        }
        if self.do_last_line_fit {
            // §1588 Adjust the final line of the paragraph (etex.ch)
            if self.active_short(self.best_bet) == 0 {
                self.do_last_line_fit = false;
            } else {
                q = self.new_spec(self.glue_ptr(self.last_line_fill));
                self.delete_glue_ref(self.glue_ptr(self.last_line_fill));
                let w = self.width(q) + self.active_short(self.best_bet)
                    - self.active_glue(self.best_bet);
                self.set_width(q, w);
                self.set_stretch(q, 0);
                self.set_glue_ptr(self.last_line_fill, q);
            }
        }

        // §876 Break the paragraph at the chosen breakpoints, justify the
        // resulting lines to the correct widths, and append them to the
        // current vertical list
        self.post_line_break(d);

        // §865 Clean up the memory by removing the break nodes
        self.clean_up_break_nodes();
        self.pack_begin_line = 0;
    }

    /// §865 `Clean up the memory by removing the break nodes` (a fragment
    /// that §815 uses twice): frees the active list and the passive list,
    /// using `cur_p` as scratch exactly as tex.web does.
    /// Example: active list `A δ B` and passives `P1 P2` -> all freed.
    fn clean_up_break_nodes(&mut self) {
        let mut q = self.link(ACTIVE);
        while q != LAST_ACTIVE {
            self.cur_p = self.link(q);
            if self.type_(q) == DELTA_NODE {
                self.free_node(q, DELTA_NODE_SIZE);
            } else {
                self.free_node(q, self.active_node_size);
            }
            q = self.cur_p;
        }
        q = self.passive;
        while q != NULL {
            self.cur_p = self.link(q);
            self.free_node(q, PASSIVE_NODE_SIZE);
            q = self.cur_p;
        }
    }

    /// §866 `kern_break` macro: a kern or math node at `cur_p` is a legal
    /// breakpoint if glue follows it (and we are not inside a formula);
    /// then its width joins `act_width`.
    /// Example: `\kern1pt\hskip..` with `auto_breaking` -> `try_break(0,unhyphenated)`.
    fn kern_break(&mut self, auto_breaking: bool) {
        let nxt = self.link(self.cur_p);
        if !self.is_char_node(nxt) && auto_breaking {
            if self.type_(nxt) == GLUE_NODE {
                self.try_break(0, UNHYPHENATED);
            }
        }
        self.active_width[1] += self.width(self.cur_p);
    }

    /// §841, §842, §870, §871 the width of one node of discretionary or
    /// replacement text (character, ligature, box, rule or kern); any
    /// other node is `confusion(what)` with `what` = `"disc1"`…`"disc4"`.
    /// Example: a kern node of 2pt -> `2*65536`.
    fn disc_piece_width(&mut self, s: i32, what: &'static str) -> i32 {
        if self.is_char_node(s) {
            let f = self.font(s);
            let ci = self.char_info(f, self.character(s));
            self.char_width(f, ci)
        } else {
            match self.type_(s) {
                LIGATURE_NODE => {
                    let f = self.font(self.lig_char(s));
                    let ci = self.char_info(f, self.character(self.lig_char(s)));
                    self.char_width(f, ci)
                }
                HLIST_NODE | VLIST_NODE | RULE_NODE | KERN_NODE => self.width(s),
                _ => self.confusion(what),
            }
        }
    }

    /// §826 `finite_shrink`: recovers from infinite shrinkage by returning
    /// a copy of glue spec `p` whose `shrink_order` is `normal` (and
    /// complaining once per paragraph).
    /// Example: `0pt minus 1fil` -> new spec `0pt minus 1pt`, error issued.
    pub fn finite_shrink(&mut self, p: i32) -> i32 {
        if self.no_shrink_error_yet {
            self.no_shrink_error_yet = false;
            if self.tracing_paragraphs() > 0 {
                self.end_diagnostic(true);
            }
            self.print_err("Infinite glue shrinkage found in a paragraph");
            self.help(&[
                "The paragraph just ended includes some glue that has",
                "infinite shrinkability, e.g., `\\hskip 0pt minus 1fil'.",
                "Such glue doesn't belong there---it allows a paragraph",
                "of any length to fit on one line. But it's safe to proceed,",
                "since the offensive shrinkability has been made finite.",
            ]);
            self.error();
            if self.tracing_paragraphs() > 0 {
                self.begin_diagnostic();
            }
        }
        let q = self.new_spec(p);
        self.set_shrink_order(q, NORMAL);
        self.delete_glue_ref(p);
        q
    }

    /// §829 `try_break`: tests whether `cur_p` is a feasible breakpoint
    /// with penalty `pi`, creating new active nodes for the best breaks
    /// and deactivating nodes that are too far away. `break_type` is
    /// `hyphenated` at a `disc_node` (and at the paragraph's end).
    /// Example: `try_break(0, unhyphenated)` at an interword glue.
    pub fn try_break(&mut self, pi: i32, break_type: i32) {
        let mut pi = pi;
        let mut r: i32; // runs through the active list
        let mut prev_r: i32; // stays a step behind r
        let mut old_l: i32; // maximum line number in current equivalence class of lines
        let mut no_break_yet: bool; // have we found a feasible break at cur_p?
        // §830 Other local variables for try_break
        let mut prev_prev_r: i32 = NULL; // a step behind prev_r, if type(prev_r)=delta_node
        let mut s: i32; // runs through nodes ahead of cur_p
        let mut q: i32; // points to a new node being created
        let mut v: i32; // points to a glue specification or a node ahead of cur_p
        let mut t: i32; // node count, if cur_p is a discretionary node
        let mut l: i32; // line number of current active node
        let mut node_r_stays_active: bool; // should node r remain in the active list?
        let mut line_width: i32 = 0; // the current line will be justified to this width
        let mut fit_class: i32; // possible fitness class of test line
        let mut b: i32; // badness of test line
        let mut d: i32; // demerits of test line
        let mut artificial_demerits: bool; // has d been forced to zero?
        let mut shortfall: i32; // used in badness calculations
        // §1579 (etex.ch) glue stretch or shrink of test line, adjustment
        // for last line
        let mut g: i32 = 0;

        'exit: {
            // §831 Make sure that pi is in the proper range
            if pi.abs() >= INF_PENALTY {
                if pi > 0 {
                    break 'exit; // this breakpoint is inhibited by infinite penalty
                } else {
                    pi = EJECT_PENALTY; // this breakpoint will be forced
                }
            }
            no_break_yet = true;
            prev_r = ACTIVE;
            old_l = 0;
            for k in 1..=6 {
                self.cur_active_width[k] = self.active_width[k]; // copy_to_cur_active
            }
            'continue_: loop {
                r = self.link(prev_r);
                // §832 If node r is of type delta_node, update
                // cur_active_width, set prev_r and prev_prev_r, then goto continue
                if self.type_(r) == DELTA_NODE {
                    for k in 1..=6 {
                        self.cur_active_width[k] += self.mem[r + k as i32].sc(); // update_width
                    }
                    prev_prev_r = prev_r;
                    prev_r = r;
                    continue 'continue_;
                }
                // §835 If a line number class has ended, create new active
                // nodes for the best feasible breaks in that class; then
                // return if r=last_active, otherwise compute the new line_width
                l = self.line_number(r);
                if l > old_l {
                    // now we are no longer in the inner loop
                    if self.minimum_demerits < AWFUL_BAD
                        && (old_l != self.easy_line || r == LAST_ACTIVE)
                    {
                        // §836 Create new active nodes for the best feasible breaks just found
                        if no_break_yet {
                            // §837 Compute the values of break_width
                            no_break_yet = false;
                            for k in 1..=6 {
                                self.break_width[k] = self.background[k]; // set_break_width_to_background
                            }
                            s = self.cur_p;
                            if break_type > UNHYPHENATED && self.cur_p != NULL {
                                // §840 Compute the discretionary break_width values
                                t = self.replace_count(self.cur_p);
                                v = self.cur_p;
                                s = self.post_break(self.cur_p);
                                while t > 0 {
                                    t -= 1;
                                    v = self.link(v);
                                    // §841 Subtract the width of node v from break_width
                                    self.break_width[1] -= self.disc_piece_width(v, "disc1");
                                }
                                while s != NULL {
                                    // §842 Add the width of node s to break_width
                                    self.break_width[1] += self.disc_piece_width(s, "disc2");
                                    s = self.link(s);
                                }
                                self.break_width[1] += self.disc_width;
                                if self.post_break(self.cur_p) == NULL {
                                    s = self.link(v); // nodes may be discardable after the break
                                }
                            }
                            'done: while s != NULL {
                                if self.is_char_node(s) {
                                    break 'done;
                                }
                                match self.type_(s) {
                                    GLUE_NODE => {
                                        // §838 Subtract glue from break_width
                                        v = self.glue_ptr(s);
                                        self.break_width[1] -= self.width(v);
                                        self.break_width[(2 + self.stretch_order(v)) as usize] -=
                                            self.stretch(v);
                                        self.break_width[6] -= self.shrink(v);
                                    }
                                    PENALTY_NODE => {}
                                    MATH_NODE => self.break_width[1] -= self.width(s),
                                    KERN_NODE => {
                                        if self.subtype(s) != EXPLICIT {
                                            break 'done;
                                        } else {
                                            self.break_width[1] -= self.width(s);
                                        }
                                    }
                                    _ => break 'done,
                                }
                                s = self.link(s);
                            }
                        }
                        // §843 Insert a delta node to prepare for breaks at cur_p
                        if self.type_(prev_r) == DELTA_NODE {
                            // modify an existing delta node
                            for k in 1..=6 {
                                // convert_to_break_width
                                let w = self.mem[prev_r + k as i32].sc() - self.cur_active_width[k]
                                    + self.break_width[k];
                                self.mem[prev_r + k as i32].set_sc(w);
                            }
                        } else if prev_r == ACTIVE {
                            // no delta node needed at the beginning
                            for k in 1..=6 {
                                self.active_width[k] = self.break_width[k]; // store_break_width
                            }
                        } else {
                            q = self.get_node(DELTA_NODE_SIZE);
                            self.set_link(q, r);
                            self.set_type(q, DELTA_NODE);
                            self.set_subtype(q, 0); // the subtype is not used
                            for k in 1..=6 {
                                // new_delta_to_break_width
                                let w = self.break_width[k] - self.cur_active_width[k];
                                self.mem[q + k as i32].set_sc(w);
                            }
                            self.set_link(prev_r, q);
                            prev_prev_r = prev_r;
                            prev_r = q;
                        }
                        if self.adj_demerits().abs() >= AWFUL_BAD - self.minimum_demerits {
                            self.minimum_demerits = AWFUL_BAD - 1;
                        } else {
                            self.minimum_demerits += self.adj_demerits().abs();
                        }
                        fit_class = VERY_LOOSE_FIT;
                        while fit_class <= TIGHT_FIT {
                            let fc = fit_class as usize;
                            if self.minimal_demerits[fc] <= self.minimum_demerits {
                                // §845 Insert a new active node from best_place[fit_class] to cur_p
                                q = self.get_node(PASSIVE_NODE_SIZE);
                                self.set_link(q, self.passive);
                                self.passive = q;
                                self.set_cur_break(q, self.cur_p);
                                self.pass_number += 1;
                                self.set_serial(q, self.pass_number);
                                self.set_prev_break(q, self.best_place[fc]);
                                q = self.get_node(self.active_node_size);
                                self.set_break_node(q, self.passive);
                                self.set_line_number(q, self.best_pl_line[fc] + 1);
                                self.set_fitness(q, fit_class);
                                self.set_type(q, break_type);
                                self.set_total_demerits(q, self.minimal_demerits[fc]);
                                if self.do_last_line_fit {
                                    // §1586 Store additional data in the new
                                    // active node (etex.ch)
                                    self.set_active_short(q, self.best_pl_short[fc]);
                                    self.set_active_glue(q, self.best_pl_glue[fc]);
                                }
                                self.set_link(q, r);
                                self.set_link(prev_r, q);
                                prev_r = q;
                                if self.tracing_paragraphs() > 0 {
                                    // §846 Print a symbolic description of the new break node
                                    self.print_nl("@@");
                                    self.print_int(self.serial(self.passive));
                                    self.print(": line ");
                                    self.print_int(self.line_number(q) - 1);
                                    self.print_char(b'.' as i32);
                                    self.print_int(fit_class);
                                    if break_type == HYPHENATED {
                                        self.print_char(b'-' as i32);
                                    }
                                    self.print(" t=");
                                    self.print_int(self.total_demerits(q));
                                    if self.do_last_line_fit {
                                        // §1587 Print additional data in the
                                        // new active node (etex.ch)
                                        self.print(" s=");
                                        self.print_scaled(self.active_short(q));
                                        if self.cur_p == NULL {
                                            self.print(" a=");
                                        } else {
                                            self.print(" g=");
                                        }
                                        self.print_scaled(self.active_glue(q));
                                    }
                                    self.print(" -> @@");
                                    if self.prev_break(self.passive) == NULL {
                                        self.print_char(b'0' as i32);
                                    } else {
                                        self.print_int(self.serial(self.prev_break(self.passive)));
                                    }
                                }
                            }
                            self.minimal_demerits[fc] = AWFUL_BAD;
                            fit_class += 1;
                        }
                        self.minimum_demerits = AWFUL_BAD;
                        // §844 Insert a delta node to prepare for the next active node
                        if r != LAST_ACTIVE {
                            q = self.get_node(DELTA_NODE_SIZE);
                            self.set_link(q, r);
                            self.set_type(q, DELTA_NODE);
                            self.set_subtype(q, 0); // the subtype is not used
                            for k in 1..=6 {
                                // new_delta_from_break_width
                                let w = self.cur_active_width[k] - self.break_width[k];
                                self.mem[q + k as i32].set_sc(w);
                            }
                            self.set_link(prev_r, q);
                            prev_prev_r = prev_r;
                            prev_r = q;
                        }
                    }
                    if r == LAST_ACTIVE {
                        break 'exit;
                    }
                    // §850 Compute the new line width
                    if l > self.easy_line {
                        line_width = self.second_width;
                        old_l = MAX_HALFWORD - 1;
                    } else {
                        old_l = l;
                        if l > self.last_special_line {
                            line_width = self.second_width;
                        } else if self.par_shape_ptr() == NULL {
                            line_width = self.first_width;
                        } else {
                            line_width = self.mem[self.par_shape_ptr() + 2 * l].sc();
                        }
                    }
                }
                // §851 Consider the demerits for a line from r to cur_p;
                // deactivate node r if it should no longer be active; then
                // goto continue if a line from r to cur_p is infeasible,
                // otherwise record a new feasible break
                artificial_demerits = false;
                shortfall = line_width - self.cur_active_width[1]; // we're this much too short
                'found: {
                    if shortfall > 0 {
                        // §852 Set the value of b to the badness for stretching
                        // the line, and compute the corresponding fit_class
                        if self.cur_active_width[3] != 0
                            || self.cur_active_width[4] != 0
                            || self.cur_active_width[5] != 0
                        {
                            if self.do_last_line_fit {
                                // etex.ch
                                if self.cur_p == NULL {
                                    // the last line of a paragraph
                                    // §1581 Perform computations for last line
                                    // and goto found
                                    'not_found: {
                                        if self.active_short(r) == 0 || self.active_glue(r) <= 0 {
                                            // previous line was neither stretched nor
                                            // shrunk, or was infinitely bad
                                            break 'not_found;
                                        }
                                        if self.cur_active_width[3] != self.fill_width[0]
                                            || self.cur_active_width[4] != self.fill_width[1]
                                            || self.cur_active_width[5] != self.fill_width[2]
                                        {
                                            // infinite stretch of this line not
                                            // entirely due to par_fill_skip
                                            break 'not_found;
                                        }
                                        if self.active_short(r) > 0 {
                                            g = self.cur_active_width[2];
                                        } else {
                                            g = self.cur_active_width[6];
                                        }
                                        if g <= 0 {
                                            break 'not_found; // no finite stretch resp. no shrink
                                        }
                                        self.arith_error = false;
                                        g = self.fract(
                                            g,
                                            self.active_short(r),
                                            self.active_glue(r),
                                            MAX_DIMEN,
                                        );
                                        if self.last_line_fit() < 1000 {
                                            g = self.fract(
                                                g,
                                                self.last_line_fit(),
                                                1000,
                                                MAX_DIMEN,
                                            );
                                        }
                                        if self.arith_error {
                                            if self.active_short(r) > 0 {
                                                g = MAX_DIMEN;
                                            } else {
                                                g = -MAX_DIMEN;
                                            }
                                        }
                                        if g > 0 {
                                            // §1582 Set the value of b to the badness
                                            // of the last line for stretching,
                                            // compute the corresponding fit_class,
                                            // and goto found
                                            if g > shortfall {
                                                g = shortfall;
                                            }
                                            if g > 7230584 && self.cur_active_width[2] < 1663497 {
                                                b = INF_BAD;
                                                fit_class = VERY_LOOSE_FIT;
                                                break 'found;
                                            }
                                            b = self.badness(g, self.cur_active_width[2]);
                                            if b > 12 {
                                                if b > 99 {
                                                    fit_class = VERY_LOOSE_FIT;
                                                } else {
                                                    fit_class = LOOSE_FIT;
                                                }
                                            } else {
                                                fit_class = DECENT_FIT;
                                            }
                                            break 'found;
                                        } else if g < 0 {
                                            // §1583 Set the value of b to the badness
                                            // of the last line for shrinking,
                                            // compute the corresponding fit_class,
                                            // and goto found
                                            if -g > self.cur_active_width[6] {
                                                g = -self.cur_active_width[6];
                                            }
                                            b = self.badness(-g, self.cur_active_width[6]);
                                            if b > 12 {
                                                fit_class = TIGHT_FIT;
                                            } else {
                                                fit_class = DECENT_FIT;
                                            }
                                            break 'found;
                                        }
                                    }
                                    // not_found:
                                }
                                shortfall = 0;
                            }
                            b = 0;
                            fit_class = DECENT_FIT; // infinite stretch
                        } else {
                            'done1: {
                                if shortfall > 7230584 && self.cur_active_width[2] < 1663497 {
                                    b = INF_BAD;
                                    fit_class = VERY_LOOSE_FIT;
                                    break 'done1;
                                }
                                b = self.badness(shortfall, self.cur_active_width[2]);
                                if b > 12 {
                                    if b > 99 {
                                        fit_class = VERY_LOOSE_FIT;
                                    } else {
                                        fit_class = LOOSE_FIT;
                                    }
                                } else {
                                    fit_class = DECENT_FIT;
                                }
                            }
                        }
                    } else {
                        // §853 Set the value of b to the badness for shrinking
                        // the line, and compute the corresponding fit_class
                        if -shortfall > self.cur_active_width[6] {
                            b = INF_BAD + 1;
                        } else {
                            b = self.badness(-shortfall, self.cur_active_width[6]);
                        }
                        if b > 12 {
                            fit_class = TIGHT_FIT;
                        } else {
                            fit_class = DECENT_FIT;
                        }
                    }
                    if self.do_last_line_fit {
                        // §1584 Adjust the additional data for last line (etex.ch)
                        if self.cur_p == NULL {
                            shortfall = 0;
                        }
                        if shortfall > 0 {
                            g = self.cur_active_width[2];
                        } else if shortfall < 0 {
                            g = self.cur_active_width[6];
                        } else {
                            g = 0;
                        }
                    }
                }
                // found:
                'deactivate: {
                    if b > INF_BAD || pi == EJECT_PENALTY {
                        // §854 Prepare to deactivate node r, and goto
                        // deactivate unless there is a reason to consider
                        // lines of text from r to cur_p
                        if self.final_pass
                            && self.minimum_demerits == AWFUL_BAD
                            && self.link(r) == LAST_ACTIVE
                            && prev_r == ACTIVE
                        {
                            artificial_demerits = true; // set demerits zero, this break is forced
                        } else if b > self.threshold {
                            break 'deactivate;
                        }
                        node_r_stays_active = false;
                    } else {
                        prev_r = r;
                        if b > self.threshold {
                            continue 'continue_;
                        }
                        node_r_stays_active = true;
                    }
                    // §855 Record a new feasible break
                    if artificial_demerits {
                        d = 0;
                    } else {
                        // §859 Compute the demerits, d, from r to cur_p
                        d = self.line_penalty() + b;
                        if d.abs() >= 10000 {
                            d = 100000000;
                        } else {
                            d *= d;
                        }
                        if pi != 0 {
                            if pi > 0 {
                                d += pi * pi;
                            } else if pi > EJECT_PENALTY {
                                d -= pi * pi;
                            }
                        }
                        if break_type == HYPHENATED && self.type_(r) == HYPHENATED {
                            if self.cur_p != NULL {
                                d += self.double_hyphen_demerits();
                            } else {
                                d += self.final_hyphen_demerits();
                            }
                        }
                        if (fit_class - self.fitness(r)).abs() > 1 {
                            d += self.adj_demerits();
                        }
                    }
                    if self.tracing_paragraphs() > 0 {
                        // §856 Print a symbolic description of this feasible break
                        if self.printed_node != self.cur_p {
                            // §857 Print the list between printed_node and
                            // cur_p, then set printed_node:=cur_p
                            self.print_nl("");
                            if self.cur_p == NULL {
                                self.short_display(self.link(self.printed_node));
                            } else {
                                let save_link = self.link(self.cur_p);
                                self.set_link(self.cur_p, NULL);
                                self.print_nl("");
                                self.short_display(self.link(self.printed_node));
                                self.set_link(self.cur_p, save_link);
                            }
                            self.printed_node = self.cur_p;
                        }
                        self.print_nl("@");
                        if self.cur_p == NULL {
                            self.print_esc("par");
                        } else if self.type_(self.cur_p) != GLUE_NODE {
                            if self.type_(self.cur_p) == PENALTY_NODE {
                                self.print_esc("penalty");
                            } else if self.type_(self.cur_p) == DISC_NODE {
                                self.print_esc("discretionary");
                            } else if self.type_(self.cur_p) == KERN_NODE {
                                self.print_esc("kern");
                            } else {
                                self.print_esc("math");
                            }
                        }
                        self.print(" via @@");
                        if self.break_node(r) == NULL {
                            self.print_char(b'0' as i32);
                        } else {
                            self.print_int(self.serial(self.break_node(r)));
                        }
                        self.print(" b=");
                        if b > INF_BAD {
                            self.print_char(b'*' as i32);
                        } else {
                            self.print_int(b);
                        }
                        self.print(" p=");
                        self.print_int(pi);
                        self.print(" d=");
                        if artificial_demerits {
                            self.print_char(b'*' as i32);
                        } else {
                            self.print_int(d);
                        }
                    }
                    d += self.total_demerits(r); // this is the minimum total demerits from the beginning to cur_p via r
                    let fc = fit_class as usize;
                    if d <= self.minimal_demerits[fc] {
                        self.minimal_demerits[fc] = d;
                        self.best_place[fc] = self.break_node(r);
                        self.best_pl_line[fc] = l;
                        if self.do_last_line_fit {
                            // §1585 Store additional data for this feasible
                            // break (etex.ch)
                            self.best_pl_short[fc] = shortfall;
                            self.best_pl_glue[fc] = g;
                        }
                        if d < self.minimum_demerits {
                            self.minimum_demerits = d;
                        }
                    }
                    if node_r_stays_active {
                        continue 'continue_; // prev_r has been set to r
                    }
                }
                // deactivate: §860 Deactivate node r
                self.set_link(prev_r, self.link(r));
                self.free_node(r, self.active_node_size);
                if prev_r == ACTIVE {
                    // §861 Update the active widths, since the first active
                    // node has been deleted
                    r = self.link(ACTIVE);
                    if self.type_(r) == DELTA_NODE {
                        for k in 1..=6 {
                            self.active_width[k] += self.mem[r + k as i32].sc(); // update_active
                        }
                        for k in 1..=6 {
                            self.cur_active_width[k] = self.active_width[k]; // copy_to_cur_active
                        }
                        self.set_link(ACTIVE, self.link(r));
                        self.free_node(r, DELTA_NODE_SIZE);
                    }
                } else if self.type_(prev_r) == DELTA_NODE {
                    r = self.link(prev_r);
                    if r == LAST_ACTIVE {
                        for k in 1..=6 {
                            self.cur_active_width[k] -= self.mem[prev_r + k as i32].sc(); // downdate_width
                        }
                        self.set_link(prev_prev_r, LAST_ACTIVE);
                        self.free_node(prev_r, DELTA_NODE_SIZE);
                        prev_r = prev_prev_r;
                    } else if self.type_(r) == DELTA_NODE {
                        for k in 1..=6 {
                            self.cur_active_width[k] += self.mem[r + k as i32].sc(); // update_width
                        }
                        for k in 1..=6 {
                            // combine_two_deltas
                            let w = self.mem[prev_r + k as i32].sc() + self.mem[r + k as i32].sc();
                            self.mem[prev_r + k as i32].set_sc(w);
                        }
                        self.set_link(prev_r, self.link(r));
                        self.free_node(r, DELTA_NODE_SIZE);
                    }
                }
            }
        }
        // exit: §858 Update the value of printed_node for symbolic displays
        if self.cur_p == self.printed_node
            && self.cur_p != NULL
            && self.type_(self.cur_p) == DISC_NODE
        {
            t = self.replace_count(self.cur_p);
            while t > 0 {
                t -= 1;
                self.printed_node = self.link(self.printed_node);
            }
        }
    }
}
