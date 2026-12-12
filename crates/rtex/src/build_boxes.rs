//! [47] Building boxes and lists (tex.web §1055–§1135).
//!
//! Parameterless WEB macros naming record fields are expanded in place:
//! `mode` → `cur_list.mode_field`, `head` → `cur_list.head_field`,
//! `tail` → `cur_list.tail_field`, `prev_graf` → `cur_list.pg_field`,
//! `prev_depth` → `cur_list.aux_field.sc`, `space_factor` →
//! `cur_list.aux_field.lh`, `clang` → `cur_list.aux_field.rh` (§213),
//! `loc` → `cur_input.loc_field`, `token_type` → `cur_input.index_field`
//! (§302/§307), `contrib_tail` → `nest[0].tail_field` (§995).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1058 `fil_code`: identifies .{hfil} and .{vfil}
pub const FIL_CODE: i32 = 0;
/// §1058 `fil_neg_code`: identifies .{hfilneg} and .{vfilneg}
pub const FIL_NEG_CODE: i32 = 3;
/// §1058 `fill_code`: identifies .{hfill} and .{vfill}
pub const FILL_CODE: i32 = 1;
/// §1058 `mskip_code`: identifies .{mskip}
pub const MSKIP_CODE: i32 = 5;
/// §1058 `skip_code`: identifies .{hskip} and .{vskip}
pub const SKIP_CODE: i32 = 4;
/// §1058 `ss_code`: identifies .{hss} and .{vss}
pub const SS_CODE: i32 = 2;
/// §1071 `box_code`: `chr_code` for `.{box}'
pub const BOX_CODE: i32 = 0;
/// §1071 `box_flag`: context code for `.{setbox0}'
pub const BOX_FLAG: i32 = 0o10000000000;
/// §1071 `copy_code`: `chr_code` for `.{copy}'
pub const COPY_CODE: i32 = 1;
/// §1071 `last_box_code`: `chr_code` for `.{lastbox}'
pub const LAST_BOX_CODE: i32 = 2;
/// §1071 (etex.ch) `global_box_flag`: context code for
/// `.{global.setbox0}'
pub const GLOBAL_BOX_FLAG: i32 = 0o10000100000;
/// §1071 (etex.ch) `leader_flag`: context code for `.{leaders}'
pub const LEADER_FLAG: i32 = 0o10000200001;
/// §1071 (etex.ch) `ship_out_flag`: context code for `.{shipout}'
pub const SHIP_OUT_FLAG: i32 = 0o10000200000;
/// §1071 `vsplit_code`: `chr_code` for `.{vsplit}'
pub const VSPLIT_CODE: i32 = 3;
/// §1071 `vtop_code`: `chr_code` for `.{vtop}'
pub const VTOP_CODE: i32 = 4;

impl Globals {
    /// §1060 `append_glue`: appends a glue node for `\hskip`, `\vskip`,
    /// `\hfil`, `\vss`, `\mskip`, … (`cur_chr` is the modifier).
    ///
    /// Example: `\hfil` -> glue node pointing to `fil_glue`.
    pub fn append_glue(&mut self) {
        // s: modifier of skip command
        let s = self.cur_chr;
        match s {
            FIL_CODE => self.cur_val = FIL_GLUE,
            FILL_CODE => self.cur_val = FILL_GLUE,
            SS_CODE => self.cur_val = SS_GLUE,
            FIL_NEG_CODE => self.cur_val = FIL_NEG_GLUE,
            SKIP_CODE => self.scan_glue(GLUE_VAL),
            MSKIP_CODE => self.scan_glue(MU_VAL),
            _ => {}
        } // now cur_val points to the glue specification
        let g = self.new_glue(self.cur_val);
        self.tail_append(g);
        if s >= SKIP_CODE {
            self.set_glue_ref_count(self.cur_val, self.glue_ref_count(self.cur_val) - 1);
            if s > SKIP_CODE {
                self.set_subtype(self.cur_list.tail_field, MU_GLUE);
            }
        }
    }

    /// §1061 `append_kern`: appends a kern node for `\kern` or `\mkern`
    /// (`cur_chr` is the kern subtype).
    ///
    /// Example: `\kern 3pt` -> kern node of width 196608, subtype `explicit`.
    pub fn append_kern(&mut self) {
        // s: subtype of the kern node
        let s = self.cur_chr;
        self.scan_dimen(s == MU_GLUE, false, false);
        let k = self.new_kern(self.cur_val);
        self.tail_append(k);
        self.set_subtype(self.cur_list.tail_field, s);
    }

    /// §1064 `off_save`: called when the current group code is wrong;
    /// inserts a token that closes the current group (§1065), or drops an
    /// unmatched token (§1066). `ins_list(#)` (§323) is expanded as
    /// `begin_token_list(#, inserted)`.
    ///
    /// Example: `\endgroup` inside `{` -> `! Missing } inserted.`
    pub fn off_save(&mut self) {
        // p: inserted token
        let mut p: i32;
        if self.cur_group == BOTTOM_LEVEL {
            // §1066 Drop current token and complain that it was unmatched
            self.print_err("Extra ");
            self.print_cmd_chr(self.cur_cmd, self.cur_chr);
            self.help(&["Things are pretty mixed up, but I think the worst is over."]);
            self.error();
        } else {
            self.back_input();
            p = self.get_avail();
            self.set_link(TEMP_HEAD, p);
            self.print_err("Missing ");
            // §1065 Prepare to insert a token that matches cur_group, and
            // print what it is
            match self.cur_group {
                SEMI_SIMPLE_GROUP => {
                    self.set_info(p, CS_TOKEN_FLAG + FROZEN_END_GROUP);
                    self.print_esc("endgroup");
                }
                MATH_SHIFT_GROUP => {
                    self.set_info(p, MATH_SHIFT_TOKEN + b'$' as i32);
                    self.print_char(b'$' as i32);
                }
                MATH_LEFT_GROUP => {
                    self.set_info(p, CS_TOKEN_FLAG + FROZEN_RIGHT);
                    let a = self.get_avail();
                    self.set_link(p, a);
                    p = self.link(p);
                    self.set_info(p, OTHER_TOKEN + b'.' as i32);
                    self.print_esc("right.");
                }
                _ => {
                    self.set_info(p, RIGHT_BRACE_TOKEN + b'}' as i32);
                    self.print_char(b'}' as i32);
                }
            }
            self.print(" inserted");
            self.begin_token_list(self.link(TEMP_HEAD), INSERTED);
            self.help(&[
                "I've inserted something that you may have forgotten.",
                "(See the <inserted text> above.)",
                "With luck, this will get me unwedged. But if you",
                "really didn't forget anything, try typing `2' now; then",
                "my insertion and my current dilemma will both disappear.",
            ]);
            self.error();
        }
    }

