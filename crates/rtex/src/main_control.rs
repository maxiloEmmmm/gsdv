//! [46] The chief executive (tex.web §1029–§1054).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §1030 the labels of `main_control`, which jumps among them with
/// `goto`; each state below is one label (`main_loop_move+2` is
/// `MainLoopMove2`, and so on).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Label {
    /// `big_switch`: branch on the next token of input.
    BigSwitch,
    /// `reswitch`: branch on the token already in `cur_cmd`/`cur_chr`.
    Reswitch,
    /// `main_loop`: typeset a string of consecutive characters (§1034).
    MainLoop,
    /// `main_loop_wrapup`: finish a character or ligature (§1035).
    MainLoopWrapup,
    /// `main_loop_move`: advance the ligature cursor (§1036).
    MainLoopMove,
    /// `main_loop_move+1`.
    MainLoopMove1,
    /// `main_loop_move+2`.
    MainLoopMove2,
    /// `main_loop_move_lig`: advance past a generated ligature (§1037).
    MainLoopMoveLig,
    /// `main_loop_lookahead`: bring in another character, if any (§1038).
    MainLoopLookahead,
    /// `main_loop_lookahead+1`.
    MainLoopLookahead1,
    /// `main_lig_loop`: check for ligatures or kerning (§1039).
    MainLigLoop,
    /// `main_lig_loop+1`.
    MainLigLoop1,
    /// `main_lig_loop+2`.
    MainLigLoop2,
    /// `append_normal_space`: append a normal inter-word space (§1041).
    AppendNormalSpace,
    /// `exit`: leave `main_control`.
    Exit,
}

