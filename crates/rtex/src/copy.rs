//! [14] Copying boxes (tex.web §203–§206).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §204 `copy_node_list`: makes a duplicate of the node list that
    /// starts at `p` and returns a pointer to the new list.
    /// Example: `\copy0` duplicates box 0's list.
    pub fn copy_node_list(&mut self, mut p: i32) -> i32 {
        let h = self.get_avail(); // temporary head of copied list
        let mut q = h;
        while p != NULL {
            // §205 Make a copy of node p in node r
            let mut words = 1; // this setting occurs in more branches than any other
            let r;
            if self.is_char_node(p) {
                r = self.get_avail();
            } else {
                // §206 Case statement to copy different types and set words
                match self.type_(p) {
                    HLIST_NODE | VLIST_NODE | UNSET_NODE => {
                        r = self.get_node(BOX_NODE_SIZE);
                        self.mem[r + 6] = self.mem[p + 6];
                        self.mem[r + 5] = self.mem[p + 5]; // copy the last two words
                        let l = self.copy_node_list(self.list_ptr(p));
                        self.set_list_ptr(r, l); // this affects mem[r+5]
                        words = 5;
                    }
                    RULE_NODE => {
                        r = self.get_node(RULE_NODE_SIZE);
                        words = RULE_NODE_SIZE;
                    }
                    INS_NODE => {
                        r = self.get_node(INS_NODE_SIZE);
                        self.mem[r + 4] = self.mem[p + 4];
                        self.add_glue_ref(self.split_top_ptr(p));
                        let l = self.copy_node_list(self.ins_ptr(p));
                        self.set_ins_ptr(r, l); // this affects mem[r+4]
                        words = INS_NODE_SIZE - 1;
                    }
                    WHATSIT_NODE => {
                        // §1357 Make a partial copy of the whatsit node p
                        match self.subtype(p) {
                            OPEN_NODE => {
                                r = self.get_node(OPEN_NODE_SIZE);
                                words = OPEN_NODE_SIZE;
                            }
                            WRITE_NODE | SPECIAL_NODE => {
                                r = self.get_node(WRITE_NODE_SIZE);
                                self.add_token_ref(self.write_tokens(p));
                                words = WRITE_NODE_SIZE;
                            }
                            CLOSE_NODE | LANGUAGE_NODE => {
                                r = self.get_node(SMALL_NODE_SIZE);
                                words = SMALL_NODE_SIZE;
                            }
                            _ => self.confusion("ext2"),
                        }
                    }
                    GLUE_NODE => {
                        r = self.get_node(SMALL_NODE_SIZE);
                        self.add_glue_ref(self.glue_ptr(p));
                        self.set_glue_ptr(r, self.glue_ptr(p));
                        let l = self.copy_node_list(self.leader_ptr(p));
                        self.set_leader_ptr(r, l);
                    }
                    KERN_NODE | MATH_NODE | PENALTY_NODE => {
                        r = self.get_node(SMALL_NODE_SIZE);
                        words = SMALL_NODE_SIZE;
                    }
                    LIGATURE_NODE => {
                        r = self.get_node(SMALL_NODE_SIZE);
                        self.mem[r + 1] = self.mem[p + 1]; // mem[lig_char(r)]:=mem[lig_char(p)], copy font and character
                        let l = self.copy_node_list(self.lig_ptr(p));
                        self.set_lig_ptr(r, l);
                    }
                    DISC_NODE => {
                        r = self.get_node(SMALL_NODE_SIZE);
                        let l = self.copy_node_list(self.pre_break(p));
                        self.set_pre_break(r, l);
                        let l = self.copy_node_list(self.post_break(p));
                        self.set_post_break(r, l);
                    }
                    MARK_NODE => {
                        r = self.get_node(SMALL_NODE_SIZE);
                        self.add_token_ref(self.mark_ptr(p));
                        words = SMALL_NODE_SIZE;
                    }
                    ADJUST_NODE => {
                        r = self.get_node(SMALL_NODE_SIZE);
                        let l = self.copy_node_list(self.adjust_ptr(p));
                        self.set_adjust_ptr(r, l);
                    } // words=1=small_node_size-1
                    _ => self.confusion("copying"),
                }
            }
            while words > 0 {
                words -= 1;
                self.mem[r + words] = self.mem[p + words];
            }
            self.set_link(q, r);
            q = r;
            p = self.link(p);
        }
        self.set_link(q, NULL);
        let q = self.link(h);
        self.free_avail(h);
        q
    }
}

impl Globals {
    /// §203 `add_token_ref(#)==incr(token_ref_count(#))`: new reference to a token list.
    #[inline]
    pub fn add_token_ref(&mut self, p: i32) {
        self.set_token_ref_count(p, self.token_ref_count(p) + 1)
    }
    /// §203 `add_glue_ref(#)==incr(glue_ref_count(#))`: new reference to a glue spec.
    #[inline]
    pub fn add_glue_ref(&mut self, p: i32) {
        self.set_glue_ref_count(p, self.glue_ref_count(p) + 1)
    }
}
