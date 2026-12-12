//! [37] Alignment (tex.web §768–§812).
//!
//! `\halign` and `\valign`: the alignment stack (§770–§772), the preamble
//! scanner (§774–§784), the row/column state machine driven from the
//! scanner and `main_control` (§785–§799), and the final setting of all
//! unset boxes (§800–§812).

// Locals are declared up front as in the Pascal `var` parts of
// `push_alignment`, `init_align`, `fin_align` etc., then assigned where the
// WEB text assigns them; clippy's late-init lint would reorder that.
#![allow(clippy::needless_late_init)]

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §770 `align_stack_node_size`: number of `mem` words to save alignment states
pub const ALIGN_STACK_NODE_SIZE: i32 = 5;
/// §780 `cr_code`: distinct from `span_code` and from any character
pub const CR_CODE: i32 = 257;
/// §780 `cr_cr_code`: this distinguishes .{crcr} from .{cr}
pub const CR_CR_CODE: i32 = CR_CODE + 1;
/// §780 `end_template_token`.
pub const END_TEMPLATE_TOKEN: i32 = CS_TOKEN_FLAG + FROZEN_END_TEMPLATE;
/// §780 `span_code`: distinct from any character
pub const SPAN_CODE: i32 = 256;
/// §797 `span_node_size`: number of `mem` words for a span node
pub const SPAN_NODE_SIZE: i32 = 2;

impl Globals {
    crate::mem_field!(
        /// §769 `u_part(#) == mem[#+height_offset].int`: pointer to the
        /// `<u_j>` token list of an alignrecord.
        /// Example: `u_part(cur_align)` -> head of the template before `#`.
        u_part, set_u_part, int, set_int, HEIGHT_OFFSET
    );
    crate::mem_field!(
        /// §769 `v_part(#) == mem[#+depth_offset].int`: pointer to the
        /// `<v_j>` token list of an alignrecord.
        /// Example: `v_part(cur_align)` -> template after `#`, ending in `\endtemplate`.
        v_part, set_v_part, int, set_int, DEPTH_OFFSET
    );
    crate::mem_field!(
        /// §769 `extra_info(#) == info(#+list_offset)`: info to remember
        /// during a template (the command that began the column, later the
        /// `cur_chr` that ended it).
        /// Example: after `init_col` with `\omit` -> `omit`.
        extra_info, set_extra_info, lh, set_lh, LIST_OFFSET
    );
}

impl Globals {
    /// §772 `push_alignment`: saves the seven alignment quantities in a new
    /// alignment stack node and starts a fresh adjustment list.
    /// Example: entering a nested `\halign` -> `align_ptr` points to the saved state.
    pub fn push_alignment(&mut self) {
        let p: i32; // the new alignment stack node
        p = self.get_node(ALIGN_STACK_NODE_SIZE);
        self.set_link(p, self.align_ptr);
        self.set_info(p, self.cur_align);
        self.set_llink(p, self.link(ALIGN_HEAD)); // preamble
        self.set_rlink(p, self.cur_span);
        self.mem[p + 2].set_int(self.cur_loop);
        self.mem[p + 3].set_int(self.align_state);
        self.set_info(p + 4, self.cur_head);
        self.set_link(p + 4, self.cur_tail);
        self.align_ptr = p;
        self.cur_head = self.get_avail();
    }

    /// §772 `pop_alignment`: restores the alignment state saved by
    /// `push_alignment` and frees the stack node.
    /// Example: end of a nested `\halign` -> the outer alignment state is back.
    pub fn pop_alignment(&mut self) {
        let p: i32; // the top alignment stack node
        self.free_avail(self.cur_head);
        p = self.align_ptr;
        self.cur_tail = self.link(p + 4);
        self.cur_head = self.info(p + 4);
        self.align_state = self.mem[p + 3].int();
        self.cur_loop = self.mem[p + 2].int();
        self.cur_span = self.rlink(p);
        self.set_link(ALIGN_HEAD, self.llink(p)); // preamble:=llink(p)
        self.cur_align = self.info(p);
        self.align_ptr = self.link(p);
        self.free_node(p, ALIGN_STACK_NODE_SIZE);
    }