impl Globals {
    /// §1030 `main_control`: governs TeX's activities, dispatching every
    /// command through the big `case` of §1045 and typesetting characters
    /// in the inner loop of §1034–§1040.
    /// Example: `\count1=5 \end` -> one assignment, then exit at `\end`.
    pub fn main_control(&mut self) {
        if self.every_job() != NULL {
            self.begin_token_list(self.every_job(), EVERY_JOB_TEXT);
        }
        let mut l = Label::BigSwitch;
        loop {
            l = match l {
                Label::BigSwitch => {
                    self.get_x_token();
                    Label::Reswitch
                }
                Label::Reswitch => {
                    // §1031 Give diagnostic information, if requested
                    if self.interrupt != 0 && self.ok_to_interrupt {
                        self.back_input();
                        self.check_interrupt();
                        Label::BigSwitch
                    } else {
                        #[cfg(feature = "debug")]
                        if self.panicking {
                            self.check_mem(false);
                        }
                        if self.tracing_commands() > 0 {
                            self.show_cur_cmd_chr();
                        }
                        self.big_case()
                    }
                }
                Label::MainLoop => {
                    // §1034 Append character cur_chr and the following characters
                    // (if any) to the current hlist in the current font; goto
                    // reswitch when a non-character has been fetched
                    self.adjust_space_factor();
                    self.main_f = self.cur_font();
                    self.bchar = self.font_bchar[self.main_f];
                    self.false_bchar = self.font_false_bchar[self.main_f];
                    if self.cur_list.mode_field > 0
                        && self.language() != self.cur_list.aux_field.rh()
                    {
                        self.fix_language();
                    }
                    self.lig_stack = self.fast_get_avail();
                    self.set_font(self.lig_stack, self.main_f);
                    self.cur_l = qi(self.cur_chr);
                    self.set_character(self.lig_stack, self.cur_l);
                    self.cur_q = self.cur_list.tail_field;
                    if self.cancel_boundary {
                        self.cancel_boundary = false;
                        self.main_k = NON_ADDRESS;
                    } else {
                        self.main_k = self.bchar_label[self.main_f];
                    }
                    if self.main_k == NON_ADDRESS {
                        Label::MainLoopMove2 // no left boundary processing
                    } else {
                        self.cur_r = self.cur_l;
                        self.cur_l = NON_CHAR;
                        Label::MainLigLoop1 // begin with cursor after left boundary
                    }
                }
                Label::MainLoopWrapup => {
                    // §1035 Make a ligature node, if ligature_present; insert a
                    // null discretionary, if appropriate
                    self.wrapup(self.rt_hit);
                    Label::MainLoopMove
                }
                Label::MainLoopMove => {
                    // §1036 If the cursor is immediately followed by the right
                    // boundary, goto reswitch; ...
                    if self.lig_stack == NULL {
                        Label::Reswitch
                    } else {
                        self.cur_q = self.cur_list.tail_field;
                        self.cur_l = self.character(self.lig_stack);
                        Label::MainLoopMove1
                    }
                }
                Label::MainLoopMove1 => {
                    if !self.is_char_node(self.lig_stack) {
                        Label::MainLoopMoveLig
                    } else {
                        Label::MainLoopMove2
                    }
                }
                Label::MainLoopMove2 => {
                    if self.cur_chr < self.font_bc[self.main_f]
                        || self.cur_chr > self.font_ec[self.main_f]
                    {
                        self.char_warning(self.main_f, self.cur_chr);
                        self.free_avail(self.lig_stack);
                        Label::BigSwitch
                    } else {
                        self.main_i = self.char_info(self.main_f, self.cur_l);
                        if !char_exists(self.main_i) {
                            self.char_warning(self.main_f, self.cur_chr);
                            self.free_avail(self.lig_stack);
                            Label::BigSwitch
                        } else {
                            let t = self.cur_list.tail_field;
                            self.set_link(t, self.lig_stack);
                            self.cur_list.tail_field = self.lig_stack;
                            Label::MainLoopLookahead // main_loop_lookahead is next
                        }
                    }
                }
                Label::MainLoopMoveLig => {
                    // §1037 Move the cursor past a pseudo-ligature, then goto
                    // main_loop_lookahead or main_lig_loop
                    self.main_p = self.lig_ptr(self.lig_stack);
                    if self.main_p > NULL {
                        self.tail_append(self.main_p); // append a single character
                    }
                    self.temp_ptr = self.lig_stack;
                    self.lig_stack = self.link(self.temp_ptr);
                    self.free_node(self.temp_ptr, SMALL_NODE_SIZE);
                    self.main_i = self.char_info(self.main_f, self.cur_l);
                    self.ligature_present = true;
                    if self.lig_stack == NULL {
                        if self.main_p > NULL {
                            Label::MainLoopLookahead
                        } else {
                            self.cur_r = self.bchar;
                            Label::MainLigLoop
                        }
                    } else {
                        self.cur_r = self.character(self.lig_stack);
                        Label::MainLigLoop
                    }
                }
                Label::MainLoopLookahead => {
                    // §1038 Look ahead for another character, or leave lig_stack
                    // empty if there's none there
                    self.get_next(); // set only cur_cmd and cur_chr, for speed
                    if self.cur_cmd == LETTER
                        || self.cur_cmd == OTHER_CHAR
                        || self.cur_cmd == CHAR_GIVEN
                    {
                        Label::MainLoopLookahead1
                    } else {
                        self.x_token(); // now expand and set cur_cmd, cur_chr, cur_tok
                        if self.cur_cmd == LETTER
                            || self.cur_cmd == OTHER_CHAR
                            || self.cur_cmd == CHAR_GIVEN
                        {
                            Label::MainLoopLookahead1
                        } else if self.cur_cmd == CHAR_NUM {
                            self.scan_char_num();
                            self.cur_chr = self.cur_val;
                            Label::MainLoopLookahead1
                        } else {
                            if self.cur_cmd == NO_BOUNDARY {
                                self.bchar = NON_CHAR;
                            }
                            self.cur_r = self.bchar;
                            self.lig_stack = NULL;
                            Label::MainLigLoop
                        }
                    }
                }
                Label::MainLoopLookahead1 => {
                    self.adjust_space_factor();
                    self.lig_stack = self.fast_get_avail();
                    self.set_font(self.lig_stack, self.main_f);
                    self.cur_r = qi(self.cur_chr);
                    self.set_character(self.lig_stack, self.cur_r);
                    if self.cur_r == self.false_bchar {
                        self.cur_r = NON_CHAR; // this prevents spurious ligatures
                    }
                    Label::MainLigLoop
                }
                Label::MainLigLoop => {
                    // §1039 If there's a ligature/kern command relevant to cur_l and
                    // cur_r, adjust the text appropriately; exit to main_loop_wrapup
                    if char_tag(self.main_i) != LIG_TAG || self.cur_r == NON_CHAR {
                        Label::MainLoopWrapup
                    } else {
                        self.main_k = self.lig_kern_start(self.main_f, self.main_i);
                        self.main_j = self.font_info[self.main_k];
                        if skip_byte(self.main_j) <= STOP_FLAG {
                            Label::MainLigLoop2
                        } else {
                            self.main_k = self.lig_kern_restart(self.main_f, self.main_j);
                            Label::MainLigLoop1
                        }
                    }
                }
                Label::MainLigLoop1 => {
                    self.main_j = self.font_info[self.main_k];
                    Label::MainLigLoop2
                }
                Label::MainLigLoop2 => {
                    if next_char(self.main_j) == self.cur_r && skip_byte(self.main_j) <= STOP_FLAG {
                        self.do_lig_kern_command()
                    } else if skip_byte(self.main_j) == qi(0) {
                        self.main_k += 1;
                        Label::MainLigLoop1
                    } else if skip_byte(self.main_j) >= STOP_FLAG {
                        Label::MainLoopWrapup
                    } else {
                        self.main_k += qo(skip_byte(self.main_j)) + 1;
                        Label::MainLigLoop1
                    }
                }
                Label::AppendNormalSpace => {
                    // §1041 Append a normal inter-word space to the current list,
                    // then goto big_switch
                    if self.space_skip() == ZERO_GLUE {
                        self.find_font_glue(); // §1042
                        self.temp_ptr = self.new_glue(self.main_p);
                    } else {
                        self.temp_ptr = self.new_param_glue(SPACE_SKIP_CODE);
                    }
                    let t = self.cur_list.tail_field;
                    self.set_link(t, self.temp_ptr);
                    self.cur_list.tail_field = self.temp_ptr;
                    Label::BigSwitch
                }
                Label::Exit => return,
            };
        }
    }