    /// §1068 `handle_right_brace`: the action for a `right_brace`, with
    /// every `Cases of handle_right_brace` inlined (§1085, §1100, §1118,
    /// §1132, §1133, §1168, §1173, §1186; output_group is §1026).
    ///
    /// Example: `}` closing `\hbox{...}` -> `package(0)`.
    pub fn handle_right_brace(&mut self) {
        // p, q: for short-term use
        let p: i32;
        let q: i32;
        // d: holds split_max_depth in insert_group
        let d: i32;
        // f: holds floating_penalty in insert_group
        let f: i32;
        match self.cur_group {
            SIMPLE_GROUP => self.unsave(),
            BOTTOM_LEVEL => {
                self.print_err("Too many }'s");
                self.help(&[
                    "You've closed more groups than you opened.",
                    "Such booboos are generally harmless, so keep going.",
                ]);
                self.error();
            }
            SEMI_SIMPLE_GROUP | MATH_SHIFT_GROUP | MATH_LEFT_GROUP => self.extra_right_brace(),
            // §1085 Cases of handle_right_brace
            HBOX_GROUP => self.package(0),
            ADJUSTED_HBOX_GROUP => {
                self.adjust_tail = ADJUST_HEAD;
                self.package(0);
            }
            VBOX_GROUP => {
                self.end_graf();
                self.package(0);
            }
            VTOP_GROUP => {
                self.end_graf();
                self.package(VTOP_CODE);
            }
            // §1100 Cases of handle_right_brace
            INSERT_GROUP => {
                self.end_graf();
                q = self.split_top_skip();
                self.add_glue_ref(q);
                d = self.split_max_depth();
                f = self.floating_penalty();
                self.unsave();
                self.save_ptr -= 1;
                // now saved(0) is the insertion number, or 255 for vadjust
                p = self.vpack(self.link(self.cur_list.head_field), 0, ADDITIONAL);
                self.pop_nest();
                if self.saved(0) < 255 {
                    let n = self.get_node(INS_NODE_SIZE);
                    self.tail_append(n);
                    let t = self.cur_list.tail_field;
                    self.set_type(t, INS_NODE);
                    self.set_subtype(t, qi(self.saved(0)));
                    self.set_height(t, self.height(p) + self.depth(p));
                    self.set_ins_ptr(t, self.list_ptr(p));
                    self.set_split_top_ptr(t, q);
                    self.set_depth(t, d);
                    self.set_float_cost(t, f);
                } else {
                    let n = self.get_node(SMALL_NODE_SIZE);
                    self.tail_append(n);
                    let t = self.cur_list.tail_field;
                    self.set_type(t, ADJUST_NODE);
                    self.set_subtype(t, 0); // the subtype is not used
                    self.set_adjust_ptr(t, self.list_ptr(p));
                    self.delete_glue_ref(q);
                }
                self.free_node(p, BOX_NODE_SIZE);
                if self.nest_ptr == 0 {
                    self.build_page();
                }
            }
            OUTPUT_GROUP => {
                // §1026 Resume the page builder after an output routine
                // has come to an end
                if (self.cur_input.loc_field != NULL)
                    || ((self.cur_input.index_field != OUTPUT_TEXT)
                        && (self.cur_input.index_field != BACKED_UP))
                {
                    // §1027 Recover from an unbalanced output routine
                    self.print_err("Unbalanced output routine");
                    self.help(&[
                        "Your sneaky output routine has problematic {'s and/or }'s.",
                        "I can't handle that very well; good luck.",
                    ]);
                    self.error();
                    loop {
                        self.get_token();
                        if self.cur_input.loc_field == NULL {
                            break;
                        }
                    } // loops forever if reading from a file, since null=min_halfword<=0
                }
                self.end_token_list(); // conserve stack space in case more outputs are triggered
                self.end_graf();
                self.unsave();
                self.output_active = false;
                self.insert_penalties = 0;
                // §1028 Ensure that box 255 is empty after output
                if self.box_(255) != NULL {
                    self.print_err("Output routine didn't use all of ");
                    self.print_esc("box");
                    self.print_int(255);
                    self.help(&[
                        "Your \\output commands should empty \\box255,",
                        "e.g., by saying `\\shipout\\box255'.",
                        "Proceed; I'll discard its present contents.",
                    ]);
                    self.box_error(255);
                }
                if self.cur_list.tail_field != self.cur_list.head_field {
                    // current list goes after heldover insertions
                    self.set_link(self.page_tail, self.link(self.cur_list.head_field));
                    self.page_tail = self.cur_list.tail_field;
                }
                if self.link(PAGE_HEAD) != NULL {
                    // and both go before heldover contributions
                    if self.link(CONTRIB_HEAD) == NULL {
                        self.nest[0].tail_field = self.page_tail;
                    }
                    self.set_link(self.page_tail, self.link(CONTRIB_HEAD));
                    self.set_link(CONTRIB_HEAD, self.link(PAGE_HEAD));
                    self.set_link(PAGE_HEAD, NULL);
                    self.page_tail = PAGE_HEAD;
                }
                self.flush_node_list(self.page_disc()); // etex.ch
                self.set_page_disc(NULL);
                self.pop_nest();
                self.build_page();
            }
            // §1118 Cases of handle_right_brace
            DISC_GROUP => self.build_discretionary(),
            // §1132 Cases of handle_right_brace
            ALIGN_GROUP => {
                self.back_input();
                self.cur_tok = CS_TOKEN_FLAG + FROZEN_CR;
                self.print_err("Missing ");
                self.print_esc("cr");
                self.print(" inserted");
                self.help(&["I'm guessing that you meant to end an alignment here."]);
                self.ins_error();
            }
            // §1133 Cases of handle_right_brace
            NO_ALIGN_GROUP => {
                self.end_graf();
                self.unsave();
                self.align_peek();
            }
            // §1168 Cases of handle_right_brace
            VCENTER_GROUP => {
                self.end_graf();
                self.unsave();
                self.save_ptr -= 2;
                p = self.vpack(
                    self.link(self.cur_list.head_field),
                    self.saved(1),
                    self.saved(0),
                );
                self.pop_nest();
                let n = self.new_noad();
                self.tail_append(n);
                let t = self.cur_list.tail_field;
                self.set_type(t, VCENTER_NOAD);
                self.set_math_type(nucleus(t), SUB_BOX);
                self.set_info(nucleus(t), p);
            }
            // §1173 Cases of handle_right_brace
            MATH_CHOICE_GROUP => self.build_choices(),
            // §1186 Cases of handle_right_brace
            MATH_GROUP => {
                self.unsave();
                self.save_ptr -= 1;
                self.set_math_type(self.saved(0), SUB_MLIST);
                p = self.fin_mlist(NULL);
                self.set_info(self.saved(0), p);
                if p != NULL {
                    if self.link(p) == NULL {
                        if self.type_(p) == ORD_NOAD {
                            if self.math_type(subscr(p)) == EMPTY {
                                if self.math_type(supscr(p)) == EMPTY {
                                    // mem[saved(0)].hh := mem[nucleus(p)].hh
                                    let s0 = self.saved(0);
                                    self.mem[s0] = self.mem[nucleus(p)];
                                    self.free_node(p, NOAD_SIZE);
                                }
                            }
                        } else if self.type_(p) == ACCENT_NOAD {
                            if self.saved(0) == nucleus(self.cur_list.tail_field) {
                                if self.type_(self.cur_list.tail_field) == ORD_NOAD {
                                    // §1187 Replace the tail of the list by p
                                    let mut q = self.cur_list.head_field;
                                    while self.link(q) != self.cur_list.tail_field {
                                        q = self.link(q);
                                    }
                                    self.set_link(q, p);
                                    self.free_node(self.cur_list.tail_field, NOAD_SIZE);
                                    self.cur_list.tail_field = p;
                                }
                            }
                        }
                    }
                }
            }
            _ => self.confusion("rightbrace"),
        }
    }

