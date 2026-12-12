//! [39] Breaking paragraphs into lines, continued (tex.web §862–§890).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    crate::mem_field!(
        /// §877 `next_break == prev_break`: new name for `prev_break` after
        /// links are reversed.
        next_break, set_next_break, lh, set_lh, 1
    );

    /// §877 `post_line_break`: once the best breakpoints are known
    /// (`best_bet`), justifies each line to its width, appends the line
    /// boxes and interline penalties to the vertical list, and updates
    /// `prev_graf`. etex.ch: `d` is true for a partial paragraph before a
    /// display (the display widow penalties apply to its last line).
    /// Example: breaks after "a" and at the end of "a b" -> two boxes,
    /// `prev_graf += 2`.
    pub fn post_line_break(&mut self, d: bool) {
        let mut q: i32; // temporary registers for list manipulation
        let mut r: i32;
        let mut s: i32;
        let mut disc_break: bool; // was the current break at a discretionary node?
        let mut post_disc_break: bool; // and did it have a nonempty post-break part?
        let mut t: i32; // used for replacement counts in discretionary nodes
        let mut pen: i32; // use when calculating penalties between lines
        let mut cur_line: i32; // the current line number being justified
        let mut lr_ptr: i32 = self.cur_list.etex_aux_field; // etex.ch: local stack of LR codes, LR_ptr:=LR_save

        // §878 Reverse the links of the relevant passive nodes, setting
        // cur_p to the first breakpoint
        q = self.break_node(self.best_bet);
        self.cur_p = NULL;
        loop {
            r = q;
            q = self.prev_break(q);
            self.set_next_break(r, self.cur_p);
            self.cur_p = r;
            if q == NULL {
                break;
            }
        }
        cur_line = self.cur_list.pg_field + 1;
        loop {
            // §880 Justify the line ending at breakpoint cur_p, and append
            // it to the current vertical list, together with associated
            // penalties and other insertions
            if self.texxet_en() {
                // §1438 Insert LR nodes at the beginning of the current line and
                // adjust the LR stack based on LR nodes in this line
                q = self.link(TEMP_HEAD);
                if lr_ptr != NULL {
                    self.temp_ptr = lr_ptr;
                    r = q;
                    loop {
                        s = self.new_math(0, begin_lr_type(self.info(self.temp_ptr)));
                        self.set_link(s, r);
                        r = s;
                        self.temp_ptr = self.link(self.temp_ptr);
                        if self.temp_ptr == NULL {
                            break;
                        }
                    }
                    self.set_link(TEMP_HEAD, r);
                }
                while q != self.cur_break(self.cur_p) {
                    if !self.is_char_node(q) && self.type_(q) == MATH_NODE {
                        self.adjust_lr_post_line_break(&mut lr_ptr, q); // §1439
                    }
                    q = self.link(q);
                }
            }

            // §881 Modify the end of the line to reflect the nature of the
            // break and to include \rightskip; also set the proper value of
            // disc_break
            q = self.cur_break(self.cur_p);
            disc_break = false;
            post_disc_break = false;
            'done: {
                if q != NULL {
                    // q cannot be a char_node
                    if self.type_(q) == GLUE_NODE {
                        let g = self.glue_ptr(q);
                        self.delete_glue_ref(g);
                        let rs = self.right_skip();
                        self.set_glue_ptr(q, rs);
                        self.set_subtype(q, RIGHT_SKIP_CODE + 1);
                        self.add_glue_ref(rs);
                        break 'done;
                    } else if self.type_(q) == DISC_NODE {
                        // §882 Change discretionary to compulsory and set disc_break:=true
                        t = self.replace_count(q);
                        // §883 Destroy the t nodes following q, and make r
                        // point to the following node
                        if t == 0 {
                            r = self.link(q);
                        } else {
                            r = q;
                            while t > 1 {
                                r = self.link(r);
                                t -= 1;
                            }
                            s = self.link(r);
                            r = self.link(s);
                            self.set_link(s, NULL);
                            self.flush_node_list(self.link(q));
                            self.set_replace_count(q, 0);
                        }
                        if self.post_break(q) != NULL {
                            // §884 Transplant the post-break list
                            s = self.post_break(q);
                            while self.link(s) != NULL {
                                s = self.link(s);
                            }
                            self.set_link(s, r);
                            r = self.post_break(q);
                            self.set_post_break(q, NULL);
                            post_disc_break = true;
                        }
                        if self.pre_break(q) != NULL {
                            // §885 Transplant the pre-break list
                            s = self.pre_break(q);
                            self.set_link(q, s);
                            while self.link(s) != NULL {
                                s = self.link(s);
                            }
                            self.set_pre_break(q, NULL);
                            q = s;
                        }
                        self.set_link(q, r);
                        disc_break = true;
                    } else if self.type_(q) == KERN_NODE {
                        self.set_width(q, 0);
                    } else if self.type_(q) == MATH_NODE {
                        self.set_width(q, 0);
                        if self.texxet_en() {
                            self.adjust_lr_post_line_break(&mut lr_ptr, q); // §1439
                        }
                    }
                } else {
                    q = TEMP_HEAD;
                    while self.link(q) != NULL {
                        q = self.link(q);
                    }
                }
                // §886 Put the \rightskip glue after node q
                r = self.new_param_glue(RIGHT_SKIP_CODE);
                self.set_link(r, self.link(q));
                self.set_link(q, r);
                q = r;
            }
            // done:
            if self.texxet_en() {
                // §1440 Insert LR nodes at the end of the current line
                // (`q` now points to the node with \rightskip glue)
                if lr_ptr != NULL {
                    s = TEMP_HEAD;
                    r = self.link(s);
                    while r != q {
                        s = r;
                        r = self.link(s);
                    }
                    r = lr_ptr;
                    while r != NULL {
                        self.temp_ptr = self.new_math(0, self.info(r));
                        self.set_link(s, self.temp_ptr);
                        s = self.temp_ptr;
                        r = self.link(r);
                    }
                    self.set_link(s, q);
                }
            }

            // §887 Put the \leftskip glue at the left and detach this line
            r = self.link(q);
            self.set_link(q, NULL);
            q = self.link(TEMP_HEAD);
            self.set_link(TEMP_HEAD, r);
            if self.left_skip() != ZERO_GLUE {
                r = self.new_param_glue(LEFT_SKIP_CODE);
                self.set_link(r, q);
                q = r;
            }

            // §889 Call the packaging subroutine, setting just_box to the justified box
            // (cur_width: width of line number cur_line;
            // cur_indent: left margin of line number cur_line)
            let (cur_width, cur_indent) = if cur_line > self.last_special_line {
                (self.second_width, self.second_indent)
            } else if self.par_shape_ptr() == NULL {
                (self.first_width, self.first_indent)
            } else {
                (
                    self.mem[self.par_shape_ptr() + 2 * cur_line].sc(),
                    self.mem[self.par_shape_ptr() + 2 * cur_line - 1].sc(),
                )
            };
            self.adjust_tail = ADJUST_HEAD;
            self.just_box = self.hpack(q, cur_width, EXACTLY);
            self.set_shift_amount(self.just_box, cur_indent);

            // §888 Append the new box to the current vertical list, followed
            // by the list of special nodes taken out of the box by the packager
            self.append_to_vlist(self.just_box);
            if ADJUST_HEAD != self.adjust_tail {
                let tail = self.cur_list.tail_field;
                self.set_link(tail, self.link(ADJUST_HEAD));
                self.cur_list.tail_field = self.adjust_tail;
            }
            self.adjust_tail = NULL;

            // §890 Append a penalty node, if a nonzero penalty is appropriate
            if cur_line + 1 != self.best_line {
                // etex.ch: the penalties arrays override the single values
                q = self.inter_line_penalties_ptr();
                if q != NULL {
                    r = cur_line;
                    if r > self.penalty(q) {
                        r = self.penalty(q);
                    }
                    pen = self.penalty(q + r);
                } else {
                    pen = self.inter_line_penalty();
                }
                q = self.club_penalties_ptr();
                if q != NULL {
                    r = cur_line - self.cur_list.pg_field;
                    if r > self.penalty(q) {
                        r = self.penalty(q);
                    }
                    pen += self.penalty(q + r);
                } else if cur_line == self.cur_list.pg_field + 1 {
                    pen += self.club_penalty();
                }
                if d {
                    q = self.display_widow_penalties_ptr();
                } else {
                    q = self.widow_penalties_ptr();
                }
                if q != NULL {
                    r = self.best_line - cur_line - 1;
                    if r > self.penalty(q) {
                        r = self.penalty(q);
                    }
                    pen += self.penalty(q + r);
                } else if cur_line + 2 == self.best_line {
                    if d {
                        pen += self.display_widow_penalty();
                    } else {
                        pen += self.widow_penalty();
                    }
                }
                if disc_break {
                    pen += self.broken_penalty();
                }
                if pen != 0 {
                    r = self.new_penalty(pen);
                    let tail = self.cur_list.tail_field;
                    self.set_link(tail, r);
                    self.cur_list.tail_field = r;
                }
            }

            cur_line += 1;
            self.cur_p = self.next_break(self.cur_p);
            if self.cur_p != NULL && !post_disc_break {
                // §879 Prune unwanted nodes at the beginning of the next line
                r = TEMP_HEAD;
                loop {
                    q = self.link(r);
                    if q == self.cur_break(self.cur_p) {
                        break; // cur_break(cur_p) is the next breakpoint
                    }
                    // now q cannot be null
                    if self.is_char_node(q) {
                        break;
                    }
                    if self.non_discardable(q) {
                        break;
                    }
                    if self.type_(q) == KERN_NODE && self.subtype(q) != EXPLICIT {
                        break;
                    }
                    r = q; // now type(q)=glue_node, kern_node, math_node, or penalty_node
                    if self.type_(q) == MATH_NODE && self.texxet_en() {
                        self.adjust_lr_post_line_break(&mut lr_ptr, q); // §1439
                    }
                }
                // done1:
                if r != TEMP_HEAD {
                    self.set_link(r, NULL);
                    self.flush_node_list(self.link(TEMP_HEAD));
                    self.set_link(TEMP_HEAD, q);
                }
            }
            if self.cur_p == NULL {
                break;
            }
        }
        if cur_line != self.best_line || self.link(TEMP_HEAD) != NULL {
            self.confusion("line breaking");
        }
        self.cur_list.pg_field = self.best_line - 1;
        self.cur_list.etex_aux_field = lr_ptr; // etex.ch: LR_save:=LR_ptr
    }

    /// §1439 `Adjust the LR stack for the post_line_break routine`: math
    /// node `q` pops its begin code from, or pushes its end code onto, the
    /// local stack `lr_ptr` of `post_line_break` (which shadows the global
    /// `LR_ptr` there).
    /// Example: `\beginR` node -> `info(lr_ptr)=end_R_code`.
    fn adjust_lr_post_line_break(&mut self, lr_ptr: &mut i32, q: i32) {
        if self.end_lr(q) {
            if *lr_ptr != NULL && self.info(*lr_ptr) == self.end_lr_type(q) {
                // pop_LR
                self.temp_ptr = *lr_ptr;
                *lr_ptr = self.link(self.temp_ptr);
                self.free_avail(self.temp_ptr);
            }
        } else {
            // push_LR(q)
            self.temp_ptr = self.get_avail();
            self.set_info(self.temp_ptr, self.end_lr_type(q));
            self.set_link(self.temp_ptr, *lr_ptr);
            *lr_ptr = self.temp_ptr;
        }
    }
}