    /// §1043 `app_space`: handles spaces when `space_factor<>1000`.
    /// Example: after a period (`\sfcode`=3000) the space stretches more.
    pub fn app_space(&mut self) {
        let q;
        let sf = self.cur_list.aux_field.lh();
        if sf >= 2000 && self.xspace_skip() != ZERO_GLUE {
            q = self.new_param_glue(XSPACE_SKIP_CODE);
        } else {
            if self.space_skip() != ZERO_GLUE {
                self.main_p = self.space_skip();
            } else {
                self.find_font_glue();
            }
            self.main_p = self.new_spec(self.main_p);
            // §1044 Modify the glue specification in main_p according to the
            // space factor
            if sf >= 2000 {
                let e = self.extra_space(self.cur_font());
                self.set_width(self.main_p, self.width(self.main_p) + e);
            }
            let st = self.xn_over_d(self.stretch(self.main_p), sf, 1000);
            self.set_stretch(self.main_p, st);
            let sh = self.xn_over_d(self.shrink(self.main_p), 1000, sf);
            self.set_shrink(self.main_p, sh);
            q = self.new_glue(self.main_p);
            self.set_glue_ref_count(self.main_p, NULL);
        }
        let t = self.cur_list.tail_field;
        self.set_link(t, q);
        self.cur_list.tail_field = q;
    }

    /// §1047 `insert_dollar_sign`: a math-only command appeared outside
    /// math mode (or vice versa).
    /// Example: `x^2` in text -> `! Missing $ inserted.`
    pub fn insert_dollar_sign(&mut self) {
        self.back_input();
        self.cur_tok = MATH_SHIFT_TOKEN + b'$' as i32;
        self.print_err("Missing $ inserted");
        self.help(&[
            "I've inserted a begin-math/end-math symbol since I think",
            "you left one out. Proceed, with fingers crossed.",
        ]);
        self.ins_error();
    }

    /// §1049 `you_cant`: prints "You can't use `x' in y mode".
    pub fn you_cant(&mut self) {
        self.print_err("You can't use `");
        self.print_cmd_chr(self.cur_cmd, self.cur_chr);
        self.print("' in ");
        self.print_mode(self.cur_list.mode_field);
    }