    /// §1069 `extra_right_brace`: a `}` closes a group that should have
    /// been closed by `\endgroup`, `$` or `\right`; the `}` is deleted.
    ///
    /// Example: `\begingroup }` -> `! Extra }, or forgotten \endgroup.`
    pub fn extra_right_brace(&mut self) {
        self.print_err("Extra }, or forgotten ");
        match self.cur_group {
            SEMI_SIMPLE_GROUP => self.print_esc("endgroup"),
            MATH_SHIFT_GROUP => self.print_char(b'$' as i32),
            MATH_LEFT_GROUP => self.print_esc("right"),
            _ => {}
        }
        self.help(&[
            "I've deleted a group-closing symbol because it seems to be",
            "spurious, as in `$x}$'. But perhaps the } is legitimate and",
            "you forgot something else, as in `\\hbox{$x}'. In such cases",
            "the way to recover is to insert both the forgotten and the",
            "deleted material, e.g., by typing `I$}'.",
        ]);
        self.error();
        self.align_state += 1;
    }

    /// §1070 `normal_paragraph`: resets `\looseness`, `\hangindent`,
    /// `\hangafter` and `\parshape` to their defaults (locally).
    ///
    /// Example: `\looseness=1` -> after the call `looseness()==0`.
    pub fn normal_paragraph(&mut self) {
        if self.looseness() != 0 {
            self.eq_word_define(INT_BASE + LOOSENESS_CODE, 0);
        }
        if self.hang_indent() != 0 {
            self.eq_word_define(DIMEN_BASE + HANG_INDENT_CODE, 0);
        }
        if self.hang_after() != 1 {
            self.eq_word_define(INT_BASE + HANG_AFTER_CODE, 1);
        }
        if self.par_shape_ptr() != NULL {
            self.eq_define(PAR_SHAPE_LOC, SHAPE_REF, NULL);
        }
        if self.inter_line_penalties_ptr() != NULL {
            // etex.ch
            self.eq_define(INTER_LINE_PENALTIES_LOC, SHAPE_REF, NULL);
        }
    }

    /// §1075 `box_end`: puts `cur_box` into its context: append it shifted
    /// by `box_context` (§1076), store it in a box register (§1077), make
    /// leaders of it (§1078), or ship it out.
    ///
    /// Example: `box_end(BOX_FLAG + 3)` -> `\setbox3` := `cur_box`.
    pub fn box_end(&mut self, box_context: i32) {
        // p: ord_noad for new box in math mode
        let p: i32;
        let a: i32; // global prefix (etex.ch)
        if box_context < BOX_FLAG {
            // §1076 Append box cur_box to the current list, shifted by
            // box_context
            if self.cur_box != NULL {
                self.set_shift_amount(self.cur_box, box_context);
                if self.cur_list.mode_field.abs() == VMODE {
                    self.append_to_vlist(self.cur_box);
                    if self.adjust_tail != NULL {
                        if ADJUST_HEAD != self.adjust_tail {
                            self.set_link(self.cur_list.tail_field, self.link(ADJUST_HEAD));
                            self.cur_list.tail_field = self.adjust_tail;
                        }
                        self.adjust_tail = NULL;
                    }
                    if self.cur_list.mode_field > 0 {
                        self.build_page();
                    }
                } else {
                    if self.cur_list.mode_field.abs() == HMODE {
                        self.cur_list.aux_field.set_lh(1000);
                    } else {
                        p = self.new_noad();
                        self.set_math_type(nucleus(p), SUB_BOX);
                        self.set_info(nucleus(p), self.cur_box);
                        self.cur_box = p;
                    }
                    self.set_link(self.cur_list.tail_field, self.cur_box);
                    self.cur_list.tail_field = self.cur_box;
                }
            }
        } else if box_context < SHIP_OUT_FLAG {
            // §1077 (etex.ch) Store cur_box in a box register
            if box_context < GLOBAL_BOX_FLAG {
                self.cur_val = box_context - BOX_FLAG;
                a = 0;
            } else {
                self.cur_val = box_context - GLOBAL_BOX_FLAG;
                a = 4;
            }
            if self.cur_val < 256 {
                self.define(a, BOX_BASE + self.cur_val, BOX_REF, self.cur_box);
            } else {
                self.sa_def_box(a);
            }
        } else if self.cur_box != NULL {
            if box_context > SHIP_OUT_FLAG {
                // §1078 Append a new leader node that uses cur_box
                // §404 Get the next non-blank non-relax non-call token
                loop {
                    self.get_x_token();
                    if (self.cur_cmd != SPACER) && (self.cur_cmd != RELAX) {
                        break;
                    }
                }
                if ((self.cur_cmd == HSKIP) && (self.cur_list.mode_field.abs() != VMODE))
                    || ((self.cur_cmd == VSKIP) && (self.cur_list.mode_field.abs() == VMODE))
                {
                    self.append_glue();
                    self.set_subtype(
                        self.cur_list.tail_field,
                        box_context - (LEADER_FLAG - A_LEADERS),
                    );
                    self.set_leader_ptr(self.cur_list.tail_field, self.cur_box);
                } else {
                    self.print_err("Leaders not followed by proper glue");
                    self.help(&[
                        "You should say `\\leaders <box or rule><hskip or vskip>'.",
                        "I found the <box or rule>, but there's no suitable",
                        "<hskip or vskip>, so I'm ignoring these leaders.",
                    ]);
                    self.back_error();
                    self.flush_node_list(self.cur_box);
                }
            } else {
                self.ship_out(self.cur_box);
            }
        }
    }

