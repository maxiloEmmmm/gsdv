//! [45] The page builder (tex.web §980–§1028).
//!
//! `page_goal`, `page_total`, `page_shrink` and `page_depth` (§982) are
//! `page_so_far[0]`, `[1]`, `[6]` and `[7]`; the marks `top_mark` …
//! `bot_mark` (§382) are `cur_mark[top_mark_code]` …; `contrib_tail` (§995)
//! is `nest[0].tail_field`. Each use is expanded in place with a comment.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[
    " plus ",
    "",
    "fil",
    "fill",
    "filll",
    " minus ",
    "%% goal height=",
    ", max depth=",
    "The following box has been deleted:",
    "Insertions can only be added to a vbox",
    "Tut tut: You're trying to \\insert into a",
    "\\box register that now contains an \\hbox.",
    "Proceed, and I'll discard its present contents.",
    "page",
    "Infinite glue shrinkage found on current page",
    "The page about to be output contains some infinitely",
    "shrinkable glue, e.g., `\\vss' or `\\vskip 0pt minus 1fil'.",
    "Such glue doesn't belong there; but you can safely proceed,",
    "since the offensive shrinkability has been made finite.",
    " t=",
    " g=",
    " b=",
    " p=",
    " c=",
    "Infinite glue shrinkage inserted from ",
    "The correction glue for page breaking with insertions",
    "must have finite shrinkability. But you may proceed,",
    "% split",
    " to ",
    "255 is not void",
    "You shouldn't use \\box255 except in \\output routines.",
    "Output loop---",
    " consecutive dead cycles",
    "I've concluded that your \\output is awry; it never does a",
    "\\shipout, so I'm shipping \\box255 out myself. Next time",
    "increase \\maxdeadcycles if you want me to be more patient!",
];

/// §980 `box_there`: `page_contents` when a box or rule has been contributed
pub const BOX_THERE: i32 = 2;
/// §980 `inserts_only`.
pub const INSERTS_ONLY: i32 = 1;
/// §981 `inserting`: an insertion class that has not yet overflowed
pub const INSERTING: i32 = 0;
/// §981 `page_ins_node_size`: number of words for a page insertion node
pub const PAGE_INS_NODE_SIZE: i32 = 4;
/// §981 `split_up`: an overflowed insertion class
pub const SPLIT_UP: i32 = 1;

impl Globals {
    crate::mem_field!(
        /// §981 `broken_ptr(#) == link(#+1)`: an insertion for this class
        /// will break here if anywhere.
        broken_ptr, set_broken_ptr, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §981 `broken_ins(#) == info(#+1)`: this insertion might break at
        /// `broken_ptr`.
        broken_ins, set_broken_ins, lh, set_lh, 1
    );
    crate::mem_field!(
        /// §981 `last_ins_ptr(#) == link(#+2)`: the most recent insertion
        /// for this `subtype`.
        last_ins_ptr, set_last_ins_ptr, rh, set_rh, 2
    );
    crate::mem_field!(
        /// §981 `best_ins_ptr(#) == info(#+2)`: the optimum most recent
        /// insertion.
        best_ins_ptr, set_best_ins_ptr, lh, set_lh, 2
    );
}

impl Globals {
    /// §985 `print_totals`: prints `page_total` and the nonzero stretch
    /// and shrink components of `page_so_far`. Used by `\tracingpages`
    /// and `\showlists`.
    /// Example: total 100pt, fil stretch 1pt -> `100.0 plus 1.0fil`.
    pub fn print_totals(&mut self) {
        self.print_scaled(self.page_so_far[1]); // page_total
        // print_plus(#)(s): if page_so_far[#]<>0 then print " plus ", value, s
        if self.page_so_far[2] != 0 {
            self.print(" plus ");
            self.print_scaled(self.page_so_far[2]);
            self.print("");
        }
        if self.page_so_far[3] != 0 {
            self.print(" plus ");
            self.print_scaled(self.page_so_far[3]);
            self.print("fil");
        }
        if self.page_so_far[4] != 0 {
            self.print(" plus ");
            self.print_scaled(self.page_so_far[4]);
            self.print("fill");
        }
        if self.page_so_far[5] != 0 {
            self.print(" plus ");
            self.print_scaled(self.page_so_far[5]);
            self.print("filll");
        }
        if self.page_so_far[6] != 0 {
            // page_shrink
            self.print(" minus ");
            self.print_scaled(self.page_so_far[6]);
        }
    }