    /// §1050 `report_illegal_case`: a command in a mode where it is forbidden.
    /// Example: `\lastskip` alone -> `! You can't use `\lastskip' in vertical mode.`
    pub fn report_illegal_case(&mut self) {
        self.you_cant();
        self.help(&[
            "Sorry, but I'm not programmed to handle this case;",
            "I'll just pretend that you didn't ask for it.",
            "If you're in the wrong mode, you might be able to",
            "return to the right one by typing `I}' or `I$' or `I\\par'.",
        ]);
        self.error();
    }

    /// §1051 `privileged`: is the current mode non-inner?
    pub fn privileged(&mut self) -> bool {
        if self.cur_list.mode_field > 0 {
            true
        } else {
            self.report_illegal_case();
            false
        }
    }

    /// §1054 `its_all_over`: do this when `\end` or `\dump` occurs; `true`
    /// if TeX may stop now.
    /// Example: `\end` with an empty page -> `true`.
    pub fn its_all_over(&mut self) -> bool {
        if self.privileged() {
            if PAGE_HEAD == self.page_tail
                && self.cur_list.head_field == self.cur_list.tail_field
                && self.dead_cycles == 0
            {
                return true;
            }
            self.back_input(); // we will try to end again after ejecting residual material
            let b = self.new_null_box();
            self.tail_append(b);
            self.set_width(self.cur_list.tail_field, self.hsize());
            let g = self.new_glue(FILL_GLUE);
            self.tail_append(g);
            let p = self.new_penalty(-0o10000000000);
            self.tail_append(p);
            self.build_page(); // append \hbox to \hsize{}\vfill\penalty-'10000000000
        }
        false
    }

    /// §1034 `adjust_space_factor`: sets `space_factor` from `sf_code(cur_chr)`.
    fn adjust_space_factor(&mut self) {
        self.main_s = self.sf_code(self.cur_chr);
        let sf = self.cur_list.aux_field.lh();
        if self.main_s == 1000 {
            self.cur_list.aux_field.set_lh(1000);
        } else if self.main_s < 1000 {
            if self.main_s > 0 {
                self.cur_list.aux_field.set_lh(self.main_s);
            }
        } else if sf < 1000 {
            self.cur_list.aux_field.set_lh(1000);
        } else {
            self.cur_list.aux_field.set_lh(self.main_s);
        }
    }

    /// §1035 `pack_lig(#)`: makes a ligature node for `cur_l`; `z` is
    /// `rt_hit` or `false`.
    fn pack_lig(&mut self, z: bool) {
        self.main_p = self.new_ligature(self.main_f, self.cur_l, self.link(self.cur_q));
        if self.lft_hit {
            self.set_subtype(self.main_p, 2);
            self.lft_hit = false;
        }
        if z && self.lig_stack == NULL {
            self.set_subtype(self.main_p, self.subtype(self.main_p) + 1);
            self.rt_hit = false;
        }
        self.set_link(self.cur_q, self.main_p);
        self.cur_list.tail_field = self.main_p;
        self.ligature_present = false;
    }

    /// §1035 `wrapup(#)`: finishes the character `cur_l`.
    fn wrapup(&mut self, z: bool) {
        if self.cur_l < NON_CHAR {
            if self.link(self.cur_q) > NULL
                && self.character(self.cur_list.tail_field) == qi(self.hyphen_char[self.main_f])
            {
                self.ins_disc = true;
            }
            if self.ligature_present {
                self.pack_lig(z);
            }
            if self.ins_disc {
                self.ins_disc = false;
                if self.cur_list.mode_field > 0 {
                    let d = self.new_disc();
                    self.tail_append(d);
                }
            }
        }
    }