    /// §1079 `begin_box`: makes `cur_box` from `\box`, `\copy`, `\lastbox`,
    /// `\vsplit` and calls `box_end`, or starts an `\hbox`/`\vbox`/`\vtop`
    /// group whose context is saved for `package` (§1083).
    /// `scan_normal_dimen` (§448) is expanded as `scan_dimen(false,false,false)`.
    ///
    /// Example: `\box3` -> `cur_box:=box(3)`, `box(3):=null`, `box_end`.
    pub fn begin_box(&mut self, box_context: i32) {
        // p, r, fm (etex.ch): in `fetch_effective_tail` (§1080)
        // q: the box register's box for `\copy` (etex.ch `fetch_box(q)`)
        let q: i32;
        // k: 0 or vmode or hmode
        let mut k: i32;
        // tx: effective tail node (etex.ch)
        let tx: i32;
        // n: a box number (etex.ch: halfword)
        let n: i32;
        match self.cur_chr {
            BOX_CODE => {
                // etex.ch
                self.scan_register_num();
                self.cur_box = self.fetch_box();
                self.change_box(NULL); // the box becomes void, at the same level
            }
            COPY_CODE => {
                // etex.ch
                self.scan_register_num();
                q = self.fetch_box();
                self.cur_box = self.copy_node_list(q);
            }
            LAST_BOX_CODE => {
                // §1080 If the current list ends with a box node, delete
                // it from the list and make cur_box point to it; otherwise
                // set cur_box:=null
                self.cur_box = NULL;
                if self.cur_list.mode_field.abs() == MMODE {
                    self.you_cant();
                    self.help(&["Sorry; this \\lastbox will be void."]);
                    self.error();
                } else if (self.cur_list.mode_field == VMODE)
                    && (self.cur_list.head_field == self.cur_list.tail_field)
                {
                    self.you_cant();
                    self.help(&[
                        "Sorry...I usually can't take things from the current page.",
                        "This \\lastbox will therefore be void.",
                    ]);
                    self.error();
                } else {
                    tx = self.find_effective_tail(); // check_effective_tail (etex.ch)
                    if !self.is_char_node(tx) {
                        if (self.type_(tx) == HLIST_NODE) || (self.type_(tx) == VLIST_NODE) {
                            // §1081 (etex.ch) Remove the last box, unless it's part
                            // of a discretionary
                            if self.fetch_effective_tail(tx) {
                                self.cur_box = tx;
                                self.set_shift_amount(self.cur_box, 0);
                            }
                        }
                    }
                }
            }
            VSPLIT_CODE => {
                // §1082 Split off part of a vertical box, make cur_box
                // point to it
                self.scan_register_num(); // etex.ch
                n = self.cur_val;
                if !self.scan_keyword("to") {
                    self.print_err("Missing `to' inserted");
                    self.help(&[
                        "I'm working on `\\vsplit<box number> to <dimen>';",
                        "will look for the <dimen> next.",
                    ]);
                    self.error();
                }
                self.scan_dimen(false, false, false);
                self.cur_box = self.vsplit(n, self.cur_val);
            }
            _ => {
                // §1083 Initiate the construction of an hbox or vbox,
                // then return
                k = self.cur_chr - VTOP_CODE;
                self.set_saved(0, box_context);
                if k == HMODE {
                    if (box_context < BOX_FLAG) && (self.cur_list.mode_field.abs() == VMODE) {
                        self.scan_spec(ADJUSTED_HBOX_GROUP, true);
                    } else {
                        self.scan_spec(HBOX_GROUP, true);
                    }
                } else {
                    if k == VMODE {
                        self.scan_spec(VBOX_GROUP, true);
                    } else {
                        self.scan_spec(VTOP_GROUP, true);
                        k = VMODE;
                    }
                    self.normal_paragraph();
                }
                self.push_nest();
                self.cur_list.mode_field = -k;
                if k == VMODE {
                    self.cur_list.aux_field.set_sc(IGNORE_DEPTH);
                    if self.every_vbox() != NULL {
                        self.begin_token_list(self.every_vbox(), EVERY_VBOX_TEXT);
                    }
                } else {
                    self.cur_list.aux_field.set_lh(1000);
                    if self.every_hbox() != NULL {
                        self.begin_token_list(self.every_hbox(), EVERY_HBOX_TEXT);
                    }
                }
                return;
            }
        }
        self.box_end(box_context); // in simple cases, we use the box immediately
    }

    /// §1084 `scan_box`: the next input should specify a box (or, for
    /// leaders, a rule); passes it on with `box_context`.
    ///
    /// Example: `\setbox0\hbox{}` -> `begin_box(BOX_FLAG)`.
    pub fn scan_box(&mut self, box_context: i32) {
        // §404 Get the next non-blank non-relax non-call token
        loop {
            self.get_x_token();
            if (self.cur_cmd != SPACER) && (self.cur_cmd != RELAX) {
                break;
            }
        }
        if self.cur_cmd == MAKE_BOX {
            self.begin_box(box_context);
        } else if (box_context >= LEADER_FLAG)
            && ((self.cur_cmd == HRULE) || (self.cur_cmd == VRULE))
        {
            self.cur_box = self.scan_rule_spec();
            self.box_end(box_context);
        } else {
            self.print_err("A <box> was supposed to be here");
            self.help(&[
                "I was expecting to see \\hbox or \\vbox or \\copy or \\box or",
                "something like that. So you might find something missing in",
                "your output. But keep trying; you can fix this later.",
            ]);
            self.back_error();
        }
    }