    /// §774 `init_align`: called after `\halign` or `\valign`; scans the
    /// preamble into the preamble list and starts the first row.
    /// Example: `\halign{#\cr a\cr}` -> preamble `glue, alignrecord, glue`.
    pub fn init_align(&mut self) {
        let save_cs_ptr: i32; // `warning_index` value for error messages
        let mut p: i32; // for short-term temporary use
        save_cs_ptr = self.cur_cs; // \halign or \valign, usually
        self.push_alignment();
        self.align_state = -1000000; // enter a new alignment level
        // §776 Check for improper alignment in displayed math
        if self.cur_list.mode_field == MMODE
            && (self.cur_list.tail_field != self.cur_list.head_field
                || self.cur_list.aux_field.int() != NULL)
        {
            self.print_err("Improper ");
            self.print_esc("halign");
            self.print(" inside $$'s");
            self.help(&[
                "Displays can use special alignments (like \\eqalignno)",
                "only if nothing but the alignment itself is between $$'s.",
                "So I've deleted the formulas that preceded this alignment.",
            ]);
            self.error();
            self.flush_math();
        }
        self.push_nest(); // enter a new semantic level
        // §775 Change current mode to -vmode for \halign, -hmode for \valign
        if self.cur_list.mode_field == MMODE {
            self.cur_list.mode_field = -VMODE;
            let d = self.nest[self.nest_ptr - 2].aux_field.sc();
            self.cur_list.aux_field.set_sc(d); // prev_depth
        } else if self.cur_list.mode_field > 0 {
            self.cur_list.mode_field = -self.cur_list.mode_field;
        }
        self.scan_spec(ALIGN_GROUP, false);
        // §777 Scan the preamble and record it in the preamble list
        self.set_link(ALIGN_HEAD, NULL); // preamble:=null
        self.cur_align = ALIGN_HEAD;
        self.cur_loop = NULL;
        self.scanner_status = ALIGNING;
        self.warning_index = save_cs_ptr;
        self.align_state = -1000000; // at this point, cur_cmd=left_brace
        loop {
            // §778 Append the current tabskip glue to the preamble list
            let g = self.new_param_glue(TAB_SKIP_CODE);
            self.set_link(self.cur_align, g);
            self.cur_align = self.link(self.cur_align);
            if self.cur_cmd == CAR_RET {
                break; // \cr ends the preamble (goto done)
            }
            // §779 Scan preamble text until cur_cmd is tab_mark or car_ret,
            // looking for changes in the tabskip glue; append an alignrecord
            // to the preamble list
            // §783 Scan the template <u_j>, putting the resulting token list in hold_head
            p = HOLD_HEAD;
            self.set_link(p, NULL);
            loop {
                self.get_preamble_token();
                if self.cur_cmd == MAC_PARAM {
                    break; // goto done1
                }
                if self.cur_cmd <= CAR_RET
                    && self.cur_cmd >= TAB_MARK
                    && self.align_state == -1000000
                {
                    if p == HOLD_HEAD && self.cur_loop == NULL && self.cur_cmd == TAB_MARK {
                        self.cur_loop = self.cur_align;
                    } else {
                        self.print_err("Missing # inserted in alignment preamble");
                        self.help(&[
                            "There should be exactly one # between &'s, when an",
                            "\\halign or \\valign is being set up. In this case you had",
                            "none, so I've put one in; maybe that will work.",
                        ]);
                        self.back_error();
                        break; // goto done1
                    }
                } else if self.cur_cmd != SPACER || p != HOLD_HEAD {
                    let a = self.get_avail();
                    self.set_link(p, a);
                    p = self.link(p);
                    self.set_info(p, self.cur_tok);
                }
            }
            // done1:
            let b = self.new_null_box();
            self.set_link(self.cur_align, b);
            self.cur_align = self.link(self.cur_align); // a new alignrecord
            self.set_info(self.cur_align, END_SPAN);
            self.set_width(self.cur_align, NULL_FLAG);
            self.set_u_part(self.cur_align, self.link(HOLD_HEAD));
            // §784 Scan the template <v_j>, putting the resulting token list in hold_head
            p = HOLD_HEAD;
            self.set_link(p, NULL);
            loop {
                // continue:
                self.get_preamble_token();
                if self.cur_cmd <= CAR_RET
                    && self.cur_cmd >= TAB_MARK
                    && self.align_state == -1000000
                {
                    break; // goto done2
                }
                if self.cur_cmd == MAC_PARAM {
                    self.print_err("Only one # is allowed per tab");
                    self.help(&[
                        "There should be exactly one # between &'s, when an",
                        "\\halign or \\valign is being set up. In this case you had",
                        "more than one, so I'm ignoring all but the first.",
                    ]);
                    self.error();
                    continue; // goto continue
                }
                let a = self.get_avail();
                self.set_link(p, a);
                p = self.link(p);
                self.set_info(p, self.cur_tok);
            }
            // done2:
            let a = self.get_avail();
            self.set_link(p, a);
            p = self.link(p);
            self.set_info(p, END_TEMPLATE_TOKEN); // put \endtemplate at the end
            self.set_v_part(self.cur_align, self.link(HOLD_HEAD));
        }
        // done:
        self.scanner_status = NORMAL;
        self.new_save_level(ALIGN_GROUP);
        if self.every_cr() != NULL {
            self.begin_token_list(self.every_cr(), EVERY_CR_TEXT);
        }
        self.align_peek(); // look for \noalign or \omit
    }