    /// §1040 Do ligature or kern command, returning to `main_lig_loop` or
    /// `main_loop_wrapup` or `main_loop_move`.
    fn do_lig_kern_command(&mut self) -> Label {
        if op_byte(self.main_j) >= KERN_FLAG {
            self.wrapup(self.rt_hit);
            let k = self.char_kern(self.main_f, self.main_j);
            let n = self.new_kern(k);
            self.tail_append(n);
            return Label::MainLoopMove;
        }
        if self.cur_l == NON_CHAR {
            self.lft_hit = true;
        } else if self.lig_stack == NULL {
            self.rt_hit = true;
        }
        self.check_interrupt(); // allow a way out in case there's an infinite ligature loop
        match op_byte(self.main_j) {
            1 | 5 => {
                // =:|, =:|>
                self.cur_l = rem_byte(self.main_j);
                self.main_i = self.char_info(self.main_f, self.cur_l);
                self.ligature_present = true;
            }
            2 | 6 => {
                // |=:, |=:>
                self.cur_r = rem_byte(self.main_j);
                if self.lig_stack == NULL {
                    // right boundary character is being consumed
                    self.lig_stack = self.new_lig_item(self.cur_r);
                    self.bchar = NON_CHAR;
                } else if self.is_char_node(self.lig_stack) {
                    // link(lig_stack)=null
                    self.main_p = self.lig_stack;
                    self.lig_stack = self.new_lig_item(self.cur_r);
                    self.set_lig_ptr(self.lig_stack, self.main_p);
                } else {
                    self.set_character(self.lig_stack, self.cur_r);
                }
            }
            3 => {
                // |=:|
                self.cur_r = rem_byte(self.main_j);
                self.main_p = self.lig_stack;
                self.lig_stack = self.new_lig_item(self.cur_r);
                self.set_link(self.lig_stack, self.main_p);
            }
            7 | 11 => {
                // |=:|>, |=:|>>
                self.wrapup(false);
                self.cur_q = self.cur_list.tail_field;
                self.cur_l = rem_byte(self.main_j);
                self.main_i = self.char_info(self.main_f, self.cur_l);
                self.ligature_present = true;
            }
            _ => {
                // =:
                self.cur_l = rem_byte(self.main_j);
                self.ligature_present = true;
                if self.lig_stack == NULL {
                    return Label::MainLoopWrapup;
                } else {
                    return Label::MainLoopMove1;
                }
            }
        }
        if op_byte(self.main_j) > qi(4) && op_byte(self.main_j) != qi(7) {
            return Label::MainLoopWrapup;
        }
        if self.cur_l < NON_CHAR {
            return Label::MainLigLoop;
        }
        self.main_k = self.bchar_label[self.main_f];
        Label::MainLigLoop1
    }

    /// §1042 Find the glue specification, `main_p`, for text spaces in the
    /// current font.
    fn find_font_glue(&mut self) {
        let f = self.cur_font();
        self.main_p = self.font_glue[f];
        if self.main_p == NULL {
            self.main_p = self.new_spec(ZERO_GLUE);
            self.main_k = self.param_base[f] + SPACE_CODE;
            self.set_width(self.main_p, self.font_info[self.main_k].sc()); // that's space(cur_font)
            self.set_stretch(self.main_p, self.font_info[self.main_k + 1].sc()); // and space_stretch(cur_font)
            self.set_shrink(self.main_p, self.font_info[self.main_k + 2].sc()); // and space_shrink(cur_font)
            self.font_glue[f] = self.main_p;
        }
    }