    /// §1086 `package`: at the `}` of `\hbox`, `\vbox` or `\vtop`, packs
    /// the list with the saved spec and gives it to `box_end` (§1087
    /// readjusts a `\vtop`).
    ///
    /// Example: `\hbox to 10pt{}` -> `hpack(null, 655360, exactly)`.
    pub fn package(&mut self, c: i32) {
        // h: height of box; p: first node in a box; d: max depth
        let mut h: i32;
        let p: i32;
        let d: i32 = self.box_max_depth();
        self.unsave();
        self.save_ptr -= 3;
        if self.cur_list.mode_field == -HMODE {
            self.cur_box = self.hpack(
                self.link(self.cur_list.head_field),
                self.saved(2),
                self.saved(1),
            );
        } else {
            self.cur_box = self.vpackage(
                self.link(self.cur_list.head_field),
                self.saved(2),
                self.saved(1),
                d,
            );
            if c == VTOP_CODE {
                // §1087 Readjust the height and depth of cur_box, for \vtop
                h = 0;
                p = self.list_ptr(self.cur_box);
                if p != NULL {
                    if self.type_(p) <= RULE_NODE {
                        h = self.height(p);
                    }
                }
                self.set_depth(
                    self.cur_box,
                    self.depth(self.cur_box) - h + self.height(self.cur_box),
                );
                self.set_height(self.cur_box, h);
            }
        }
        self.pop_nest();
        self.box_end(self.saved(0));
    }

    /// §1091 `norm_min`: clamps a hyphenation minimum to `1..63`.
    ///
    /// Example: `norm_min(0) -> 1`, `norm_min(100) -> 63`, `norm_min(2) -> 2`.
    pub fn norm_min(&mut self, h: i32) -> i32 {
        if h <= 0 {
            1
        } else if h >= 63 {
            63
        } else {
            h
        }
    }

    /// §1091 `new_graf`: starts a paragraph: `\parskip` glue, a new
    /// horizontal list, the language and hyphen minima in `prev_graf`, the
    /// indent box when `indented`, and `\everypar`.
    ///
    /// Example: a letter in vertical mode -> `new_graf(true)`.
    pub fn new_graf(&mut self, indented: bool) {
        self.cur_list.pg_field = 0;
        if (self.cur_list.mode_field == VMODE)
            || (self.cur_list.head_field != self.cur_list.tail_field)
        {
            let g = self.new_param_glue(PAR_SKIP_CODE);
            self.tail_append(g);
        }
        self.push_nest();
        self.cur_list.mode_field = HMODE;
        self.cur_list.aux_field.set_lh(1000);
        self.set_cur_lang();
        self.cur_list.aux_field.set_rh(self.cur_lang);
        let lhm = self.left_hyphen_min();
        let rhm = self.right_hyphen_min();
        self.cur_list.pg_field =
            (self.norm_min(lhm) * 0o100 + self.norm_min(rhm)) * 0o200000 + self.cur_lang;
        if indented {
            self.cur_list.tail_field = self.new_null_box();
            self.set_link(self.cur_list.head_field, self.cur_list.tail_field);
            self.set_width(self.cur_list.tail_field, self.par_indent());
        }
        if self.every_par() != NULL {
            self.begin_token_list(self.every_par(), EVERY_PAR_TEXT);
        }
        if self.nest_ptr == 1 {
            self.build_page(); // put par_skip glue on current page
        }
    }

    /// §1093 `indent_in_hmode`: `\indent` in horizontal or math mode
    /// appends an empty box of width `\parindent`; `\noindent` does nothing.
    ///
    /// Example: `\indent` in hmode -> null box of width `par_indent`.
    pub fn indent_in_hmode(&mut self) {
        let mut p: i32;
        let q: i32;
        if self.cur_chr > 0 {
            // \indent
            p = self.new_null_box();
            self.set_width(p, self.par_indent());
            if self.cur_list.mode_field.abs() == HMODE {
                self.cur_list.aux_field.set_lh(1000);
            } else {
                q = self.new_noad();
                self.set_math_type(nucleus(q), SUB_BOX);
                self.set_info(nucleus(q), p);
                p = q;
            }
            self.tail_append(p);
        }
    }

    /// §1095 `head_for_vmode`: a vertical-mode command in horizontal
    /// mode: inside a box it is an error (or `off_save`); otherwise it
    /// inserts `\par` before the command.
    ///
    /// Example: `\vskip` in a paragraph -> `\par\vskip` is read next.
    pub fn head_for_vmode(&mut self) {
        if self.cur_list.mode_field < 0 {
            if self.cur_cmd != HRULE {
                self.off_save();
            } else {
                self.print_err("You can't use `");
                self.print_esc("hrule");
                self.print("' here except with leaders");
                self.help(&[
                    "To put a horizontal rule in an hbox or an alignment,",
                    "you should use \\leaders or \\hrulefill (see The TeXbook).",
                ]);
                self.error();
            }
        } else {
            self.back_input();
            self.cur_tok = self.par_token;
            self.back_input();
            self.cur_input.index_field = INSERTED;
        }
    }

    /// §1096 `end_graf`: ends a paragraph in horizontal mode by
    /// `line_break` (empty paragraphs are dropped).
    ///
    /// Example: `\par` after text -> `line_break(false)`.
    pub fn end_graf(&mut self) {
        if self.cur_list.mode_field == HMODE {
            if self.cur_list.head_field == self.cur_list.tail_field {
                self.pop_nest(); // null paragraphs are ignored
            } else {
                self.line_break(false);
                // etex.ch: LR_save (eTeX_aux) of the interrupted paragraph
                if self.cur_list.etex_aux_field != NULL {
                    self.flush_list(self.cur_list.etex_aux_field);
                    self.cur_list.etex_aux_field = NULL;
                }
            }
            self.normal_paragraph();
            self.error_count = 0;
        }
    }