    /// §987 `freeze_page_specs`: called when `page_contents` changes from
    /// `empty` to `s` (`inserts_only` or `box_there`); freezes `vsize` and
    /// `max_depth` into `page_goal` and `page_max_depth`.
    /// Example: `\vsize=600pt`, first box arrives -> `page_goal=600pt`.
    pub fn freeze_page_specs(&mut self, s: i32) {
        self.page_contents = s;
        self.page_so_far[0] = self.vsize(); // page_goal
        self.page_max_depth = self.max_depth();
        self.page_so_far[7] = 0; // page_depth
        // do_all_six(set_page_so_far_zero)
        for k in 1..=6 {
            self.page_so_far[k] = 0;
        }
        self.least_page_cost = AWFUL_BAD;
        // stat
        if self.tracing_pages() > 0 {
            self.begin_diagnostic();
            self.print_nl("%% goal height=");
            self.print_scaled(self.page_so_far[0]);
            self.print(", max depth=");
            self.print_scaled(self.page_max_depth);
            self.end_diagnostic(false);
        }
        // tats
    }

    /// §992 `box_error`: reports and flushes the unwanted contents of box
    /// `n` after the caller has set up `print_err` and help.
    /// Example: `\box255` not void at output -> box shown, then voided.
    pub fn box_error(&mut self, n: i32) {
        self.error();
        self.begin_diagnostic();
        self.print_nl("The following box has been deleted:");
        self.show_box(self.box_(n));
        self.end_diagnostic(true);
        self.flush_node_list(self.box_(n));
        self.set_box(n, NULL);
    }

    /// §993 `ensure_vbox`: guarantees that box register `n` does not
    /// contain an `\hbox` (insertions go into vboxes).
    /// Example: `\setbox100\hbox{} \insert100{}` -> error, box 100 voided.
    pub fn ensure_vbox(&mut self, n: i32) {
        let p: i32 = self.box_(n); // the box register contents
        if p != NULL {
            if self.type_(p) == HLIST_NODE {
                self.print_err("Insertions can only be added to a vbox");
                self.help(&[
                    "Tut tut: You're trying to \\insert into a",
                    "\\box register that now contains an \\hbox.",
                    "Proceed, and I'll discard its present contents.",
                ]);
                self.box_error(n);
            }
        }
    }

