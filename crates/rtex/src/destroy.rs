//! [13] Destroying boxes (tex.web §199–§202).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §200 `delete_token_ref`: `p` points to the reference count of a
    /// token list that is losing one reference.
    /// Example: count `null` -> the whole list is flushed.
    pub fn delete_token_ref(&mut self, p: i32) {
        if self.token_ref_count(p) == NULL {
            self.flush_list(p);
        } else {
            self.set_token_ref_count(p, self.token_ref_count(p) - 1);
        }
    }

    /// §201 `delete_glue_ref`: `p` points to a glue specification.
    /// Example: last reference -> the spec is freed.
    pub fn delete_glue_ref(&mut self, p: i32) {
        self.fast_delete_glue_ref(p);
    }

    /// §202 `flush_node_list`: erase list of nodes starting at `p`.
    /// Example: an hbox with glue inside -> every node and spec freed.
    pub fn flush_node_list(&mut self, mut p: i32) {
        while p != NULL {
            let q = self.link(p);
            if self.is_char_node(p) {
                self.free_avail(p);
            } else {
                'done: {
                    match self.type_(p) {
                        HLIST_NODE | VLIST_NODE | UNSET_NODE => {
                            self.flush_node_list(self.list_ptr(p));
                            self.free_node(p, BOX_NODE_SIZE);
                            break 'done;
                        }
                        RULE_NODE => {
                            self.free_node(p, RULE_NODE_SIZE);
                            break 'done;
                        }
                        INS_NODE => {
                            self.flush_node_list(self.ins_ptr(p));
                            self.delete_glue_ref(self.split_top_ptr(p));
                            self.free_node(p, INS_NODE_SIZE);
                            break 'done;
                        }
                        WHATSIT_NODE => {
                            // §1358 Wipe out the whatsit node p and goto done
                            match self.subtype(p) {
                                OPEN_NODE => self.free_node(p, OPEN_NODE_SIZE),
                                WRITE_NODE | SPECIAL_NODE => {
                                    self.delete_token_ref(self.write_tokens(p));
                                    self.free_node(p, WRITE_NODE_SIZE);
                                    break 'done;
                                }
                                CLOSE_NODE | LANGUAGE_NODE => self.free_node(p, SMALL_NODE_SIZE),
                                _ => self.confusion("ext3"),
                            }
                            break 'done;
                        }
                        GLUE_NODE => {
                            self.fast_delete_glue_ref(self.glue_ptr(p));
                            if self.leader_ptr(p) != NULL {
                                self.flush_node_list(self.leader_ptr(p));
                            }
                        }
                        KERN_NODE | MATH_NODE | PENALTY_NODE => {}
                        LIGATURE_NODE => self.flush_node_list(self.lig_ptr(p)),
                        MARK_NODE => self.delete_token_ref(self.mark_ptr(p)),
                        DISC_NODE => {
                            self.flush_node_list(self.pre_break(p));
                            self.flush_node_list(self.post_break(p));
                        }
                        ADJUST_NODE => self.flush_node_list(self.adjust_ptr(p)),
                        // §698 Cases of flush_node_list that arise in mlists only
                        STYLE_NODE => {
                            self.free_node(p, STYLE_NODE_SIZE);
                            break 'done;
                        }
                        CHOICE_NODE => {
                            self.flush_node_list(self.display_mlist(p));
                            self.flush_node_list(self.text_mlist(p));
                            self.flush_node_list(self.script_mlist(p));
                            self.flush_node_list(self.script_script_mlist(p));
                            self.free_node(p, STYLE_NODE_SIZE);
                            break 'done;
                        }
                        ORD_NOAD | OP_NOAD | BIN_NOAD | REL_NOAD | OPEN_NOAD | CLOSE_NOAD
                        | PUNCT_NOAD | INNER_NOAD | RADICAL_NOAD | OVER_NOAD | UNDER_NOAD
                        | VCENTER_NOAD | ACCENT_NOAD => {
                            if self.math_type(nucleus(p)) >= SUB_BOX {
                                self.flush_node_list(self.info(nucleus(p)));
                            }
                            if self.math_type(supscr(p)) >= SUB_BOX {
                                self.flush_node_list(self.info(supscr(p)));
                            }
                            if self.math_type(subscr(p)) >= SUB_BOX {
                                self.flush_node_list(self.info(subscr(p)));
                            }
                            if self.type_(p) == RADICAL_NOAD {
                                self.free_node(p, RADICAL_NOAD_SIZE);
                            } else if self.type_(p) == ACCENT_NOAD {
                                self.free_node(p, ACCENT_NOAD_SIZE);
                            } else {
                                self.free_node(p, NOAD_SIZE);
                            }
                            break 'done;
                        }
                        LEFT_NOAD | RIGHT_NOAD => {
                            self.free_node(p, NOAD_SIZE);
                            break 'done;
                        }
                        FRACTION_NOAD => {
                            self.flush_node_list(self.info(numerator(p)));
                            self.flush_node_list(self.info(denominator(p)));
                            self.free_node(p, FRACTION_NOAD_SIZE);
                            break 'done;
                        }
                        _ => self.confusion("flushing"),
                    }
                    self.free_node(p, SMALL_NODE_SIZE);
                }
            }
            p = q;
        }
    }

    /// §201 `fast_delete_glue_ref`: drop one reference to glue spec `p`.
    #[inline]
    pub fn fast_delete_glue_ref(&mut self, p: i32) {
        if self.glue_ref_count(p) == NULL {
            self.free_node(p, GLUE_SPEC_SIZE);
        } else {
            self.set_glue_ref_count(p, self.glue_ref_count(p) - 1);
        }
    }
}

impl Globals {
    crate::mem_field!(
        /// §200 `token_ref_count(#) == info(#)`: reference count preceding a token list.
        token_ref_count, set_token_ref_count, lh, set_lh, 0
    );
}