    /// §1099 `begin_insert_or_adjust`: starts `\insert<n>{` or
    /// `\vadjust{` (number 255) in internal vertical mode.
    ///
    /// Example: `\insert100{` -> `saved(0)=100`, group `insert_group`.
    pub fn begin_insert_or_adjust(&mut self) {
        if self.cur_cmd == VADJUST {
            self.cur_val = 255;
        } else {
            self.scan_eight_bit_int();
            if self.cur_val == 255 {
                self.print_err("You can't ");
                self.print_esc("insert");
                self.print_int(255);
                self.help(&["I'm changing to \\insert0; box 255 is special."]);
                self.error();
                self.cur_val = 0;
            }
        }
        self.set_saved(0, self.cur_val);
        self.save_ptr += 1;
        self.new_save_level(INSERT_GROUP);
        self.scan_left_brace();
        self.normal_paragraph();
        self.push_nest();
        self.cur_list.mode_field = -VMODE;
        self.cur_list.aux_field.set_sc(IGNORE_DEPTH);
    }

    /// §1101 (etex.ch) `make_mark`: appends a mark node with the expanded
    /// token list; `\marks n` (`cur_chr<>0`) scans the mark class `n`.
    ///
    /// Example: `\mark{x}` -> mark node with `mark_ptr=def_ref`, class 0;
    /// `\marks3{x}` -> class 3.
    pub fn make_mark(&mut self) {
        // p: new node
        let c; // the mark class
        if self.cur_chr == 0 {
            c = 0;
        } else {
            self.scan_register_num();
            c = self.cur_val;
        }
        // tex.web: `p:=scan_toks(false,true)`; the value is overwritten at
        // once (the list is in `def_ref`)
        let _ = self.scan_toks(false, true);
        let p = self.get_node(SMALL_NODE_SIZE);
        self.set_mark_class(p, c);
        self.set_type(p, MARK_NODE);
        self.set_subtype(p, 0); // the subtype is not used
        self.set_mark_ptr(p, self.def_ref);
        self.set_link(self.cur_list.tail_field, p);
        self.cur_list.tail_field = p;
    }

    /// §1103 `append_penalty`: appends a penalty node for `\penalty<n>`.
    ///
    /// Example: `\penalty-10000` in vmode -> penalty node, then `build_page`.
    pub fn append_penalty(&mut self) {
        self.scan_int();
        let n = self.new_penalty(self.cur_val);
        self.tail_append(n);
        if self.cur_list.mode_field == VMODE {
            self.build_page();
        }
    }

    /// §1105 `delete_last`: `\unpenalty`, `\unkern`, `\unskip` remove the
    /// last node if its type is `cur_chr` (not out of a discretionary).
    ///
    /// Example: `\unskip` after glue -> the glue node is flushed.
    pub fn delete_last(&mut self) {
        // p, q, r, fm (etex.ch): in `fetch_effective_tail` (§1080)
        if (self.cur_list.mode_field == VMODE)
            && (self.cur_list.tail_field == self.cur_list.head_field)
        {
            // §1106 Apologize for inability to do the operation now,
            // unless \unskip follows non-glue
            if (self.cur_chr != GLUE_NODE) || (self.last_glue != MAX_HALFWORD) {
                self.you_cant();
                self.help(&[
                    "Sorry...I usually can't take things from the current page.",
                    "Try `I\\vskip-\\lastskip' instead.",
                ]);
                if self.cur_chr == KERN_NODE {
                    self.help_line[0] = "Try `I\\kern-\\lastkern' instead.";
                } else if self.cur_chr != GLUE_NODE {
                    self.help_line[0] = "Perhaps you can make the output routine do it.";
                }
                self.error();
            }
        } else {
            let tx = self.find_effective_tail(); // check_effective_tail (etex.ch)
            if !self.is_char_node(tx) {
                if self.type_(tx) == self.cur_chr {
                    if !self.fetch_effective_tail(tx) {
                        return;
                    }
                    self.flush_node_list(tx);
                }
            }
        }
    }

    /// §1080 (etex.ch) `fetch_effective_tail_eTeX`: detaches the effective
    /// tail node `tx` (found by `find_effective_tail`) from the current
    /// list, dropping a final `\beginM` `\endM` pair around it. Returns
    /// `false` (the macro's `#` exit, `goto done`/`return`) when `tx` is
    /// part of a discretionary, leaving the list unchanged.
    /// Example: list `a, box, \endM` -> `true`, list `a, \endM`.
    pub fn fetch_effective_tail(&mut self, tx: i32) -> bool {
        let mut p: i32 = NULL; // runs through the current list
        let mut q: i32 = self.cur_list.head_field; // runs ahead of `p`
        let mut r: i32; // running behind `p`
        let mut fm: bool; // a final `\beginM` `\endM` node pair?
        loop {
            r = p;
            p = q;
            fm = false;
            if !self.is_char_node(q) {
                if self.type_(q) == DISC_NODE {
                    for _m in 1..=self.replace_count(q) {
                        p = self.link(p);
                    }
                    if p == tx {
                        return false;
                    }
                } else if (self.type_(q) == MATH_NODE) && (self.subtype(q) == BEGIN_M_CODE) {
                    fm = true;
                }
            }
            q = self.link(p);
            if q == tx {
                break; // found r->p->q=tx
            }
        }
        q = self.link(tx);
        self.set_link(p, q);
        self.set_link(tx, NULL);
        if q == NULL {
            if fm {
                self.confusion("tail1");
            } else {
                self.cur_list.tail_field = p;
            }
        } else if fm {
            // r->p=begin_M->q=end_M
            self.cur_list.tail_field = r;
            self.set_link(r, NULL);
            self.flush_node_list(p);
        }
        true
    }

