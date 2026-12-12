//! [44] Breaking vertical lists into pages (tex.web §967–§979).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[
    "pruning",
    "vertbreak",
    "Infinite glue shrinkage found in box being split",
    "The box you are \\vsplitting contains some infinitely",
    "shrinkable glue, e.g., `\\vss' or `\\vskip 0pt minus 1fil'.",
    "Such glue doesn't belong there; but you can safely proceed,",
    "since the offensive shrinkability has been made finite.",
    "",
    " needs a ",
    "The box you are trying to split is an \\hbox.",
    "I can't split such a box, so I'll leave it alone.",
];

/// §974 `deplorable`: more than `inf_bad`, but less than `awful_bad`
pub const DEPLORABLE: i32 = 100000;

impl Globals {
    /// §968 `prune_page_top`: deletes the glue, kern and penalty nodes
    /// before the first box or rule of vlist `p` and puts a
    /// `split_top_skip` glue node in front of that box (§969).
    /// Used after a page break or `\vsplit` to adjust the top of the rest.
    /// etex.ch: when `s` is false the deleted nodes are destroyed,
    /// otherwise they are collected in a list starting at `split_disc`.
    /// Example: `glue, penalty, hbox(h=8pt)` with `split_top_skip=10pt`
    /// -> `glue(2pt), hbox`; with `s=true` `split_disc` gets `glue, penalty`.
    pub fn prune_page_top(&mut self, mut p: i32, s: bool) -> i32 {
        let mut prev_p = TEMP_HEAD; // lags one step behind `p`
        let mut q: i32; // temporary variables for list manipulation
        let mut r: i32 = NULL; // etex.ch: tail of the `split_disc` list
        self.set_link(TEMP_HEAD, p);
        while p != NULL {
            match self.type_(p) {
                HLIST_NODE | VLIST_NODE | RULE_NODE => {
                    // §969 Insert glue for `split_top_skip` and set `p:=null`
                    q = self.new_skip_param(SPLIT_TOP_SKIP_CODE);
                    self.set_link(prev_p, q);
                    self.set_link(q, p);
                    // now `temp_ptr=glue_ptr(q)`
                    if self.width(self.temp_ptr) > self.height(p) {
                        self.set_width(self.temp_ptr, self.width(self.temp_ptr) - self.height(p));
                    } else {
                        self.set_width(self.temp_ptr, 0);
                    }
                    p = NULL;
                }
                WHATSIT_NODE | MARK_NODE | INS_NODE => {
                    prev_p = p;
                    p = self.link(prev_p);
                }
                GLUE_NODE | KERN_NODE | PENALTY_NODE => {
                    q = p;
                    p = self.link(q);
                    self.set_link(q, NULL);
                    self.set_link(prev_p, p);
                    // etex.ch
                    if s {
                        if self.split_disc() == NULL {
                            self.set_split_disc(q);
                        } else {
                            self.set_link(r, q);
                        }
                        r = q;
                    } else {
                        self.flush_node_list(q);
                    }
                }
                _ => self.confusion("pruning"),
            }
        }
        self.link(TEMP_HEAD)
    }