    /// §782 `get_preamble_token`: `get_token`, except that `\span` expands
    /// the following token once and `\tabskip` assignments are performed.
    /// Example: `\tabskip=3pt u#` -> tabskip set, then returns `u`.
    pub fn get_preamble_token(&mut self) {
        'restart: loop {
            self.get_token();
            while self.cur_chr == SPAN_CODE && self.cur_cmd == TAB_MARK {
                self.get_token(); // this token will be expanded once
                if self.cur_cmd > MAX_COMMAND {
                    self.expand();
                    self.get_token();
                }
            }
            if self.cur_cmd == ENDV {
                self.fatal_error("(interwoven alignment preambles are not allowed)");
            }
            if self.cur_cmd == ASSIGN_GLUE && self.cur_chr == GLUE_BASE + TAB_SKIP_CODE {
                self.scan_optional_equals();
                self.scan_glue(GLUE_VAL);
                if self.global_defs() > 0 {
                    self.geq_define(GLUE_BASE + TAB_SKIP_CODE, GLUE_REF, self.cur_val);
                } else {
                    self.eq_define(GLUE_BASE + TAB_SKIP_CODE, GLUE_REF, self.cur_val);
                }
                continue 'restart;
            }
            break;
        }
    }

    /// §785 `align_peek`: after `\cr`, starts a `\noalign`, finishes the
    /// alignment at `}`, skips `\crcr`, or starts a new row.
    /// Example: `\cr\noalign{...}` -> enters `no_align_group`.
    pub fn align_peek(&mut self) {
        'restart: loop {
            self.align_state = 1000000;
            // §406 Get the next non-blank non-call token
            loop {
                self.get_x_token();
                if self.cur_cmd != SPACER {
                    break;
                }
            }
            if self.cur_cmd == NO_ALIGN {
                self.scan_left_brace();
                self.new_save_level(NO_ALIGN_GROUP);
                if self.cur_list.mode_field == -VMODE {
                    self.normal_paragraph();
                }
            } else if self.cur_cmd == RIGHT_BRACE {
                self.fin_align();
            } else if self.cur_cmd == CAR_RET && self.cur_chr == CR_CR_CODE {
                continue 'restart; // ignore \crcr
            } else {
                self.init_row(); // start a new row
                self.init_col(); // start a new column and replace what we peeked at
            }
            break;
        }
    }

    /// §786 `init_row`: starts a row — a new semantic level in the
    /// opposite restricted mode, beginning with the first tabskip glue.
    /// Example: in `\halign` (`-vmode`) -> `mode=-hmode`.
    pub fn init_row(&mut self) {
        self.push_nest();
        self.cur_list.mode_field = (-HMODE - VMODE) - self.cur_list.mode_field;
        if self.cur_list.mode_field == -HMODE {
            self.cur_list.aux_field.set_lh(0); // space_factor:=0
        } else {
            self.cur_list.aux_field.set_sc(0); // prev_depth:=0
        }
        let g = self.new_glue(self.glue_ptr(self.link(ALIGN_HEAD)));
        self.tail_append(g);
        self.set_subtype(self.cur_list.tail_field, TAB_SKIP_CODE + 1);
        self.cur_align = self.link(self.link(ALIGN_HEAD));
        self.cur_tail = self.cur_head;
        self.init_span(self.cur_align);
    }

    /// §787 `init_span`: starts a sequence of spanned columns beginning
    /// at alignrecord `p`, on a new semantic level.
    /// Example: `init_span(cur_align)` in `\halign` -> `space_factor=1000`.
    pub fn init_span(&mut self, p: i32) {
        self.push_nest();
        if self.cur_list.mode_field == -HMODE {
            self.cur_list.aux_field.set_lh(1000); // space_factor:=1000
        } else {
            self.cur_list.aux_field.set_sc(IGNORE_DEPTH); // prev_depth:=ignore_depth
            self.normal_paragraph();
        }
        self.cur_span = p;
    }

    /// §788 `init_col`: starts a column; feeds the `<u_j>` template unless
    /// the column began with `\omit`.
    /// Example: `\omit a&` -> `align_state=0`, no template inserted.
    pub fn init_col(&mut self) {
        self.set_extra_info(self.cur_align, self.cur_cmd);
        if self.cur_cmd == OMIT {
            self.align_state = 0;
        } else {
            self.back_input();
            self.begin_token_list(self.u_part(self.cur_align), U_TEMPLATE);
        } // now align_state=1000000
    }

    /// §791 `fin_col`: called when the `endv` of a `<v_j>` template comes
    /// through; packages the column and starts the next one. Returns
    /// `true` if a row as well as a column has been finished.
    /// Example: column ended by `&` -> `false`; ended by `\cr` -> `true`.
    pub fn fin_col(&mut self) -> bool {
        let mut p: i32; // the alignrecord after the current one
        let mut q: i32; // temporary pointer for list manipulation
        let mut r: i32; // temporary pointer for list manipulation
        let s: i32; // a new span node
        let u: i32; // a new unset box
        let w: i32; // natural width
        let mut o: i32; // order of infinity
        let mut n: i32; // span counter
        if self.cur_align == NULL {
            self.confusion("endv");
        }
        q = self.link(self.cur_align);
        if q == NULL {
            self.confusion("endv");
        }
        if self.align_state < 500000 {
            self.fatal_error("(interwoven alignment preambles are not allowed)");
        }
        p = self.link(q);
        // §792 If the preamble list has been traversed, check that the row has ended
        if p == NULL && self.extra_info(self.cur_align) < CR_CODE {
            if self.cur_loop != NULL {
                // §793 Lengthen the preamble periodically
                let b = self.new_null_box();
                self.set_link(q, b);
                p = self.link(q); // a new alignrecord
                self.set_info(p, END_SPAN);
                self.set_width(p, NULL_FLAG);
                self.cur_loop = self.link(self.cur_loop);
                // §794 Copy the templates from node cur_loop into node p
                q = HOLD_HEAD;
                r = self.u_part(self.cur_loop);
                while r != NULL {
                    let a = self.get_avail();
                    self.set_link(q, a);
                    q = self.link(q);
                    self.set_info(q, self.info(r));
                    r = self.link(r);
                }
                self.set_link(q, NULL);
                self.set_u_part(p, self.link(HOLD_HEAD));
                q = HOLD_HEAD;
                r = self.v_part(self.cur_loop);
                while r != NULL {
                    let a = self.get_avail();
                    self.set_link(q, a);
                    q = self.link(q);
                    self.set_info(q, self.info(r));
                    r = self.link(r);
                }
                self.set_link(q, NULL);
                self.set_v_part(p, self.link(HOLD_HEAD));
                self.cur_loop = self.link(self.cur_loop);
                let g = self.new_glue(self.glue_ptr(self.cur_loop));
                self.set_link(p, g);
                self.set_subtype(self.link(p), TAB_SKIP_CODE + 1);
            } else {
                self.print_err("Extra alignment tab has been changed to ");
                self.print_esc("cr");
                self.help(&[
                    "You have given more \\span or & marks than there were",
                    "in the preamble to the \\halign or \\valign now in progress.",
                    "So I'll assume that you meant to type \\cr instead.",
                ]);
                self.set_extra_info(self.cur_align, CR_CODE);
                self.error();
            }
        }
        if self.extra_info(self.cur_align) != SPAN_CODE {
            self.unsave();
            self.new_save_level(ALIGN_GROUP);
            // §796 Package an unset box for the current column and record its width
            if self.cur_list.mode_field == -HMODE {
                self.adjust_tail = self.cur_tail;
                u = self.hpack(self.link(self.cur_list.head_field), 0, ADDITIONAL);
                w = self.width(u);
                self.cur_tail = self.adjust_tail;
                self.adjust_tail = NULL;
            } else {
                u = self.vpackage(self.link(self.cur_list.head_field), 0, ADDITIONAL, 0);
                w = self.height(u);
            }
            n = MIN_QUARTERWORD; // this represents a span count of 1
            if self.cur_span != self.cur_align {
                // §798 Update width entry for spanned columns
                q = self.cur_span;
                loop {
                    n += 1;
                    q = self.link(self.link(q));
                    if q == self.cur_align {
                        break;
                    }
                }
                if n > MAX_QUARTERWORD {
                    self.confusion("256 spans"); // this can happen, but won't
                }
                q = self.cur_span;
                while self.link(self.info(q)) < n {
                    q = self.info(q);
                }
                if self.link(self.info(q)) > n {
                    s = self.get_node(SPAN_NODE_SIZE);
                    self.set_info(s, self.info(q));
                    self.set_link(s, n);
                    self.set_info(q, s);
                    self.set_width(s, w);
                } else if self.width(self.info(q)) < w {
                    self.set_width(self.info(q), w);
                }
            } else if w > self.width(self.cur_align) {
                self.set_width(self.cur_align, w);
            }
            self.set_type(u, UNSET_NODE);
            self.set_span_count(u, n);
            // §659 Determine the stretch order
            if self.total_stretch[FILLL as usize] != 0 {
                o = FILLL;
            } else if self.total_stretch[FILL as usize] != 0 {
                o = FILL;
            } else if self.total_stretch[FIL as usize] != 0 {
                o = FIL;
            } else {
                o = NORMAL;
            }
            self.set_glue_order(u, o);
            self.set_glue_stretch(u, self.total_stretch[o as usize]);
            // §665 Determine the shrink order
            if self.total_shrink[FILLL as usize] != 0 {
                o = FILLL;
            } else if self.total_shrink[FILL as usize] != 0 {
                o = FILL;
            } else if self.total_shrink[FIL as usize] != 0 {
                o = FIL;
            } else {
                o = NORMAL;
            }
            self.set_glue_sign(u, o);
            self.set_glue_shrink(u, self.total_shrink[o as usize]);
            self.pop_nest();
            self.set_link(self.cur_list.tail_field, u);
            self.cur_list.tail_field = u;
            // §795 Copy the tabskip glue between columns
            let g = self.new_glue(self.glue_ptr(self.link(self.cur_align)));
            self.tail_append(g);
            self.set_subtype(self.cur_list.tail_field, TAB_SKIP_CODE + 1);
            if self.extra_info(self.cur_align) >= CR_CODE {
                return true;
            }
            self.init_span(p);
        }
        self.align_state = 1000000;
        // §406 Get the next non-blank non-call token
        loop {
            self.get_x_token();
            if self.cur_cmd != SPACER {
                break;
            }
        }
        self.cur_align = p;
        self.init_col();
        false
    }

    /// §799 `fin_row`: at the end of a row, packages the row's columns
    /// into an unset box and appends it to the enclosing list.
    /// Example: `a&b\cr` in `\halign` -> one unset hbox appended to the vlist.
    pub fn fin_row(&mut self) {
        let p: i32; // the new unset box
        if self.cur_list.mode_field == -HMODE {
            p = self.hpack(self.link(self.cur_list.head_field), 0, ADDITIONAL);
            self.pop_nest();
            self.append_to_vlist(p);
            if self.cur_head != self.cur_tail {
                self.set_link(self.cur_list.tail_field, self.link(self.cur_head));
                self.cur_list.tail_field = self.cur_tail;
            }
        } else {
            p = self.vpackage(
                self.link(self.cur_list.head_field),
                0,
                ADDITIONAL,
                MAX_DIMEN,
            );
            self.pop_nest();
            self.set_link(self.cur_list.tail_field, p);
            self.cur_list.tail_field = p;
            self.cur_list.aux_field.set_lh(1000); // space_factor:=1000
        }
        self.set_type(p, UNSET_NODE);
        self.set_glue_stretch(p, 0);
        if self.every_cr() != NULL {
            self.begin_token_list(self.every_cr(), EVERY_CR_TEXT);
        }
        self.align_peek();
    } // note that glue_shrink(p)=0 since glue_shrink==shift_amount

    /// §800 `fin_align`: at the closing `}` of the alignment, computes the
    /// column widths, sets the glue in every unset box and appends the
    /// finished alignment to the enclosing list.
    /// Example: `\halign{#\cr a\cr bb\cr}` -> two hboxes of the width of `bb`.
    pub fn fin_align(&mut self) {
        let mut p: i32; // registers for the list operations
        let mut q: i32;
        let mut r: i32;
        let mut s: i32;
        let mut u: i32;
        let mut v: i32;
        let mut t: i32; // width of column
        let mut w: i32;
        let o: i32; // shift offset for unset boxes
        let mut n: i32; // matching span amount
        let rule_save: i32; // temporary storage for overfull_rule
        let aux_save: MemoryWord; // temporary storage for aux
        if self.cur_group != ALIGN_GROUP {
            self.confusion("align1");
        }
        self.unsave(); // that align_group was for individual entries
        if self.cur_group != ALIGN_GROUP {
            self.confusion("align0");
        }
        self.unsave(); // that align_group was for the whole alignment
        if self.nest[self.nest_ptr - 1].mode_field == MMODE {
            o = self.display_indent();
        } else {
            o = 0;
        }
        // §801 Go through the preamble list, determining the column widths
        // and changing the alignrecords to dummy unset boxes
        q = self.link(self.link(ALIGN_HEAD));
        loop {
            self.flush_list(self.u_part(q));
            self.flush_list(self.v_part(q));
            p = self.link(self.link(q));
            if self.width(q) == NULL_FLAG {
                // §802 Nullify width(q) and the tabskip glue following this column
                self.set_width(q, 0);
                r = self.link(q);
                s = self.glue_ptr(r);
                if s != ZERO_GLUE {
                    self.add_glue_ref(ZERO_GLUE);
                    self.delete_glue_ref(s);
                    self.set_glue_ptr(r, ZERO_GLUE);
                }
            }
            if self.info(q) != END_SPAN {
                // §803 Merge the widths in the span nodes of q with those of p,
                // destroying the span nodes of q
                t = self.width(q) + self.width(self.glue_ptr(self.link(q)));
                r = self.info(q);
                s = END_SPAN;
                self.set_info(s, p);
                n = MIN_QUARTERWORD + 1;
                loop {
                    self.set_width(r, self.width(r) - t);
                    u = self.info(r);
                    while self.link(r) > n {
                        s = self.info(s);
                        n = self.link(self.info(s)) + 1;
                    }
                    if self.link(r) < n {
                        self.set_info(r, self.info(s));
                        self.set_info(s, r);
                        self.set_link(r, self.link(r) - 1);
                        s = r;
                    } else {
                        if self.width(r) > self.width(self.info(s)) {
                            self.set_width(self.info(s), self.width(r));
                        }
                        self.free_node(r, SPAN_NODE_SIZE);
                    }
                    r = u;
                    if r == END_SPAN {
                        break;
                    }
                }
            }
            self.set_type(q, UNSET_NODE);
            self.set_span_count(q, MIN_QUARTERWORD);
            self.set_height(q, 0);
            self.set_depth(q, 0);
            self.set_glue_order(q, NORMAL);
            self.set_glue_sign(q, NORMAL);
            self.set_glue_stretch(q, 0);
            self.set_glue_shrink(q, 0);
            q = p;
            if q == NULL {
                break;
            }
        }
        // §804 Package the preamble list, to determine the actual tabskip
        // glue amounts, and let p point to this prototype box
        self.save_ptr -= 2;
        self.pack_begin_line = -self.cur_list.ml_field;
        if self.cur_list.mode_field == -VMODE {
            rule_save = self.overfull_rule();
            self.set_overfull_rule(0); // prevent rule from being packaged
            p = self.hpack(self.link(ALIGN_HEAD), self.saved(1), self.saved(0));
            self.set_overfull_rule(rule_save);
        } else {
            q = self.link(self.link(ALIGN_HEAD));
            loop {
                self.set_height(q, self.width(q));
                self.set_width(q, 0);
                q = self.link(self.link(q));
                if q == NULL {
                    break;
                }
            }
            p = self.vpackage(
                self.link(ALIGN_HEAD),
                self.saved(1),
                self.saved(0),
                MAX_DIMEN,
            );
            q = self.link(self.link(ALIGN_HEAD));
            loop {
                self.set_width(q, self.height(q));
                self.set_height(q, 0);
                q = self.link(self.link(q));
                if q == NULL {
                    break;
                }
            }
        }
        self.pack_begin_line = 0;
        // §805 Set the glue in all the unset boxes of the current list
        q = self.link(self.cur_list.head_field);
        s = self.cur_list.head_field;
        while q != NULL {
            if !self.is_char_node(q) {
                if self.type_(q) == UNSET_NODE {
                    // §807 Set the unset box q and the unset boxes in it
                    if self.cur_list.mode_field == -VMODE {
                        self.set_type(q, HLIST_NODE);
                        self.set_width(q, self.width(p));
                    } else {
                        self.set_type(q, VLIST_NODE);
                        self.set_height(q, self.height(p));
                    }
                    self.set_glue_order(q, self.glue_order(p));
                    self.set_glue_sign(q, self.glue_sign(p));
                    self.set_glue_set(q, self.glue_set(p));
                    self.set_shift_amount(q, o);
                    r = self.link(self.list_ptr(q));
                    s = self.link(self.list_ptr(p));
                    loop {
                        // §808 Set the glue in node r and change it from an unset node
                        n = self.span_count(r);
                        t = self.width(s);
                        w = t;
                        u = HOLD_HEAD;
                        while n > MIN_QUARTERWORD {
                            n -= 1;
                            // §809 Append tabskip glue and an empty box to list u,
                            // and update s and t as the prototype nodes are passed
                            s = self.link(s);
                            v = self.glue_ptr(s);
                            let g = self.new_glue(v);
                            self.set_link(u, g);
                            u = self.link(u);
                            self.set_subtype(u, TAB_SKIP_CODE + 1);
                            t += self.width(v);
                            if self.glue_sign(p) == STRETCHING {
                                if self.stretch_order(v) == self.glue_order(p) {
                                    t += round(float(self.glue_set(p)) * self.stretch(v) as f64);
                                }
                            } else if self.glue_sign(p) == SHRINKING {
                                if self.shrink_order(v) == self.glue_order(p) {
                                    t -= round(float(self.glue_set(p)) * self.shrink(v) as f64);
                                }
                            }
                            s = self.link(s);
                            let b = self.new_null_box();
                            self.set_link(u, b);
                            u = self.link(u);
                            t += self.width(s);
                            if self.cur_list.mode_field == -VMODE {
                                self.set_width(u, self.width(s));
                            } else {
                                self.set_type(u, VLIST_NODE);
                                self.set_height(u, self.width(s));
                            }
                        }
                        if self.cur_list.mode_field == -VMODE {
                            // §810 Make the unset node r into an hlist_node of
                            // width w, setting the glue as if the width were t
                            self.set_height(r, self.height(q));
                            self.set_depth(r, self.depth(q));
                            if t == self.width(r) {
                                self.set_glue_sign(r, NORMAL);
                                self.set_glue_order(r, NORMAL);
                                {
                                    let mut g = self.glue_set(r);
                                    set_glue_ratio_zero(&mut g);
                                    self.set_glue_set(r, g);
                                }
                            } else if t > self.width(r) {
                                self.set_glue_sign(r, STRETCHING);
                                if self.glue_stretch(r) == 0 {
                                    let mut g = self.glue_set(r);
                                    set_glue_ratio_zero(&mut g);
                                    self.set_glue_set(r, g);
                                } else {
                                    self.set_glue_set(
                                        r,
                                        unfloat(
                                            (t - self.width(r)) as f64
                                                / self.glue_stretch(r) as f64,
                                        ),
                                    );
                                }
                            } else {
                                self.set_glue_order(r, self.glue_sign(r));
                                self.set_glue_sign(r, SHRINKING);
                                if self.glue_shrink(r) == 0 {
                                    let mut g = self.glue_set(r);
                                    set_glue_ratio_zero(&mut g);
                                    self.set_glue_set(r, g);
                                } else if self.glue_order(r) == NORMAL
                                    && self.width(r) - t > self.glue_shrink(r)
                                {
                                    let mut g = self.glue_set(r);
                                    set_glue_ratio_one(&mut g);
                                    self.set_glue_set(r, g);
                                } else {
                                    self.set_glue_set(
                                        r,
                                        unfloat(
                                            (self.width(r) - t) as f64 / self.glue_shrink(r) as f64,
                                        ),
                                    );
                                }
                            }
                            self.set_width(r, w);
                            self.set_type(r, HLIST_NODE);
                        } else {
                            // §811 Make the unset node r into a vlist_node of
                            // height w, setting the glue as if the height were t
                            self.set_width(r, self.width(q));
                            if t == self.height(r) {
                                self.set_glue_sign(r, NORMAL);
                                self.set_glue_order(r, NORMAL);
                                {
                                    let mut g = self.glue_set(r);
                                    set_glue_ratio_zero(&mut g);
                                    self.set_glue_set(r, g);
                                }
                            } else if t > self.height(r) {
                                self.set_glue_sign(r, STRETCHING);
                                if self.glue_stretch(r) == 0 {
                                    let mut g = self.glue_set(r);
                                    set_glue_ratio_zero(&mut g);
                                    self.set_glue_set(r, g);
                                } else {
                                    self.set_glue_set(
                                        r,
                                        unfloat(
                                            (t - self.height(r)) as f64
                                                / self.glue_stretch(r) as f64,
                                        ),
                                    );
                                }
                            } else {
                                self.set_glue_order(r, self.glue_sign(r));
                                self.set_glue_sign(r, SHRINKING);
                                if self.glue_shrink(r) == 0 {
                                    let mut g = self.glue_set(r);
                                    set_glue_ratio_zero(&mut g);
                                    self.set_glue_set(r, g);
                                } else if self.glue_order(r) == NORMAL
                                    && self.height(r) - t > self.glue_shrink(r)
                                {
                                    let mut g = self.glue_set(r);
                                    set_glue_ratio_one(&mut g);
                                    self.set_glue_set(r, g);
                                } else {
                                    self.set_glue_set(
                                        r,
                                        unfloat(
                                            (self.height(r) - t) as f64
                                                / self.glue_shrink(r) as f64,
                                        ),
                                    );
                                }
                            }
                            self.set_height(r, w);
                            self.set_type(r, VLIST_NODE);
                        }
                        self.set_shift_amount(r, 0);
                        if u != HOLD_HEAD {
                            // append blank boxes to account for spanned nodes
                            self.set_link(u, self.link(r));
                            self.set_link(r, self.link(HOLD_HEAD));
                            r = u;
                        }
                        r = self.link(self.link(r));
                        s = self.link(self.link(s));
                        if r == NULL {
                            break;
                        }
                    }
                } else if self.type_(q) == RULE_NODE {
                    // §806 Make the running dimensions in rule q extend to the
                    // boundaries of the alignment
                    if self.is_running(self.width(q)) {
                        self.set_width(q, self.width(p));
                    }
                    if self.is_running(self.height(q)) {
                        self.set_height(q, self.height(p));
                    }
                    if self.is_running(self.depth(q)) {
                        self.set_depth(q, self.depth(p));
                    }
                    if o != 0 {
                        r = self.link(q);
                        self.set_link(q, NULL);
                        q = self.hpack(q, 0, ADDITIONAL);
                        self.set_shift_amount(q, o);
                        self.set_link(q, r);
                        self.set_link(s, q);
                    }
                }
            }
            s = q;
            q = self.link(q);
        }
        self.flush_node_list(p);
        self.pop_alignment();
        // §812 Insert the current list into its environment
        aux_save = self.cur_list.aux_field;
        p = self.link(self.cur_list.head_field);
        q = self.cur_list.tail_field;
        self.pop_nest();
        if self.cur_list.mode_field == MMODE {
            // §1206 Finish an alignment in a display
            self.do_assignments();
            if self.cur_cmd != MATH_SHIFT {
                // §1207 Pontificate about improper alignment in display
                self.print_err("Missing $$ inserted");
                self.help(&[
                    "Displays can use special alignments (like \\eqalignno)",
                    "only if nothing but the alignment itself is between $$'s.",
                ]);
                self.back_error();
            } else {
                // §1197 Check that another $ follows
                self.get_x_token();
                if self.cur_cmd != MATH_SHIFT {
                    self.print_err("Display math should end with $$");
                    self.help(&[
                        "The `$' that I just saw supposedly matches a previous `$$'.",
                        "So I shall assume that you typed `$$' both times.",
                    ]);
                    self.back_error();
                }
            }
            self.pop_nest();
            let g = self.new_penalty(self.pre_display_penalty());
            self.tail_append(g);
            let g = self.new_param_glue(ABOVE_DISPLAY_SKIP_CODE);
            self.tail_append(g);
            self.set_link(self.cur_list.tail_field, p);
            if p != NULL {
                self.cur_list.tail_field = q;
            }
            let g = self.new_penalty(self.post_display_penalty());
            self.tail_append(g);
            let g = self.new_param_glue(BELOW_DISPLAY_SKIP_CODE);
            self.tail_append(g);
            self.cur_list.aux_field.set_sc(aux_save.sc()); // prev_depth:=aux_save.sc
            self.resume_after_display();
        } else {
            self.cur_list.aux_field = aux_save;
            self.set_link(self.cur_list.tail_field, p);
            if p != NULL {
                self.cur_list.tail_field = q;
            }
            if self.cur_list.mode_field == VMODE {
                self.build_page();
            }
        }
    }
}