    /// §994 `build_page`: appends contributions to the current page,
    /// moving nodes from the contribution list until it is empty or a
    /// page break is found (then `fire_up`, §1012). Called in vertical
    /// mode after new material; followed by `goto big_switch`.
    /// Example: a paragraph's lines contributed -> on the current page.
    pub fn build_page(&mut self) {
        let mut p: i32; // the node being appended
        let mut q: i32; // nodes being examined
        let mut r: i32; // nodes being examined
        let mut b: i32; // badness of current page
        let mut c: i32; // cost of current page
        let mut pi: i32; // penalty to be added to the badness
        let mut n: i32; // insertion box number
        let mut delta: i32; // size used for insertion calculations
        let mut h: i32; // size used for insertion calculations
        let mut w: i32; // size used for insertion calculations
        if self.link(CONTRIB_HEAD) == NULL || self.output_active {
            return;
        }
        // repeat ... until link(contrib_head)=null
        loop {
            // continue: `goto continue` restarts the body without the test
            'continue_: loop {
                p = self.link(CONTRIB_HEAD);
                // §996 Update the values of `last_glue`, `last_penalty`, and
                // `last_kern`
                if self.last_glue != MAX_HALFWORD {
                    self.delete_glue_ref(self.last_glue);
                }
                self.last_penalty = 0;
                self.last_kern = 0;
                self.last_node_type = self.type_(p) + 1; // etex.ch
                if self.type_(p) == GLUE_NODE {
                    self.last_glue = self.glue_ptr(p);
                    self.add_glue_ref(self.last_glue);
                } else {
                    self.last_glue = MAX_HALFWORD;
                    if self.type_(p) == PENALTY_NODE {
                        self.last_penalty = self.penalty(p);
                    } else if self.type_(p) == KERN_NODE {
                        self.last_kern = self.width(p);
                    }
                }
                // §997 Move node `p` to the current page; if it is time for a
                // page break, put the nodes following the break back onto
                // the contribution list, and `return` to the user's output
                // routine if there is one
                'done: {
                    'done1: {
                        'contribute: {
                            'update_heights: {
                                // §1000 If the current page is empty and node
                                // `p` is to be deleted, `goto done1`; otherwise
                                // use node `p` to update the state of the
                                // current page; if this node is an insertion,
                                // `goto contribute`; otherwise if this node is
                                // not a legal breakpoint, `goto contribute` or
                                // `update_heights`; otherwise set `pi`
                                match self.type_(p) {
                                    HLIST_NODE | VLIST_NODE | RULE_NODE => {
                                        if self.page_contents < BOX_THERE {
                                            // §1001 Initialize the current page,
                                            // insert the `\topskip` glue ahead
                                            // of `p`, and `goto continue`
                                            if self.page_contents == EMPTY {
                                                self.freeze_page_specs(BOX_THERE);
                                            } else {
                                                self.page_contents = BOX_THERE;
                                            }
                                            q = self.new_skip_param(TOP_SKIP_CODE);
                                            // now `temp_ptr=glue_ptr(q)`
                                            if self.width(self.temp_ptr) > self.height(p) {
                                                self.set_width(
                                                    self.temp_ptr,
                                                    self.width(self.temp_ptr) - self.height(p),
                                                );
                                            } else {
                                                self.set_width(self.temp_ptr, 0);
                                            }
                                            self.set_link(q, p);
                                            self.set_link(CONTRIB_HEAD, q);
                                            continue 'continue_;
                                        } else {
                                            // §1002 Prepare to move a box or rule
                                            // node to the current page, then
                                            // `goto contribute`
                                            // page_total:=page_total+page_depth+height(p)
                                            self.page_so_far[1] = self.page_so_far[1]
                                                + self.page_so_far[7]
                                                + self.height(p);
                                            self.page_so_far[7] = self.depth(p); // page_depth
                                            break 'contribute;
                                        }
                                    }
                                    // §1364 Prepare to move whatsit `p` to the
                                    // current page, then `goto contribute`
                                    WHATSIT_NODE => break 'contribute,
                                    GLUE_NODE => {
                                        if self.page_contents < BOX_THERE {
                                            break 'done1;
                                        } else if self.precedes_break(self.page_tail) {
                                            pi = 0;
                                        } else {
                                            break 'update_heights;
                                        }
                                    }
                                    KERN_NODE => {
                                        if self.page_contents < BOX_THERE {
                                            break 'done1;
                                        } else if self.link(p) == NULL {
                                            return;
                                        } else if self.type_(self.link(p)) == GLUE_NODE {
                                            pi = 0;
                                        } else {
                                            break 'update_heights;
                                        }
                                    }
                                    PENALTY_NODE => {
                                        if self.page_contents < BOX_THERE {
                                            break 'done1;
                                        } else {
                                            pi = self.penalty(p);
                                        }
                                    }
                                    MARK_NODE => break 'contribute,
                                    INS_NODE => {
                                        // §1008 Append an insertion to the
                                        // current page and `goto contribute`
                                        if self.page_contents == EMPTY {
                                            self.freeze_page_specs(INSERTS_ONLY);
                                        }
                                        n = self.subtype(p);
                                        r = PAGE_INS_HEAD;
                                        while n >= self.subtype(self.link(r)) {
                                            r = self.link(r);
                                        }
                                        n = qo(n);
                                        if self.subtype(r) != qi(n) {
                                            // §1009 Create a page insertion node
                                            // with `subtype(r)=qi(n)`, and include
                                            // the glue correction for box `n` in
                                            // the current page state
                                            q = self.get_node(PAGE_INS_NODE_SIZE);
                                            self.set_link(q, self.link(r));
                                            self.set_link(r, q);
                                            r = q;
                                            self.set_subtype(r, qi(n));
                                            self.set_type(r, INSERTING);
                                            self.ensure_vbox(n);
                                            if self.box_(n) == NULL {
                                                self.set_height(r, 0);
                                            } else {
                                                self.set_height(
                                                    r,
                                                    self.height(self.box_(n))
                                                        + self.depth(self.box_(n)),
                                                );
                                            }
                                            self.set_best_ins_ptr(r, NULL);
                                            q = self.skip(n);
                                            if self.count(n) == 1000 {
                                                h = self.height(r);
                                            } else {
                                                h = self.x_over_n(self.height(r), 1000)
                                                    * self.count(n);
                                            }
                                            // page_goal:=page_goal-h-width(q)
                                            self.page_so_far[0] =
                                                self.page_so_far[0] - h - self.width(q);
                                            let k = (2 + self.stretch_order(q)) as usize;
                                            self.page_so_far[k] =
                                                self.page_so_far[k] + self.stretch(q);
                                            // page_shrink:=page_shrink+shrink(q)
                                            self.page_so_far[6] =
                                                self.page_so_far[6] + self.shrink(q);
                                            if self.shrink_order(q) != NORMAL && self.shrink(q) != 0
                                            {
                                                self.print_err(
                                                    "Infinite glue shrinkage inserted from ",
                                                );
                                                self.print_esc("skip");
                                                self.print_int(n);
                                                self.help(&[
                                                    "The correction glue for page breaking with insertions",
                                                    "must have finite shrinkability. But you may proceed,",
                                                    "since the offensive shrinkability has been made finite.",
                                                ]);
                                                self.error();
                                            }
                                        }
                                        if self.type_(r) == SPLIT_UP {
                                            self.insert_penalties =
                                                self.insert_penalties + self.float_cost(p);
                                        } else {
                                            self.set_last_ins_ptr(r, p);
                                            // this much room is left if we shrink
                                            // the maximum:
                                            // page_goal-page_total-page_depth+page_shrink
                                            delta = self.page_so_far[0]
                                                - self.page_so_far[1]
                                                - self.page_so_far[7]
                                                + self.page_so_far[6];
                                            if self.count(n) == 1000 {
                                                h = self.height(p);
                                            } else {
                                                // this much room is needed
                                                h = self.x_over_n(self.height(p), 1000)
                                                    * self.count(n);
                                            }
                                            if (h <= 0 || h <= delta)
                                                && self.height(p) + self.height(r) <= self.dimen(n)
                                            {
                                                // page_goal:=page_goal-h
                                                self.page_so_far[0] = self.page_so_far[0] - h;
                                                self.set_height(r, self.height(r) + self.height(p));
                                            } else {
                                                // §1010 Find the best way to split
                                                // the insertion, and change
                                                // `type(r)` to `split_up`
                                                if self.count(n) <= 0 {
                                                    w = MAX_DIMEN;
                                                } else {
                                                    // page_goal-page_total-page_depth
                                                    w = self.page_so_far[0]
                                                        - self.page_so_far[1]
                                                        - self.page_so_far[7];
                                                    if self.count(n) != 1000 {
                                                        w = self.x_over_n(w, self.count(n)) * 1000;
                                                    }
                                                }
                                                if w > self.dimen(n) - self.height(r) {
                                                    w = self.dimen(n) - self.height(r);
                                                }
                                                q = self.vert_break(
                                                    self.ins_ptr(p),
                                                    w,
                                                    self.depth(p),
                                                );
                                                self.set_height(
                                                    r,
                                                    self.height(r) + self.best_height_plus_depth,
                                                );
                                                // stat
                                                if self.tracing_pages() > 0 {
                                                    // §1011 Display the insertion
                                                    // split cost
                                                    self.begin_diagnostic();
                                                    self.print_nl("% split");
                                                    self.print_int(n);
                                                    self.print(" to ");
                                                    self.print_scaled(w);
                                                    self.print_char(b',' as i32);
                                                    self.print_scaled(self.best_height_plus_depth);
                                                    self.print(" p=");
                                                    if q == NULL {
                                                        self.print_int(EJECT_PENALTY);
                                                    } else if self.type_(q) == PENALTY_NODE {
                                                        self.print_int(self.penalty(q));
                                                    } else {
                                                        self.print_char(b'0' as i32);
                                                    }
                                                    self.end_diagnostic(false);
                                                }
                                                // tats
                                                if self.count(n) != 1000 {
                                                    self.best_height_plus_depth = self.x_over_n(
                                                        self.best_height_plus_depth,
                                                        1000,
                                                    ) * self.count(n);
                                                }
                                                // page_goal:=page_goal-best_height_plus_depth
                                                self.page_so_far[0] = self.page_so_far[0]
                                                    - self.best_height_plus_depth;
                                                self.set_type(r, SPLIT_UP);
                                                self.set_broken_ptr(r, q);
                                                self.set_broken_ins(r, p);
                                                if q == NULL {
                                                    self.insert_penalties =
                                                        self.insert_penalties + EJECT_PENALTY;
                                                } else if self.type_(q) == PENALTY_NODE {
                                                    self.insert_penalties =
                                                        self.insert_penalties + self.penalty(q);
                                                }
                                            }
                                        }
                                        break 'contribute;
                                    }
                                    _ => self.confusion("page"),
                                }
                                // §1005 Check if node `p` is a new champion
                                // breakpoint; then if it is time for a page
                                // break, prepare for output, and either fire up
                                // the user's output routine and `return` or ship
                                // out the page and `goto done`
                                if pi < INF_PENALTY {
                                    // §1007 Compute the badness, `b`, of the
                                    // current page, using `awful_bad` if the box
                                    // is too full (page_total vs. page_goal)
                                    if self.page_so_far[1] < self.page_so_far[0] {
                                        if self.page_so_far[3] != 0
                                            || self.page_so_far[4] != 0
                                            || self.page_so_far[5] != 0
                                        {
                                            b = 0;
                                        } else {
                                            b = self.badness(
                                                self.page_so_far[0] - self.page_so_far[1],
                                                self.page_so_far[2],
                                            );
                                        }
                                    } else if self.page_so_far[1] - self.page_so_far[0]
                                        > self.page_so_far[6]
                                    {
                                        b = AWFUL_BAD;
                                    } else {
                                        b = self.badness(
                                            self.page_so_far[1] - self.page_so_far[0],
                                            self.page_so_far[6],
                                        );
                                    }
                                    if b < AWFUL_BAD {
                                        if pi <= EJECT_PENALTY {
                                            c = pi;
                                        } else if b < INF_BAD {
                                            c = b + pi + self.insert_penalties;
                                        } else {
                                            c = DEPLORABLE;
                                        }
                                    } else {
                                        c = b;
                                    }
                                    if self.insert_penalties >= 10000 {
                                        c = AWFUL_BAD;
                                    }
                                    // stat
                                    if self.tracing_pages() > 0 {
                                        // §1006 Display the page break cost
                                        self.begin_diagnostic();
                                        self.print_nl("%");
                                        self.print(" t=");
                                        self.print_totals();
                                        self.print(" g=");
                                        self.print_scaled(self.page_so_far[0]);
                                        self.print(" b=");
                                        if b == AWFUL_BAD {
                                            self.print_char(b'*' as i32);
                                        } else {
                                            self.print_int(b);
                                        }
                                        self.print(" p=");
                                        self.print_int(pi);
                                        self.print(" c=");
                                        if c == AWFUL_BAD {
                                            self.print_char(b'*' as i32);
                                        } else {
                                            self.print_int(c);
                                        }
                                        if c <= self.least_page_cost {
                                            self.print_char(b'#' as i32);
                                        }
                                        self.end_diagnostic(false);
                                    }
                                    // tats
                                    if c <= self.least_page_cost {
                                        self.best_page_break = p;
                                        self.best_size = self.page_so_far[0];
                                        self.least_page_cost = c;
                                        r = self.link(PAGE_INS_HEAD);
                                        while r != PAGE_INS_HEAD {
                                            self.set_best_ins_ptr(r, self.last_ins_ptr(r));
                                            r = self.link(r);
                                        }
                                    }
                                    if c == AWFUL_BAD || pi <= EJECT_PENALTY {
                                        // output the current page at the best place
                                        self.fire_up(p);
                                        if self.output_active {
                                            return; // user's output routine will act
                                        }
                                        // the page has been shipped out by
                                        // default output routine
                                        break 'done;
                                    }
                                }
                                if self.type_(p) < GLUE_NODE || self.type_(p) > KERN_NODE {
                                    break 'contribute;
                                }
                            }
                            // update_heights: §1004 Update the current page
                            // measurements with respect to the glue or kern
                            // specified by node `p`
                            if self.type_(p) == KERN_NODE {
                                q = p;
                            } else {
                                q = self.glue_ptr(p);
                                let k = (2 + self.stretch_order(q)) as usize;
                                self.page_so_far[k] = self.page_so_far[k] + self.stretch(q);
                                // page_shrink:=page_shrink+shrink(q)
                                self.page_so_far[6] = self.page_so_far[6] + self.shrink(q);
                                if self.shrink_order(q) != NORMAL && self.shrink(q) != 0 {
                                    self.print_err("Infinite glue shrinkage found on current page");
                                    self.help(&[
                                        "The page about to be output contains some infinitely",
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
                            // page_total:=page_total+page_depth+width(q); page_depth:=0
                            self.page_so_far[1] =
                                self.page_so_far[1] + self.page_so_far[7] + self.width(q);
                            self.page_so_far[7] = 0;
                        }
                        // contribute: §1003 Make sure that `page_max_depth` is
                        // not exceeded
                        if self.page_so_far[7] > self.page_max_depth {
                            self.page_so_far[1] =
                                self.page_so_far[1] + self.page_so_far[7] - self.page_max_depth;
                            self.page_so_far[7] = self.page_max_depth;
                        }
                        // §998 Link node `p` into the current page and `goto done`
                        self.set_link(self.page_tail, p);
                        self.page_tail = p;
                        self.set_link(CONTRIB_HEAD, self.link(p));
                        self.set_link(p, NULL);
                        break 'done;
                    }
                    // done1: §999 Recycle node `p`
                    self.set_link(CONTRIB_HEAD, self.link(p));
                    self.set_link(p, NULL);
                    // etex.ch
                    if self.saving_vdiscards() > 0 {
                        if self.page_disc() == NULL {
                            self.set_page_disc(p);
                        } else {
                            self.set_link(self.tail_page_disc(), p);
                        }
                        self.set_tail_page_disc(p);
                    } else {
                        self.flush_node_list(p);
                    }
                }
                // done:
                break 'continue_;
            }
            if self.link(CONTRIB_HEAD) == NULL {
                break;
            }
        }
        // §995 Make the contribution list empty by setting its tail to
        // `contrib_head`
        if self.nest_ptr == 0 {
            self.cur_list.tail_field = CONTRIB_HEAD; // vertical mode: tail
        } else {
            self.nest[0].tail_field = CONTRIB_HEAD; // other modes: contrib_tail
        }
    }

    /// §1012 `fire_up`: outputs the current page at `best_page_break`:
    /// puts it into box 255, distributes insertions, sets the marks, and
    /// fires the user's `\output` (or ships the page out by default).
    /// `c` is the node being contributed when output was forced.
    /// Example: page full, `\output={\shipout\box255}` -> output routine
    /// starts with box 255 holding the page.
    pub fn fire_up(&mut self, c: i32) {
        let mut p: i32; // nodes being examined and/or changed
        let mut q: i32; // nodes being examined and/or changed
        let mut r: i32; // nodes being examined and/or changed
        let mut s: i32; // nodes being examined and/or changed
        let mut prev_p: i32; // predecessor of `p`
        let mut n: i32; // insertion box number
        let mut wait: bool; // should the present insertion be held over?
        let save_vbadness: i32; // saved value of `vbadness`
        let save_vfuzz: i32; // saved value of `vfuzz`
        let save_split_top_skip: i32; // saved value of `split_top_skip`
        // §1013 Set the value of `output_penalty`
        if self.type_(self.best_page_break) == PENALTY_NODE {
            self.geq_word_define(
                INT_BASE + OUTPUT_PENALTY_CODE,
                self.penalty(self.best_page_break),
            );
            self.set_penalty(self.best_page_break, INF_PENALTY);
        } else {
            self.geq_word_define(INT_BASE + OUTPUT_PENALTY_CODE, INF_PENALTY);
        }
        // etex.ch
        if self.sa_mark() != NULL && self.do_marks(FIRE_UP_INIT, 0, self.sa_mark()) {
            self.set_sa_mark(NULL);
        }
        // bot_mark, top_mark, first_mark == cur_mark[..._code]
        if self.cur_mark[BOT_MARK_CODE as usize] != NULL {
            if self.cur_mark[TOP_MARK_CODE as usize] != NULL {
                self.delete_token_ref(self.cur_mark[TOP_MARK_CODE as usize]);
            }
            self.cur_mark[TOP_MARK_CODE as usize] = self.cur_mark[BOT_MARK_CODE as usize];
            self.add_token_ref(self.cur_mark[TOP_MARK_CODE as usize]);
            self.delete_token_ref(self.cur_mark[FIRST_MARK_CODE as usize]);
            self.cur_mark[FIRST_MARK_CODE as usize] = NULL;
        }
        // §1014 Put the optimal current page into box 255, update
        // `first_mark` and `bot_mark`, append insertions to their boxes, and
        // put the remaining nodes back on the contribution list
        if c == self.best_page_break {
            self.best_page_break = NULL; // `c` not yet linked in
        }
        // §1015 Ensure that box 255 is empty before output
        if self.box_(255) != NULL {
            self.print_err("");
            self.print_esc("box");
            self.print("255 is not void");
            self.help(&[
                "You shouldn't use \\box255 except in \\output routines.",
                "Proceed, and I'll discard its present contents.",
            ]);
            self.box_error(255);
        }
        self.insert_penalties = 0; // this will count the number of insertions held over
        save_split_top_skip = self.split_top_skip();
        if self.holding_inserts() <= 0 {
            // §1018 Prepare all the boxes involved in insertions to act as
            // queues
            r = self.link(PAGE_INS_HEAD);
            while r != PAGE_INS_HEAD {
                if self.best_ins_ptr(r) != NULL {
                    n = qo(self.subtype(r));
                    self.ensure_vbox(n);
                    if self.box_(n) == NULL {
                        let b = self.new_null_box();
                        self.set_box(n, b);
                    }
                    p = self.box_(n) + LIST_OFFSET;
                    while self.link(p) != NULL {
                        p = self.link(p);
                    }
                    self.set_last_ins_ptr(r, p);
                }
                r = self.link(r);
            }
        }
        q = HOLD_HEAD;
        self.set_link(q, NULL);
        prev_p = PAGE_HEAD;
        p = self.link(prev_p);
        while p != self.best_page_break {
            if self.type_(p) == INS_NODE {
                if self.holding_inserts() <= 0 {
                    // §1020 Either insert the material specified by node `p`
                    // into the appropriate box, or hold it for the next page;
                    // also delete node `p` from the current page
                    r = self.link(PAGE_INS_HEAD);
                    while self.subtype(r) != self.subtype(p) {
                        r = self.link(r);
                    }
                    if self.best_ins_ptr(r) == NULL {
                        wait = true;
                    } else {
                        wait = false;
                        s = self.last_ins_ptr(r);
                        self.set_link(s, self.ins_ptr(p));
                        if self.best_ins_ptr(r) == p {
                            // §1021 Wrap up the box specified by node `r`,
                            // splitting node `p` if called for; set
                            // `wait:=true` if node `p` holds a remainder
                            // after splitting
                            if self.type_(r) == SPLIT_UP {
                                if self.broken_ins(r) == p && self.broken_ptr(r) != NULL {
                                    while self.link(s) != self.broken_ptr(r) {
                                        s = self.link(s);
                                    }
                                    self.set_link(s, NULL);
                                    self.set_split_top_skip(self.split_top_ptr(p));
                                    let t = self.prune_page_top(self.broken_ptr(r), false); // etex.ch
                                    self.set_ins_ptr(p, t);
                                    if self.ins_ptr(p) != NULL {
                                        // vpack(ins_ptr(p), natural)
                                        self.temp_ptr = self.vpack(self.ins_ptr(p), 0, ADDITIONAL);
                                        self.set_height(
                                            p,
                                            self.height(self.temp_ptr) + self.depth(self.temp_ptr),
                                        );
                                        self.free_node(self.temp_ptr, BOX_NODE_SIZE);
                                        wait = true;
                                    }
                                }
                            }
                            self.set_best_ins_ptr(r, NULL);
                            n = qo(self.subtype(r));
                            self.temp_ptr = self.list_ptr(self.box_(n));
                            self.free_node(self.box_(n), BOX_NODE_SIZE);
                            // vpack(temp_ptr, natural)
                            let b = self.vpack(self.temp_ptr, 0, ADDITIONAL);
                            self.set_box(n, b);
                        } else {
                            while self.link(s) != NULL {
                                s = self.link(s);
                            }
                            self.set_last_ins_ptr(r, s);
                        }
                    }
                    // §1022 Either append the insertion node `p` after node
                    // `q`, and remove it from the current page, or delete
                    // `node(p)`
                    self.set_link(prev_p, self.link(p));
                    self.set_link(p, NULL);
                    if wait {
                        self.set_link(q, p);
                        q = p;
                        self.insert_penalties += 1;
                    } else {
                        self.delete_glue_ref(self.split_top_ptr(p));
                        self.free_node(p, INS_NODE_SIZE);
                    }
                    p = prev_p;
                }
            } else if self.type_(p) == MARK_NODE {
                if self.mark_class(p) != 0 {
                    // §1565 (etex.ch) Update the current marks for fire_up
                    self.find_sa_element(MARK_VAL, self.mark_class(p), true);
                    if self.sa_first_mark(self.cur_ptr) == NULL {
                        self.set_sa_first_mark(self.cur_ptr, self.mark_ptr(p));
                        self.add_token_ref(self.mark_ptr(p));
                    }
                    if self.sa_bot_mark(self.cur_ptr) != NULL {
                        self.delete_token_ref(self.sa_bot_mark(self.cur_ptr));
                    }
                    self.set_sa_bot_mark(self.cur_ptr, self.mark_ptr(p));
                    self.add_token_ref(self.mark_ptr(p));
                } else {
                    // §1016 Update the values of `first_mark` and `bot_mark`
                    if self.cur_mark[FIRST_MARK_CODE as usize] == NULL {
                        self.cur_mark[FIRST_MARK_CODE as usize] = self.mark_ptr(p);
                        self.add_token_ref(self.cur_mark[FIRST_MARK_CODE as usize]);
                    }
                    if self.cur_mark[BOT_MARK_CODE as usize] != NULL {
                        self.delete_token_ref(self.cur_mark[BOT_MARK_CODE as usize]);
                    }
                    self.cur_mark[BOT_MARK_CODE as usize] = self.mark_ptr(p);
                    self.add_token_ref(self.cur_mark[BOT_MARK_CODE as usize]);
                }
            }
            prev_p = p;
            p = self.link(prev_p);
        }
        self.set_split_top_skip(save_split_top_skip);
        // §1017 Break the current page at node `p`, put it in box 255, and
        // put the remaining nodes on the contribution list
        if p != NULL {
            if self.link(CONTRIB_HEAD) == NULL {
                if self.nest_ptr == 0 {
                    self.cur_list.tail_field = self.page_tail; // tail
                } else {
                    self.nest[0].tail_field = self.page_tail; // contrib_tail
                }
            }
            self.set_link(self.page_tail, self.link(CONTRIB_HEAD));
            self.set_link(CONTRIB_HEAD, p);
            self.set_link(prev_p, NULL);
        }
        save_vbadness = self.vbadness();
        self.set_vbadness(INF_BAD);
        save_vfuzz = self.vfuzz();
        self.set_vfuzz(MAX_DIMEN); // inhibit error messages
        let b = self.vpackage(
            self.link(PAGE_HEAD),
            self.best_size,
            EXACTLY,
            self.page_max_depth,
        );
        self.set_box(255, b);
        self.set_vbadness(save_vbadness);
        self.set_vfuzz(save_vfuzz);
        if self.last_glue != MAX_HALFWORD {
            self.delete_glue_ref(self.last_glue);
        }
        // §991 Start a new current page; this sets `last_glue:=max_halfword`
        self.page_contents = EMPTY;
        self.page_tail = PAGE_HEAD;
        self.set_link(PAGE_HEAD, NULL);
        self.last_glue = MAX_HALFWORD;
        self.last_penalty = 0;
        self.last_kern = 0;
        self.last_node_type = -1; // etex.ch
        self.page_so_far[7] = 0; // page_depth
        self.page_max_depth = 0;
        if q != HOLD_HEAD {
            self.set_link(PAGE_HEAD, self.link(HOLD_HEAD));
            self.page_tail = q;
        }
        // §1019 Delete the page-insertion nodes
        r = self.link(PAGE_INS_HEAD);
        while r != PAGE_INS_HEAD {
            q = self.link(r);
            self.free_node(r, PAGE_INS_NODE_SIZE);
            r = q;
        }
        self.set_link(PAGE_INS_HEAD, PAGE_INS_HEAD);
        // etex.ch
        if self.sa_mark() != NULL && self.do_marks(FIRE_UP_DONE, 0, self.sa_mark()) {
            self.set_sa_mark(NULL);
        }
        if self.cur_mark[TOP_MARK_CODE as usize] != NULL
            && self.cur_mark[FIRST_MARK_CODE as usize] == NULL
        {
            self.cur_mark[FIRST_MARK_CODE as usize] = self.cur_mark[TOP_MARK_CODE as usize];
            self.add_token_ref(self.cur_mark[TOP_MARK_CODE as usize]);
        }
        if self.output_routine() != NULL {
            if self.dead_cycles >= self.max_dead_cycles() {
                // §1024 Explain that too many dead cycles have occurred in a
                // row
                self.print_err("Output loop---");
                self.print_int(self.dead_cycles);
                self.print(" consecutive dead cycles");
                self.help(&[
                    "I've concluded that your \\output is awry; it never does a",
                    "\\shipout, so I'm shipping \\box255 out myself. Next time",
                    "increase \\maxdeadcycles if you want me to be more patient!",
                ]);
                self.error();
            } else {
                // §1025 Fire up the user's output routine and `return`
                self.output_active = true;
                self.dead_cycles += 1;
                self.push_nest();
                self.cur_list.mode_field = -VMODE; // mode
                self.cur_list.aux_field.set_sc(IGNORE_DEPTH); // prev_depth
                self.cur_list.ml_field = -self.line; // mode_line
                self.begin_token_list(self.output_routine(), OUTPUT_TEXT);
                self.new_save_level(OUTPUT_GROUP);
                self.normal_paragraph();
                self.scan_left_brace();
                return;
            }
        }
        // §1023 Perform the default output routine
        if self.link(PAGE_HEAD) != NULL {
            if self.link(CONTRIB_HEAD) == NULL {
                if self.nest_ptr == 0 {
                    self.cur_list.tail_field = self.page_tail; // tail
                } else {
                    self.nest[0].tail_field = self.page_tail; // contrib_tail
                }
            } else {
                self.set_link(self.page_tail, self.link(CONTRIB_HEAD));
            }
            self.set_link(CONTRIB_HEAD, self.link(PAGE_HEAD));
            self.set_link(PAGE_HEAD, NULL);
            self.page_tail = PAGE_HEAD;
        }
        self.flush_node_list(self.page_disc()); // etex.ch
        self.set_page_disc(NULL);
        self.ship_out(self.box_(255));
        self.set_box(255, NULL);
    }
}