    /// §1045 the big `case` of `main_control` on `abs(mode)+cur_cmd`;
    /// returns the label to continue at (`big_switch` by default).
    fn big_case(&mut self) -> Label {
        let am = self.cur_list.mode_field.abs();
        let c = self.cur_cmd;
        match (am, c) {
            (HMODE, LETTER) | (HMODE, OTHER_CHAR) | (HMODE, CHAR_GIVEN) => return Label::MainLoop,
            (HMODE, CHAR_NUM) => {
                self.scan_char_num();
                self.cur_chr = self.cur_val;
                return Label::MainLoop;
            }
            (HMODE, NO_BOUNDARY) => {
                self.get_x_token();
                if self.cur_cmd == LETTER
                    || self.cur_cmd == OTHER_CHAR
                    || self.cur_cmd == CHAR_GIVEN
                    || self.cur_cmd == CHAR_NUM
                {
                    self.cancel_boundary = true;
                }
                return Label::Reswitch;
            }
            (HMODE, SPACER) => {
                if self.cur_list.aux_field.lh() == 1000 {
                    return Label::AppendNormalSpace;
                } else {
                    self.app_space();
                }
            }
            (HMODE, EX_SPACE) | (MMODE, EX_SPACE) => return Label::AppendNormalSpace,
            // §1045 Cases of main_control that are not part of the inner loop
            (_, RELAX) | (VMODE, SPACER) | (MMODE, SPACER) | (MMODE, NO_BOUNDARY) => {}
            (_, IGNORE_SPACES) => {
                self.get_next_nonblank_noncall();
                return Label::Reswitch;
            }
            (VMODE, STOP) => {
                if self.its_all_over() {
                    return Label::Exit; // this is the only way out
                }
            }
            // §1048 Forbidden cases detected in main_control
            (VMODE, VMOVE)
            | (HMODE, HMOVE)
            | (MMODE, HMOVE)
            | (_, LAST_ITEM)
            | (VMODE, VADJUST) // §1098
            | (VMODE, ITAL_CORR) // §1111
            | (VMODE, EQ_NO) // §1144
            | (HMODE, EQ_NO) // §1144
            | (_, MAC_PARAM) => self.report_illegal_case(),
            // §1046 Math-only cases in non-math modes, or vice versa
            (VMODE | HMODE, SUP_MARK)
            | (VMODE | HMODE, SUB_MARK)
            | (VMODE | HMODE, MATH_CHAR_NUM)
            | (VMODE | HMODE, MATH_GIVEN)
            | (VMODE | HMODE, MATH_COMP)
            | (VMODE | HMODE, DELIM_NUM)
            | (VMODE | HMODE, LEFT_RIGHT)
            | (VMODE | HMODE, ABOVE)
            | (VMODE | HMODE, RADICAL)
            | (VMODE | HMODE, MATH_STYLE)
            | (VMODE | HMODE, MATH_CHOICE)
            | (VMODE | HMODE, VCENTER)
            | (VMODE | HMODE, NON_SCRIPT)
            | (VMODE | HMODE, MKERN)
            | (VMODE | HMODE, LIMIT_SWITCH)
            | (VMODE | HMODE, MSKIP)
            | (VMODE | HMODE, MATH_ACCENT)
            | (MMODE, ENDV)
            | (MMODE, PAR_END)
            | (MMODE, STOP)
            | (MMODE, VSKIP)
            | (MMODE, UN_VBOX)
            | (MMODE, VALIGN)
            | (MMODE, HRULE) => self.insert_dollar_sign(),
            // §1056 Cases of main_control that build boxes and lists
            (VMODE, HRULE) | (HMODE, VRULE) | (MMODE, VRULE) => {
                let r = self.scan_rule_spec();
                self.tail_append(r);
                if self.cur_list.mode_field.abs() == VMODE {
                    self.cur_list.aux_field.set_sc(IGNORE_DEPTH); // prev_depth:=ignore_depth
                } else if self.cur_list.mode_field.abs() == HMODE {
                    self.cur_list.aux_field.set_lh(1000); // space_factor:=1000
                }
            }
            // §1057
            (VMODE, VSKIP) | (HMODE, HSKIP) | (MMODE, HSKIP) | (MMODE, MSKIP) => self.append_glue(),
            (_, KERN) | (MMODE, MKERN) => self.append_kern(),
            // §1063
            (VMODE | HMODE, LEFT_BRACE) => self.new_save_level(SIMPLE_GROUP),
            (_, BEGIN_GROUP) => self.new_save_level(SEMI_SIMPLE_GROUP),
            (_, END_GROUP) => {
                if self.cur_group == SEMI_SIMPLE_GROUP {
                    self.unsave();
                } else {
                    self.off_save();
                }
            }
            // §1067
            (_, RIGHT_BRACE) => self.handle_right_brace(),
            // §1073
            (VMODE, HMOVE) | (HMODE, VMOVE) | (MMODE, VMOVE) => {
                let t = self.cur_chr;
                self.scan_normal_dimen();
                if t == 0 {
                    self.scan_box(self.cur_val);
                } else {
                    self.scan_box(-self.cur_val);
                }
            }
            (_, LEADER_SHIP) => self.scan_box(LEADER_FLAG - A_LEADERS + self.cur_chr),
            (_, MAKE_BOX) => self.begin_box(0),
            // §1090
            (VMODE, START_PAR) => self.new_graf(self.cur_chr > 0),
            (VMODE, LETTER)
            | (VMODE, OTHER_CHAR)
            | (VMODE, CHAR_NUM)
            | (VMODE, CHAR_GIVEN)
            | (VMODE, MATH_SHIFT)
            | (VMODE, UN_HBOX)
            | (VMODE, VRULE)
            | (VMODE, ACCENT)
            | (VMODE, DISCRETIONARY)
            | (VMODE, HSKIP)
            | (VMODE, VALIGN)
            | (VMODE, EX_SPACE)
            | (VMODE, NO_BOUNDARY) => {
                self.back_input();
                self.new_graf(true);
            }
            // §1092
            (HMODE, START_PAR) | (MMODE, START_PAR) => self.indent_in_hmode(),
            // §1094
            (VMODE, PAR_END) => {
                self.normal_paragraph();
                if self.cur_list.mode_field > 0 {
                    self.build_page();
                }
            }
            (HMODE, PAR_END) => {
                if self.align_state < 0 {
                    self.off_save(); // this tries to recover from an alignment that didn't end properly
                }
                self.end_graf(); // this takes us to the enclosing mode, if mode>0
                if self.cur_list.mode_field == VMODE {
                    self.build_page();
                }
            }
            (HMODE, STOP) | (HMODE, VSKIP) | (HMODE, HRULE) | (HMODE, UN_VBOX) | (HMODE, HALIGN) => {
                self.head_for_vmode()
            }
            // §1097
            (_, INSERT) | (HMODE, VADJUST) | (MMODE, VADJUST) => self.begin_insert_or_adjust(),
            (_, MARK) => self.make_mark(),
            // §1102
            (_, BREAK_PENALTY) => self.append_penalty(),
            // §1104
            (_, REMOVE_ITEM) => self.delete_last(),
            // §1109
            (VMODE, UN_VBOX) | (HMODE, UN_HBOX) | (MMODE, UN_HBOX) => self.unpackage(),
            // §1112
            (HMODE, ITAL_CORR) => self.append_italic_correction(),
            (MMODE, ITAL_CORR) => {
                let k = self.new_kern(0);
                self.tail_append(k);
            }
            // §1116
            (HMODE, DISCRETIONARY) | (MMODE, DISCRETIONARY) => self.append_discretionary(),
            // §1122
            (HMODE, ACCENT) => self.make_accent(),
            // §1126
            (_, CAR_RET) | (_, TAB_MARK) => self.align_error(),
            (_, NO_ALIGN) => self.no_align_error(),
            (_, OMIT) => self.omit_error(),
            // §1130
            (VMODE, HALIGN) => self.init_align(),
            (HMODE, VALIGN) => {
                // §1434 Cases of main_control for hmode+valign (etex.ch)
                if self.cur_chr > 0 {
                    if self.etex_enabled(self.texxet_en(), self.cur_cmd, self.cur_chr) {
                        let m = self.new_math(0, self.cur_chr);
                        self.tail_append(m);
                    }
                } else {
                    self.init_align();
                }
            }
            (MMODE, HALIGN) => {
                if self.privileged() {
                    if self.cur_group == MATH_SHIFT_GROUP {
                        self.init_align();
                    } else {
                        self.off_save();
                    }
                }
            }
            (VMODE, ENDV) | (HMODE, ENDV) => self.do_endv(),
            // §1134
            (_, END_CS_NAME) => self.cs_error(),
            // §1137
            (HMODE, MATH_SHIFT) => self.init_math(),
            // §1140
            (MMODE, EQ_NO) => {
                if self.privileged() {
                    if self.cur_group == MATH_SHIFT_GROUP {
                        self.start_eq_no();
                    } else {
                        self.off_save();
                    }
                }
            }
            // §1150
            (MMODE, LEFT_BRACE) => {
                let n = self.new_noad();
                self.tail_append(n);
                self.back_input();
                self.scan_math(nucleus(self.cur_list.tail_field));
            }
            // §1154
            (MMODE, LETTER) | (MMODE, OTHER_CHAR) | (MMODE, CHAR_GIVEN) => {
                self.set_math_char(ho(self.math_code(self.cur_chr)))
            }
            (MMODE, CHAR_NUM) => {
                self.scan_char_num();
                self.cur_chr = self.cur_val;
                self.set_math_char(ho(self.math_code(self.cur_chr)));
            }
            (MMODE, MATH_CHAR_NUM) => {
                self.scan_fifteen_bit_int();
                self.set_math_char(self.cur_val);
            }
            (MMODE, MATH_GIVEN) => self.set_math_char(self.cur_chr),
            (MMODE, DELIM_NUM) => {
                self.scan_twenty_seven_bit_int();
                self.set_math_char(self.cur_val / 0o10000);
            }
            // §1158
            (MMODE, MATH_COMP) => {
                let n = self.new_noad();
                self.tail_append(n);
                self.set_type(self.cur_list.tail_field, self.cur_chr);
                self.scan_math(nucleus(self.cur_list.tail_field));
            }
            (MMODE, LIMIT_SWITCH) => self.math_limit_switch(),
            // §1162
            (MMODE, RADICAL) => self.math_radical(),
            // §1164
            (MMODE, ACCENT) | (MMODE, MATH_ACCENT) => self.math_ac(),
            // §1167
            (MMODE, VCENTER) => {
                self.scan_spec(VCENTER_GROUP, false);
                self.normal_paragraph();
                self.push_nest();
                self.cur_list.mode_field = -VMODE;
                self.cur_list.aux_field.set_sc(IGNORE_DEPTH);
                if self.every_vbox() != NULL {
                    self.begin_token_list(self.every_vbox(), EVERY_VBOX_TEXT);
                }
            }
            // §1171
            (MMODE, MATH_STYLE) => {
                let n = self.new_style(self.cur_chr);
                self.tail_append(n);
            }
            (MMODE, NON_SCRIPT) => {
                let n = self.new_glue(ZERO_GLUE);
                self.tail_append(n);
                self.set_subtype(self.cur_list.tail_field, COND_MATH_GLUE);
            }
            (MMODE, MATH_CHOICE) => self.append_choices(),
            // §1175
            (MMODE, SUB_MARK) | (MMODE, SUP_MARK) => self.sub_sup(),
            // §1180
            (MMODE, ABOVE) => self.math_fraction(),
            // §1190
            (MMODE, LEFT_RIGHT) => self.math_left_right(),
            // §1193
            (MMODE, MATH_SHIFT) => {
                if self.cur_group == MATH_SHIFT_GROUP {
                    self.after_math();
                } else {
                    self.off_save();
                }
            }
            // §1210 Cases of main_control that don't depend on mode
            (_, TOKS_REGISTER)
            | (_, ASSIGN_TOKS)
            | (_, ASSIGN_INT)
            | (_, ASSIGN_DIMEN)
            | (_, ASSIGN_GLUE)
            | (_, ASSIGN_MU_GLUE)
            | (_, ASSIGN_FONT_DIMEN)
            | (_, ASSIGN_FONT_INT)
            | (_, SET_AUX)
            | (_, SET_PREV_GRAF)
            | (_, SET_PAGE_DIMEN)
            | (_, SET_PAGE_INT)
            | (_, SET_BOX_DIMEN)
            | (_, SET_SHAPE)
            | (_, DEF_CODE)
            | (_, DEF_FAMILY)
            | (_, SET_FONT)
            | (_, DEF_FONT)
            | (_, REGISTER)
            | (_, ADVANCE)
            | (_, MULTIPLY)
            | (_, DIVIDE)
            | (_, PREFIX)
            | (_, LET)
            | (_, SHORTHAND_DEF)
            | (_, READ_TO_CS)
            | (_, DEF)
            | (_, SET_BOX)
            | (_, HYPH_DATA)
            | (_, SET_INTERACTION) => self.prefixed_command(),
            // §1268
            (_, AFTER_ASSIGNMENT) => {
                self.get_token();
                self.after_token = self.cur_tok;
            }
            // §1271
            (_, AFTER_GROUP) => {
                self.get_token();
                self.save_for_after(self.cur_tok);
            }
            // §1274
            (_, IN_STREAM) => self.open_or_close_in(),
            // §1276
            (_, MESSAGE) => self.issue_message(),
            // §1285
            (_, CASE_SHIFT) => self.shift_case(),
            // §1290
            (_, XRAY) => self.show_whatever(),
            // §1347 Cases of main_control that are for extensions to TeX
            (_, EXTENSION) => self.do_extension(),
            _ => {}
        } // of the big case statement
        Label::BigSwitch
    }
}