    /// §970 `vert_break`: finds the optimum place to break vlist `p` so
    /// as to obtain a box of height `h` with maximum depth `d`; returns
    /// the break node, or `null` for the implicit `eject_penalty` at the
    /// end. Sets `best_height_plus_depth` (§971). Used by `\vsplit` and
    /// by the page builder when an insertion must be split.
    /// Example: two 10pt boxes, `h=12pt` -> the glue between them.
    pub fn vert_break(&mut self, mut p: i32, h: i32, d: i32) -> i32 {
        let mut prev_p: i32; // if `p` is a glue node, `type(prev_p)` decides a legal breakpoint
        let mut q: i32; // glue specification
        let mut r: i32; // glue specification
        let mut pi: i32; // penalty value
        let mut b: i32; // badness at a trial breakpoint
        let mut least_cost: i32; // the smallest badness plus penalties found so far
        // the most recent break that leads to `least_cost`; Pascal leaves it
        // undefined, but the first legal breakpoint always assigns it
        let mut best_place: i32 = NULL;
        let mut prev_dp: i32; // depth of previous box in the list
        let mut t: i32; // `type` of the node following a kern
        prev_p = p; // an initial glue node is not a legal breakpoint
        least_cost = AWFUL_BAD;
        // do_all_six(set_height_zero): active_height == active_width
        for k in 1..=6 {
            self.active_width[k] = 0;
        }
        prev_dp = 0;
        loop {
            // §972 If node `p` is a legal breakpoint, check if this break is
            // the best known, and `goto done` if `p` is null or if the
            // page-so-far is already too full to accept more stuff
            'not_found: {
                'update_heights: {
                    if p == NULL {
                        pi = EJECT_PENALTY;
                    } else {
                        // §973 Use node `p` to update the current height and
                        // depth measurements; if this node is not a legal
                        // breakpoint, `goto not_found` or `update_heights`,
                        // otherwise set `pi` to the associated penalty
                        match self.type_(p) {
                            HLIST_NODE | VLIST_NODE | RULE_NODE => {
                                // cur_height == active_height[1]
                                self.active_width[1] =
                                    self.active_width[1] + prev_dp + self.height(p);
                                prev_dp = self.depth(p);
                                break 'not_found;
                            }
                            // §1365 Process whatsit `p` in `vert_break` loop,
                            // `goto not_found`
                            WHATSIT_NODE => break 'not_found,
                            GLUE_NODE => {
                                if self.precedes_break(prev_p) {
                                    pi = 0;
                                } else {
                                    break 'update_heights;
                                }
                            }
                            KERN_NODE => {
                                if self.link(p) == NULL {
                                    t = PENALTY_NODE;
                                } else {
                                    t = self.type_(self.link(p));
                                }
                                if t == GLUE_NODE {
                                    pi = 0;
                                } else {
                                    break 'update_heights;
                                }
                            }
                            PENALTY_NODE => pi = self.penalty(p),
                            MARK_NODE | INS_NODE => break 'not_found,
                            _ => self.confusion("vertbreak"),
                        }
                    }
                    // §974 Check if node `p` is a new champion breakpoint; then
                    // `goto done` if `p` is a forced break or if the
                    // page-so-far is already too full
                    if pi < INF_PENALTY {
                        // §975 Compute the badness, `b`, using `awful_bad` if
                        // the box is too full
                        if self.active_width[1] < h {
                            if self.active_width[3] != 0
                                || self.active_width[4] != 0
                                || self.active_width[5] != 0
                            {
                                b = 0;
                            } else {
                                b = self.badness(h - self.active_width[1], self.active_width[2]);
                            }
                        } else if self.active_width[1] - h > self.active_width[6] {
                            b = AWFUL_BAD;
                        } else {
                            b = self.badness(self.active_width[1] - h, self.active_width[6]);
                        }
                        if b < AWFUL_BAD {
                            if pi <= EJECT_PENALTY {
                                b = pi;
                            } else if b < INF_BAD {
                                b = b + pi;
                            } else {
                                b = DEPLORABLE;
                            }
                        }
                        if b <= least_cost {
                            best_place = p;
                            least_cost = b;
                            self.best_height_plus_depth = self.active_width[1] + prev_dp;
                        }
                        if b == AWFUL_BAD || pi <= EJECT_PENALTY {
                            // done:
                            return best_place;
                        }
                    }
                    if self.type_(p) < GLUE_NODE || self.type_(p) > KERN_NODE {
                        break 'not_found;
                    }
                }
                // update_heights: §976 Update the current height and depth
                // measurements with respect to a glue or kern node `p`
                if self.type_(p) == KERN_NODE {
                    q = p;
                } else {
                    q = self.glue_ptr(p);
                    let k = (2 + self.stretch_order(q)) as usize;
                    self.active_width[k] = self.active_width[k] + self.stretch(q);
                    self.active_width[6] = self.active_width[6] + self.shrink(q);
                    if self.shrink_order(q) != NORMAL && self.shrink(q) != 0 {
                        self.print_err("Infinite glue shrinkage found in box being split");
                        self.help(&[
                            "The box you are \\vsplitting contains some infinitely",
                            "shrinkable glue, e.g., `\\vss' or `\\vskip 0pt minus 1fil'.",
                            "Such glue doesn't belong there; but you can safely proceed,",
                            "since the offensive shrinkability has been made finite.",
                        ]);
                        self.error();
                        r = self.new_spec(q);
                        self.set_shrink_order(r, NORMAL);
                        self.delete_glue_ref(q);
                        self.set_glue_ptr(p, r);
                        q = r;
                    }
                }
                self.active_width[1] = self.active_width[1] + prev_dp + self.width(q);
                prev_dp = 0;
            }
            // not_found:
            if prev_dp > d {
                self.active_width[1] = self.active_width[1] + prev_dp - d;
                prev_dp = d;
            }
            prev_p = p;
            p = self.link(prev_p);
        }
    }

    /// §977 (etex.ch) `vsplit`: extracts a page of height `h` from box `n`
    /// (`0..32767`); the remainder (pruned, §968) stays in box `n`, and the
    /// marks of the split-off part set `split_first_mark`/`split_bot_mark`
    /// (`\splitfirstmarks`/`\splitbotmarks` for nonzero classes).
    /// Implements `\vsplit n to h`.
    /// Example: `\vsplit0 to 12pt` on a vbox of two 10pt lines -> a vbox
    /// with the first line; box 0 keeps the second.
    pub fn vsplit(&mut self, n: i32, h: i32) -> i32 {
        let v: i32; // the box to be split
        let mut p: i32; // runs through the vlist
        let mut q: i32; // points to where the break occurs
        self.cur_val = n; // etex.ch: fetch_box(v)
        v = self.fetch_box();
        // etex.ch
        self.flush_node_list(self.split_disc());
        self.set_split_disc(NULL);
        if self.sa_mark() != NULL && self.do_marks(VSPLIT_INIT, 0, self.sa_mark()) {
            self.set_sa_mark(NULL);
        }
        // split_first_mark == cur_mark[split_first_mark_code], and likewise
        // split_bot_mark
        if self.cur_mark[SPLIT_FIRST_MARK_CODE as usize] != NULL {
            self.delete_token_ref(self.cur_mark[SPLIT_FIRST_MARK_CODE as usize]);
            self.cur_mark[SPLIT_FIRST_MARK_CODE as usize] = NULL;
            self.delete_token_ref(self.cur_mark[SPLIT_BOT_MARK_CODE as usize]);
            self.cur_mark[SPLIT_BOT_MARK_CODE as usize] = NULL;
        }
        // §978 Dispense with trivial cases of void or bad boxes
        if v == NULL {
            return NULL;
        }
        if self.type_(v) != VLIST_NODE {
            self.print_err("");
            self.print_esc("vsplit");
            self.print(" needs a ");
            self.print_esc("vbox");
            self.help(&[
                "The box you are trying to split is an \\hbox.",
                "I can't split such a box, so I'll leave it alone.",
            ]);
            self.error();
            return NULL;
        }
        q = self.vert_break(self.list_ptr(v), h, self.split_max_depth());
        // §979 Look at all the marks in nodes before the break, and set the
        // final link to `null` at the break
        p = self.list_ptr(v);
        if p == q {
            self.set_list_ptr(v, NULL);
        } else {
            loop {
                if self.type_(p) == MARK_NODE {
                    if self.mark_class(p) != 0 {
                        // §1562 (etex.ch) Update the current marks for vsplit
                        self.find_sa_element(MARK_VAL, self.mark_class(p), true);
                        if self.sa_split_first_mark(self.cur_ptr) == NULL {
                            self.set_sa_split_first_mark(self.cur_ptr, self.mark_ptr(p));
                            self.add_token_ref(self.mark_ptr(p));
                        } else {
                            self.delete_token_ref(self.sa_split_bot_mark(self.cur_ptr));
                        }
                        self.set_sa_split_bot_mark(self.cur_ptr, self.mark_ptr(p));
                        self.add_token_ref(self.mark_ptr(p));
                    } else if self.cur_mark[SPLIT_FIRST_MARK_CODE as usize] == NULL {
                        let m = self.mark_ptr(p);
                        self.cur_mark[SPLIT_FIRST_MARK_CODE as usize] = m;
                        self.cur_mark[SPLIT_BOT_MARK_CODE as usize] = m;
                        self.set_token_ref_count(m, self.token_ref_count(m) + 2);
                    } else {
                        self.delete_token_ref(self.cur_mark[SPLIT_BOT_MARK_CODE as usize]);
                        self.cur_mark[SPLIT_BOT_MARK_CODE as usize] = self.mark_ptr(p);
                        self.add_token_ref(self.cur_mark[SPLIT_BOT_MARK_CODE as usize]);
                    }
                }
                if self.link(p) == q {
                    self.set_link(p, NULL);
                    break; // goto done
                }
                p = self.link(p);
            }
        }
        // done:
        q = self.prune_page_top(q, self.saving_vdiscards() > 0); // etex.ch
        p = self.list_ptr(v);
        self.free_node(v, BOX_NODE_SIZE);
        if q != NULL {
            q = self.vpack(q, 0, ADDITIONAL); // vpack(q, natural)
        }
        self.change_box(q); // the `eq_level` of the box stays the same
        self.vpackage(p, h, EXACTLY, self.split_max_depth())
    }
}