    /// §1110 (etex.ch) `unpackage`: `\unhbox`, `\unhcopy`, `\unvbox`,
    /// `\unvcopy` append the contents of a box register to the current list.
    ///
    /// Example: `\unhbox0` in hmode -> list of box 0 appended, box 0 void.
    /// etex.ch: `\pagediscards` / `\splitdiscards` (`cur_chr>copy_code`)
    /// append the saved list `disc_ptr[cur_chr]` and empty it (§1598).
    pub fn unpackage(&mut self) {
        // p: the box; c: should we copy?
        'done: {
            if self.cur_chr > COPY_CODE {
                // §1598 Handle saved items and goto done (etex.ch)
                let tail = self.cur_list.tail_field;
                self.set_link(tail, self.disc_ptr[self.cur_chr]);
                self.disc_ptr[self.cur_chr] = NULL;
                break 'done;
            }
            let c = self.cur_chr;
            self.scan_register_num(); // etex.ch
            let p = self.fetch_box(); // etex.ch
            if p == NULL {
                return;
            }
            let m = self.cur_list.mode_field.abs();
            if (m == MMODE)
                || ((m == VMODE) && (self.type_(p) != VLIST_NODE))
                || ((m == HMODE) && (self.type_(p) != HLIST_NODE))
            {
                self.print_err("Incompatible list can't be unboxed");
                self.help(&[
                    "Sorry, Pandora. (You sneaky devil.)",
                    "I refuse to unbox an \\hbox in vertical mode or vice versa.",
                    "And I can't open any boxes in math mode.",
                ]);
                self.error();
                return;
            }
            if c == COPY_CODE {
                let l = self.copy_node_list(self.list_ptr(p));
                self.set_link(self.cur_list.tail_field, l);
            } else {
                self.set_link(self.cur_list.tail_field, self.list_ptr(p));
                self.change_box(NULL); // etex.ch
                self.free_node(p, BOX_NODE_SIZE);
            }
        }
        // done: (etex.ch)
        while self.link(self.cur_list.tail_field) != NULL {
            self.cur_list.tail_field = self.link(self.cur_list.tail_field);
        }
    }

    /// §1113 `append_italic_correction`: `\/` after a character appends
    /// a kern of its italic correction.
    ///
    /// Example: `f\/` -> explicit kern of `char_italic` of `f`.
    pub fn append_italic_correction(&mut self) {
        // p: char_node at the tail of the current list
        let p: i32;
        // f: the font in the char_node
        let f: i32;
        let tail = self.cur_list.tail_field;
        if tail != self.cur_list.head_field {
            if self.is_char_node(tail) {
                p = tail;
            } else if self.type_(tail) == LIGATURE_NODE {
                p = self.lig_char(tail);
            } else {
                return;
            }
            f = self.font(p);
            let k = self.new_kern(self.char_italic(f, self.char_info(f, self.character(p))));
            self.tail_append(k);
            self.set_subtype(self.cur_list.tail_field, EXPLICIT);
        }
    }

    /// §1117 `append_discretionary`: `\-` appends a discretionary with the
    /// font's hyphen char; `\discretionary` starts its first sublist.
    ///
    /// Example: `\-` -> disc node with `pre_break` = hyphen character.
    pub fn append_discretionary(&mut self) {
        // c: hyphen character
        let c: i32;
        let d = self.new_disc();
        self.tail_append(d);
        if self.cur_chr == 1 {
            c = self.hyphen_char[self.cur_font()];
            if c >= 0 {
                if c < 256 {
                    let ch = self.new_character(self.cur_font(), c);
                    self.set_pre_break(self.cur_list.tail_field, ch);
                }
            }
        } else {
            self.save_ptr += 1;
            self.set_saved(-1, 0);
            self.new_save_level(DISC_GROUP);
            self.scan_left_brace();
            self.push_nest();
            self.cur_list.mode_field = -HMODE;
            self.cur_list.aux_field.set_lh(1000);
        }
    }

    /// §1119 `build_discretionary`: at the `}` of a discretionary sublist,
    /// stores it as pre-break, post-break or replacement (§1120–§1121).
    ///
    /// Example: third `}` of `\discretionary{a}{b}{c}` -> `replace_count=1`.
    pub fn build_discretionary(&mut self) {
        // p, q: for link manipulation; n: length of discretionary list
        let mut p: i32;
        let mut q: i32;
        let mut n: i32;
        self.unsave();
        // §1121 Prune the current list, if necessary, until it contains
        // only char_node, kern_node, hlist_node, vlist_node, rule_node, and
        // ligature_node items; set n to the length of the list, and set q
        // to the list's tail
        q = self.cur_list.head_field;
        p = self.link(q);
        n = 0;
        'done: {
            while p != NULL {
                if !self.is_char_node(p) {
                    if self.type_(p) > RULE_NODE {
                        if self.type_(p) != KERN_NODE {
                            if self.type_(p) != LIGATURE_NODE {
                                self.print_err("Improper discretionary list");
                                self.help(&[
                                    "Discretionary lists must contain only boxes and kerns.",
                                ]);
                                self.error();
                                self.begin_diagnostic();
                                self.print_nl(
                                    "The following discretionary sublist has been deleted:",
                                );
                                self.show_box(p);
                                self.end_diagnostic(true);
                                self.flush_node_list(p);
                                self.set_link(q, NULL);
                                break 'done;
                            }
                        }
                    }
                }
                q = p;
                p = self.link(q);
                n += 1;
            }
        }
        // done:
        p = self.link(self.cur_list.head_field);
        self.pop_nest();
        match self.saved(-1) {
            0 => self.set_pre_break(self.cur_list.tail_field, p),
            1 => self.set_post_break(self.cur_list.tail_field, p),
            2 => {
                // §1120 Attach list p to the current list, and record its
                // length; then finish up and return
                if (n > 0) && (self.cur_list.mode_field.abs() == MMODE) {
                    self.print_err("Illegal math ");
                    self.print_esc("discretionary");
                    self.help(&[
                        "Sorry: The third part of a discretionary break must be",
                        "empty, in math formulas. I had to delete your third part.",
                    ]);
                    self.flush_node_list(p);
                    n = 0;
                    self.error();
                } else {
                    self.set_link(self.cur_list.tail_field, p);
                }
                if n <= MAX_QUARTERWORD {
                    self.set_replace_count(self.cur_list.tail_field, n);
                } else {
                    self.print_err("Discretionary list is too long");
                    self.help(&[
                        "Wow---I never thought anybody would tweak me here.",
                        "You can't seriously need such a huge discretionary list?",
                    ]);
                    self.error();
                }
                if n > 0 {
                    self.cur_list.tail_field = q;
                }
                self.save_ptr -= 1;
                return;
            }
            _ => {} // there are no other cases
        }
        self.set_saved(-1, self.saved(-1) + 1);
        self.new_save_level(DISC_GROUP);
        self.scan_left_brace();
        self.push_nest();
        self.cur_list.mode_field = -HMODE;
        self.cur_list.aux_field.set_lh(1000);
    }

    /// §1123 `make_accent`: `\accent<n><char>` builds the accent over the
    /// next character with kerns (§1124–§1125), using `real` arithmetic
    /// for the slant correction.
    ///
    /// Example: `\accent"7F a` -> kern, (shifted) accent, kern, `a`.
    pub fn make_accent(&mut self) {
        // s, t: amount of slant
        let s: f64;
        let t: f64;
        // p, q, r: character, box, and kern nodes
        let mut p: i32;
        let mut q: i32;
        let r: i32;
        // f: relevant font
        let mut f: i32;
        // a, h, x, w, delta: heights and widths, as explained above
        let a: i32;
        let h: i32;
        let x: i32;
        let w: i32;
        let delta: i32;
        self.scan_char_num();
        f = self.cur_font();
        p = self.new_character(f, self.cur_val);
        if p != NULL {
            x = self.x_height(f);
            s = self.slant(f) as f64 / float_constant(65536);
            a = self.char_width(f, self.char_info(f, self.character(p)));
            self.do_assignments();
            // §1124 Create a character node q for the next character, but
            // set q:=null if problems arise
            q = NULL;
            f = self.cur_font();
            if (self.cur_cmd == LETTER)
                || (self.cur_cmd == OTHER_CHAR)
                || (self.cur_cmd == CHAR_GIVEN)
            {
                q = self.new_character(f, self.cur_chr);
            } else if self.cur_cmd == CHAR_NUM {
                self.scan_char_num();
                q = self.new_character(f, self.cur_val);
            } else {
                self.back_input();
            }
            if q != NULL {
                // §1125 Append the accent with appropriate kerns, then set
                // p:=q
                t = self.slant(f) as f64 / float_constant(65536);
                let i = self.char_info(f, self.character(q));
                w = self.char_width(f, i);
                h = self.char_height(f, height_depth(i));
                if h != x {
                    // the accent must be shifted up or down
                    p = self.hpack(p, 0, ADDITIONAL);
                    self.set_shift_amount(p, x - h);
                }
                delta = round((w - a) as f64 / float_constant(2) + h as f64 * t - x as f64 * s);
                r = self.new_kern(delta);
                self.set_subtype(r, ACC_KERN);
                self.set_link(self.cur_list.tail_field, r);
                self.set_link(r, p);
                self.cur_list.tail_field = self.new_kern(-a - delta);
                self.set_subtype(self.cur_list.tail_field, ACC_KERN);
                self.set_link(p, self.cur_list.tail_field);
                p = q;
            }
            self.set_link(self.cur_list.tail_field, p);
            self.cur_list.tail_field = p;
            self.cur_list.aux_field.set_lh(1000);
        }
    }

    /// §1127 `align_error`: `&`, `\cr` or `\span` outside an alignment
    /// (§1128), or with unbalanced braces: inserts `{` or `}`.
    ///
    /// Example: `&` with `align_state=1000000` -> `! Misplaced alignment tab character &.`
    pub fn align_error(&mut self) {
        if self.align_state.abs() > 2 {
            // §1128 Express consternation over the fact that no alignment
            // is in progress
            self.print_err("Misplaced ");
            self.print_cmd_chr(self.cur_cmd, self.cur_chr);
            if self.cur_tok == TAB_TOKEN + b'&' as i32 {
                self.help(&[
                    "I can't figure out why you would want to use a tab mark",
                    "here. If you just want an ampersand, the remedy is",
                    "simple: Just type `I\\&' now. But if some right brace",
                    "up above has ended a previous alignment prematurely,",
                    "you're probably due for more error messages, and you",
                    "might try typing `S' now just to see what is salvageable.",
                ]);
            } else {
                self.help(&[
                    "I can't figure out why you would want to use a tab mark",
                    "or \\cr or \\span just now. If something like a right brace",
                    "up above has ended a previous alignment prematurely,",
                    "you're probably due for more error messages, and you",
                    "might try typing `S' now just to see what is salvageable.",
                ]);
            }
            self.error();
        } else {
            self.back_input();
            if self.align_state < 0 {
                self.print_err("Missing { inserted");
                self.align_state += 1;
                self.cur_tok = LEFT_BRACE_TOKEN + b'{' as i32;
            } else {
                self.print_err("Missing } inserted");
                self.align_state -= 1;
                self.cur_tok = RIGHT_BRACE_TOKEN + b'}' as i32;
            }
            self.help(&[
                "I've put in what seems to be necessary to fix",
                "the current column of the current alignment.",
                "Try to go on, since this might almost work.",
            ]);
            self.ins_error();
        }
    }

    /// §1129 `no_align_error`: `\noalign` in the wrong place.
    ///
    /// Example: `\noalign` in a paragraph -> `! Misplaced \noalign.`
    pub fn no_align_error(&mut self) {
        self.print_err("Misplaced ");
        self.print_esc("noalign");
        self.help(&[
            "I expect to see \\noalign only after the \\cr of",
            "an alignment. Proceed, and I'll ignore this case.",
        ]);
        self.error();
    }

    /// §1129 `omit_error`: `\omit` in the wrong place.
    ///
    /// Example: `\omit` in a paragraph -> `! Misplaced \omit.`
    pub fn omit_error(&mut self) {
        self.print_err("Misplaced ");
        self.print_esc("omit");
        self.help(&[
            "I expect to see \\omit only after tab marks or the \\cr of",
            "an alignment. Proceed, and I'll ignore this case.",
        ]);
        self.error();
    }

    /// §1131 `do_endv`: the end of a `v_template`: finishes the column
    /// (and row) of the current alignment, after checking that the
    /// template is not interwoven with another.
    ///
    /// Example: `endv` in `align_group` -> `fin_col`, maybe `fin_row`.
    pub fn do_endv(&mut self) {
        self.base_ptr = self.input_ptr;
        self.input_stack[self.base_ptr] = self.cur_input;
        while (self.input_stack[self.base_ptr].index_field != V_TEMPLATE)
            && (self.input_stack[self.base_ptr].loc_field == NULL)
            && (self.input_stack[self.base_ptr].state_field == TOKEN_LIST)
        {
            self.base_ptr -= 1;
        }
        if (self.input_stack[self.base_ptr].index_field != V_TEMPLATE)
            || (self.input_stack[self.base_ptr].loc_field != NULL)
            || (self.input_stack[self.base_ptr].state_field != TOKEN_LIST)
        {
            self.fatal_error("(interwoven alignment preambles are not allowed)");
        }
        if self.cur_group == ALIGN_GROUP {
            self.end_graf();
            if self.fin_col() {
                self.fin_row();
            }
        } else {
            self.off_save();
        }
    }

    /// §1135 `cs_error`: `\endcsname` without `\csname`.
    ///
    /// Example: `\endcsname` -> `! Extra \endcsname.`
    pub fn cs_error(&mut self) {
        self.print_err("Extra ");
        self.print_esc("endcsname");
        self.help(&["I'm ignoring this, since I wasn't doing a \\csname."]);
        self.error();
    }
}
