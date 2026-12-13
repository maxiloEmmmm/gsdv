//! [32] Shipping pages out (tex.web §592–§643).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §605 `movement_node_size`: number of words per entry in the down and right stacks
pub const MOVEMENT_NODE_SIZE: i32 = 3;
/// §616 (etex.ch) `reversed=1`: subtype for an `hlist_node` whose hlist has
/// been reversed
pub const REVERSED: i32 = 1;
/// §616 (etex.ch) `dlist=2`: subtype for an `hlist_node` from display math
/// mode
pub const DLIST: i32 = 2;
/// §616 (etex.ch) `left_to_right=0`: a text direction
pub const LEFT_TO_RIGHT: i32 = 0;
/// §616 (etex.ch) `right_to_left=1`: a text direction
pub const RIGHT_TO_LEFT: i32 = 1;
/// §608 `d_fixed`: `info` corresponding to a {down} that can't change
pub const D_FIXED: i32 = 6;
/// §608 `y_OK`: `info` corresponding to a {down} that can't become a `z`
pub const Y_OK: i32 = 4;
/// §608 `y_here`: `info` when the movement entry points to a `y` command
pub const Y_HERE: i32 = 1;
/// §608 `yz_OK`: `info` corresponding to an unconstrained {down} command
pub const YZ_OK: i32 = 3;
/// §608 `z_OK`: `info` corresponding to a {down} that can't become a `y`
pub const Z_OK: i32 = 5;
/// §608 `z_here`: `info` when the movement entry points to a `z` command
pub const Z_HERE: i32 = 2;
/// §611 `none_seen`: no `y_here` or `z_here` nodes have been encountered yet
pub const NONE_SEEN: i32 = 0;
/// §611 `y_seen`: we have seen `y_here` but not `z_here`
pub const Y_SEEN: i32 = 6;
/// §611 `z_seen`: we have seen `z_here` but not `y_here`
pub const Z_SEEN: i32 = 12;
/// §618 `move_past`: go to this label when advancing past glue or a rule
pub const MOVE_PAST: i32 = 13;
/// §618 `fin_rule`: go to this label to finish processing a rule
pub const FIN_RULE: i32 = 14;
/// §618 `next_p`: go to this label when finished with node `p`
pub const NEXT_P: i32 = 15;
/// §625 `billion==float_constant(1000000000)`: bound for `vet_glue`
pub const BILLION: f64 = 1000000000.0;

impl Globals {
    /// §616 (etex.ch) `box_lr(#)==(qo(subtype(#)))`: direction mode of a box.
    /// Example: a display box -> `dlist`.
    #[inline]
    pub fn box_lr(&self, p: i32) -> i32 {
        qo(self.subtype(p))
    }

    /// §616 (etex.ch) `set_box_lr(#)(#2)==subtype(#):=qi(#2)`.
    /// Example: `set_box_lr(b, dlist)` marks a display box.
    #[inline]
    pub fn set_box_lr(&mut self, p: i32, v: i32) {
        self.set_subtype(p, qi(v));
    }

    /// §616 (etex.ch) `reflected==1-cur_dir`: the opposite of `cur_dir`.
    /// Example: `cur_dir=left_to_right` -> `right_to_left`.
    #[inline]
    pub fn reflected(&self) -> i32 {
        1 - self.cur_dir
    }

    /// §625 (etex.ch) `round_glue`: computes the effective width `rule_wd`
    /// of glue node `p` inside box `this_box` and updates the glue rounding
    /// state `cur_g`/`cur_glue` (sets `g:=glue_ptr(p)`). Shared by
    /// `hlist_out` and `reverse` (§1461).
    /// Example: `\hskip 3pt` in a box with `glue_sign=normal` -> `rule_wd=3pt`.
    pub fn round_glue(
        &mut self,
        p: i32,
        this_box: i32,
        g_order: i32,
        g_sign: i32,
        cur_g: &mut i32,
        cur_glue: &mut f64,
    ) {
        self.g = self.glue_ptr(p);
        self.rule_wd = self.width(self.g) - *cur_g;
        if g_sign != NORMAL {
            if g_sign == STRETCHING {
                if self.stretch_order(self.g) == g_order {
                    *cur_glue += self.stretch(self.g) as f64;
                    let glue_temp = vet_glue(float(self.glue_set(this_box)) * *cur_glue);
                    *cur_g = round(glue_temp);
                }
            } else if self.shrink_order(self.g) == g_order {
                *cur_glue -= self.shrink(self.g) as f64;
                let glue_temp = vet_glue(float(self.glue_set(this_box)) * *cur_glue);
                *cur_g = round(glue_temp);
            }
        }
        self.rule_wd += *cur_g;
    }

    crate::mem_field!(
        /// §605 `location(#)==mem[#+2].int`: DVI byte number for a movement command.
        location, set_location, int, set_int, 2
    );

    /// §598 `dvi_out(#)`: put byte `x` into `dvi_buf`, swapping halves
    /// when `dvi_ptr` reaches `dvi_limit`.
    /// Example: `dvi_out(PUSH)` -> `dvi_buf[dvi_ptr-1]=141`.
    #[inline]
    pub fn dvi_out(&mut self, x: i32) {
        self.dvi_buf[self.dvi_ptr] = x as u8;
        self.dvi_ptr += 1;
        if self.dvi_ptr == self.dvi_limit {
            self.dvi_swap();
        }
    }

    /// §616 `synch_h`: make the DVI `h` agree with `cur_h` by a `right`
    /// movement. Example: `cur_h=10, dvi_h=4` -> `movement(6, right1)`.
    #[inline]
    pub fn synch_h(&mut self) {
        if self.cur_h != self.dvi_h {
            self.movement(self.cur_h - self.dvi_h, RIGHT1);
            self.dvi_h = self.cur_h;
        }
    }

    /// §616 `synch_v`: make the DVI `v` agree with `cur_v` by a `down`
    /// movement. Example: `cur_v=10, dvi_v=4` -> `movement(6, down1)`.
    #[inline]
    pub fn synch_v(&mut self) {
        if self.cur_v != self.dvi_v {
            self.movement(self.cur_v - self.dvi_v, DOWN1);
            self.dvi_v = self.cur_v;
        }
    }

    /// §597 `write_dvi`: output `dvi_buf[a..b]` to `dvi_file`.
    /// Example: `write_dvi(0, half_buf-1)` writes the first half buffer.
    pub fn write_dvi(&mut self, a: i32, b: i32) {
        for k in a..=b {
            self.dvi_file.write(&[self.dvi_buf[k]]);
        }
    }

    /// §598 `dvi_swap`: outputs half of the buffer.
    /// Example: `dvi_limit=dvi_buf_size` -> first half written, `dvi_ptr=0`.
    pub fn dvi_swap(&mut self) {
        if self.dvi_limit == DVI_BUF_SIZE {
            self.write_dvi(0, self.half_buf - 1);
            self.dvi_limit = self.half_buf;
            self.dvi_offset += DVI_BUF_SIZE;
            self.dvi_ptr = 0;
        } else {
            self.write_dvi(self.half_buf, DVI_BUF_SIZE - 1);
            self.dvi_limit = DVI_BUF_SIZE;
        }
        self.dvi_gone += self.half_buf;
    }

    /// §600 `dvi_four`: outputs four bytes in two's complement notation,
    /// without risking arithmetic overflow.
    /// Example: `dvi_four(-1)` -> bytes `255 255 255 255`.
    pub fn dvi_four(&mut self, mut x: i32) {
        if x >= 0 {
            self.dvi_out(x / 0o100000000);
        } else {
            x += 0o10000000000;
            x += 0o10000000000;
            self.dvi_out((x / 0o100000000) + 128);
        }
        x %= 0o100000000;
        self.dvi_out(x / 0o200000);
        x %= 0o200000;
        self.dvi_out(x / 0o400);
        self.dvi_out(x % 0o400);
    }

    /// §601 `dvi_pop`: issues a `pop` unless it can cancel the `push`
    /// that ended at byte address `l`.
    /// Example: `l=dvi_offset+dvi_ptr` -> the `push` is removed instead.
    pub fn dvi_pop(&mut self, l: i32) {
        if (l == self.dvi_offset + self.dvi_ptr) && (self.dvi_ptr > 0) {
            self.dvi_ptr -= 1;
        } else {
            self.dvi_out(POP);
        }
    }

    /// §602 `dvi_font_def`: outputs a `fnt_def1` for internal font `f`,
    /// or (web2c's tex.ch, font numbers above 256) a `fnt_def2` with the
    /// number in two bytes.
    /// Example: font 1 = cmr10 -> `243 0 <check> <size> <dsize> 0 5 "cmr10"`;
    /// font 300 -> `244 1 43 …`.
    pub fn dvi_font_def(&mut self, f: i32) {
        if f <= 256 + FONT_BASE {
            self.dvi_out(FNT_DEF1);
            self.dvi_out(f - FONT_BASE - 1);
        } else {
            self.dvi_out(FNT_DEF1 + 1);
            self.dvi_out((f - FONT_BASE - 1) / 0o400);
            self.dvi_out((f - FONT_BASE - 1) % 0o400);
        }
        self.dvi_out(qo(self.font_check[f].b0()));
        self.dvi_out(qo(self.font_check[f].b1()));
        self.dvi_out(qo(self.font_check[f].b2()));
        self.dvi_out(qo(self.font_check[f].b3()));
        self.dvi_four(self.font_size[f]);
        self.dvi_four(self.font_dsize[f]);
        self.dvi_out(self.length(self.font_area[f]));
        self.dvi_out(self.length(self.font_name[f]));
        // §603 Output the font name whose internal number is `f`
        for k in self.str_start[self.font_area[f]]..=self.str_start[self.font_area[f] + 1] - 1 {
            self.dvi_out(so(self.str_pool[k] as i32));
        }
        for k in self.str_start[self.font_name[f]]..=self.str_start[self.font_name[f] + 1] - 1 {
            self.dvi_out(so(self.str_pool[k] as i32));
        }
    }

    /// §607 `movement`: produces a DVI command for a motion of `w` down
    /// (`o=down1`) or right (`o=right1`), reusing `y`/`z` (`w`/`x`)
    /// registers when §608–§614 find a hit. Includes §609–§614.
    /// Example: two equal `movement(655360, down1)` -> `down3 …`, then `y0`.
    pub fn movement(&mut self, mut w: i32, o: i32) {
        let mut q = self.get_node(MOVEMENT_NODE_SIZE); // new node for the top of the stack
        self.set_width(q, w);
        self.set_location(q, self.dvi_offset + self.dvi_ptr);
        if o == DOWN1 {
            self.set_link(q, self.down_ptr);
            self.down_ptr = q;
        } else {
            self.set_link(q, self.right_ptr);
            self.right_ptr = q;
        }
        // §611 Look at the other stack entries until deciding what sort of
        // DVI command to generate; `goto found` if node `p` is a "hit"
        let mut p = self.link(q);
        let mut mstate = NONE_SEEN; // have we seen a `y` or `z`?
        let found: bool = 'search: {
            while p != NULL {
                if self.width(p) == w {
                    // §612 Consider a node with matching width; `goto found` if it's a hit
                    let v = mstate + self.info(p);
                    if v == NONE_SEEN + YZ_OK
                        || v == NONE_SEEN + Y_OK
                        || v == Z_SEEN + YZ_OK
                        || v == Z_SEEN + Y_OK
                    {
                        if self.location(p) < self.dvi_gone {
                            break 'search false;
                        } else {
                            // §613 Change buffered instruction to `y` or `w` and `goto found`
                            let mut k = self.location(p) - self.dvi_offset;
                            if k < 0 {
                                k += DVI_BUF_SIZE;
                            }
                            self.dvi_buf[k] = (self.dvi_buf[k] as i32 + Y1 - DOWN1) as u8;
                            self.set_info(p, Y_HERE);
                            break 'search true;
                        }
                    } else if v == NONE_SEEN + Z_OK || v == Y_SEEN + YZ_OK || v == Y_SEEN + Z_OK {
                        if self.location(p) < self.dvi_gone {
                            break 'search false;
                        } else {
                            // §614 Change buffered instruction to `z` or `x` and `goto found`
                            let mut k = self.location(p) - self.dvi_offset;
                            if k < 0 {
                                k += DVI_BUF_SIZE;
                            }
                            self.dvi_buf[k] = (self.dvi_buf[k] as i32 + Z1 - DOWN1) as u8;
                            self.set_info(p, Z_HERE);
                            break 'search true;
                        }
                    } else if v == NONE_SEEN + Y_HERE
                        || v == NONE_SEEN + Z_HERE
                        || v == Y_SEEN + Z_HERE
                        || v == Z_SEEN + Y_HERE
                    {
                        break 'search true;
                    }
                } else {
                    let v = mstate + self.info(p);
                    if v == NONE_SEEN + Y_HERE {
                        mstate = Y_SEEN;
                    } else if v == NONE_SEEN + Z_HERE {
                        mstate = Z_SEEN;
                    } else if v == Y_SEEN + Z_HERE || v == Z_SEEN + Y_HERE {
                        break 'search false;
                    }
                }
                p = self.link(p);
            }
            false
        };
        if !found {
            // not_found: §610 Generate a `down` or `right` command for `w` and `return`
            self.set_info(q, YZ_OK);
            if w.abs() >= 0o40000000 {
                self.dvi_out(o + 3); // `down4` or `right4`
                self.dvi_four(w);
                return;
            }
            let goto_2: bool;
            if w.abs() >= 0o100000 {
                self.dvi_out(o + 2); // `down3` or `right3`
                if w < 0 {
                    w += 0o100000000;
                }
                self.dvi_out(w / 0o200000);
                w %= 0o200000;
                goto_2 = true;
            } else if w.abs() >= 0o200 {
                self.dvi_out(o + 1); // `down2` or `right2`
                if w < 0 {
                    w += 0o200000;
                }
                goto_2 = true;
            } else {
                self.dvi_out(o); // `down1` or `right1`
                if w < 0 {
                    w += 0o400;
                }
                goto_2 = false;
            }
            if goto_2 {
                // 2:
                self.dvi_out(w / 0o400);
            }
            // 1:
            self.dvi_out(w % 0o400);
            return;
        }
        // found: §609 Generate a `y0` or `z0` command in order to reuse a
        // previous appearance of `w`
        self.set_info(q, self.info(p));
        if self.info(q) == Y_HERE {
            self.dvi_out(o + Y0 - DOWN1); // `y0` or `w0`
            while self.link(q) != p {
                q = self.link(q);
                match self.info(q) {
                    YZ_OK => self.set_info(q, Z_OK),
                    Y_OK => self.set_info(q, D_FIXED),
                    _ => {}
                }
            }
        } else {
            self.dvi_out(o + Z0 - DOWN1); // `z0` or `x0`
            while self.link(q) != p {
                q = self.link(q);
                match self.info(q) {
                    YZ_OK => self.set_info(q, Y_OK),
                    Z_OK => self.set_info(q, D_FIXED),
                    _ => {}
                }
            }
        }
    }

    /// §615 `prune_movements`: delete movement nodes with `location>=l`
    /// from the down and right stacks.
    /// Example: `prune_movements(save_loc)` as `hlist_out` finishes a box.
    pub fn prune_movements(&mut self, l: i32) {
        while self.down_ptr != NULL {
            if self.location(self.down_ptr) < l {
                break; // goto done
            }
            let p = self.down_ptr;
            self.down_ptr = self.link(p);
            self.free_node(p, MOVEMENT_NODE_SIZE);
        }
        // done:
        while self.right_ptr != NULL {
            if self.location(self.right_ptr) < l {
                return;
            }
            let p = self.right_ptr;
            self.right_ptr = self.link(p);
            self.free_node(p, MOVEMENT_NODE_SIZE);
        }
    }

    /// §619 (etex.ch) `hlist_out`: output the `hlist_node` box `temp_ptr`
    /// whose reference point is `(cur_h,cur_v)`. Includes §620–§628, the
    /// whatsit case of §1367 and TeX--XeT's §1445–§1453 (R-text segments
    /// are reversed in place); recursive with `vlist_out`.
    /// Example: box `\hbox{A}` at `(0,h)` -> `fnt_def1`, `fnt_num_0`, `A`.
    pub fn hlist_out(&mut self) {
        let mut cur_g: i32 = 0; // rounded equivalent of `cur_glue` times the glue ratio
        let mut cur_glue: f64 = float_constant(0); // glue seen so far
        let this_box = self.temp_ptr; // pointer to containing box
        let g_order = self.glue_order(this_box); // applicable order of infinity for glue
        let g_sign = self.glue_sign(this_box); // selects type of glue
        let mut p = self.list_ptr(this_box); // current position in the hlist
        self.cur_s += 1;
        if self.cur_s > 0 {
            self.dvi_out(PUSH);
        }
        if self.cur_s > self.max_push {
            self.max_push = self.cur_s;
        }
        let save_loc = self.dvi_offset + self.dvi_ptr; // DVI byte location upon entry
        let base_line = self.cur_v; // the baseline coordinate for this box
        let mut prev_p = this_box + LIST_OFFSET; // one step behind `p` (etex.ch)
        if self.etex_ex() {
            // §1445 Initialize `hlist_out` for mixed direction typesetting
            self.put_lr(BEFORE); // §1441 Initialize the LR stack
            if self.box_lr(this_box) == DLIST {
                if self.cur_dir == RIGHT_TO_LEFT {
                    self.cur_dir = LEFT_TO_RIGHT;
                    self.cur_h -= self.width(this_box);
                } else {
                    self.set_box_lr(this_box, 0);
                }
            }
            if (self.cur_dir == RIGHT_TO_LEFT) && (self.box_lr(this_box) != REVERSED) {
                // §1452 Reverse the complete hlist and set the subtype to `reversed`
                let save_h = self.cur_h;
                self.temp_ptr = p;
                p = self.new_kern(0);
                self.set_link(prev_p, p);
                self.cur_h = 0;
                let l = self.reverse(this_box, NULL, &mut cur_g, &mut cur_glue);
                self.set_link(p, l);
                self.set_width(p, -self.cur_h);
                self.cur_h = save_h;
                self.set_box_lr(this_box, REVERSED);
            }
        }
        let mut left_edge = self.cur_h; // the left coordinate for this box
        while p != NULL {
            // §620 Output node `p` for `hlist_out` and move to the next node,
            // maintaining the condition `cur_v=base_line`
            'reswitch: loop {
                if self.is_char_node(p) {
                    self.synch_h();
                    self.synch_v();
                    loop {
                        self.f = self.font(p);
                        self.c = self.character(p);
                        if self.f != self.dvi_f {
                            // §621 Change font `dvi_f` to `f`
                            if !self.font_used[self.f] {
                                self.dvi_font_def(self.f);
                                self.font_used[self.f] = true;
                            }
                            if self.f <= 64 + FONT_BASE {
                                self.dvi_out(self.f - FONT_BASE - 1 + FNT_NUM_0);
                            } else if self.f <= 256 + FONT_BASE {
                                self.dvi_out(FNT1);
                                self.dvi_out(self.f - FONT_BASE - 1);
                            } else {
                                // web2c's tex.ch: `fnt2` for fonts above 256
                                self.dvi_out(FNT1 + 1);
                                self.dvi_out((self.f - FONT_BASE - 1) / 0o400);
                                self.dvi_out((self.f - FONT_BASE - 1) % 0o400);
                            }
                            self.dvi_f = self.f;
                        }
                        if self.c >= qi(128) {
                            self.dvi_out(SET1);
                        }
                        self.dvi_out(qo(self.c));
                        self.cur_h += self.char_width(self.f, self.char_info(self.f, self.c));
                        // etex.ch N.B.: not `prev_p:=p`, `p` might be `lig_trick`
                        prev_p = self.link(prev_p);
                        p = self.link(p);
                        if !self.is_char_node(p) {
                            break;
                        }
                    }
                    self.dvi_h = self.cur_h;
                    break 'reswitch;
                }
                // §622 Output the non-`char_node` `p` for `hlist_out` and move to the next node
                let mut goto_ = NEXT_P;
                match self.type_(p) {
                    HLIST_NODE | VLIST_NODE => {
                        // §623 Output a box in an hlist
                        if self.list_ptr(p) == NULL {
                            self.cur_h += self.width(p);
                        } else {
                            let save_h = self.dvi_h;
                            let save_v = self.dvi_v;
                            self.cur_v = base_line + self.shift_amount(p); // shift the box down
                            self.temp_ptr = p;
                            let edge = self.cur_h + self.width(p); // right edge of sub-box (etex.ch)
                            if self.cur_dir == RIGHT_TO_LEFT {
                                self.cur_h = edge;
                            }
                            if self.type_(p) == VLIST_NODE {
                                self.vlist_out();
                            } else {
                                self.hlist_out();
                            }
                            self.dvi_h = save_h;
                            self.dvi_v = save_v;
                            self.cur_h = edge;
                            self.cur_v = base_line;
                        }
                    }
                    RULE_NODE => {
                        self.rule_ht = self.height(p);
                        self.rule_dp = self.depth(p);
                        self.rule_wd = self.width(p);
                        goto_ = FIN_RULE;
                    }
                    WHATSIT_NODE => {
                        // §1367 Output the whatsit node `p` in an hlist
                        self.out_what(p);
                    }
                    GLUE_NODE => {
                        // §625 (etex.ch) Move right or output leaders
                        self.round_glue(p, this_box, g_order, g_sign, &mut cur_g, &mut cur_glue);
                        if self.etex_ex() {
                            self.handle_glue_mixed(p, g_order, g_sign);
                        }
                        goto_ = MOVE_PAST;
                        if self.subtype(p) >= A_LEADERS {
                            // §626 Output leaders in an hlist, `goto fin_rule` if a rule
                            // or to `next_p` if done
                            let leader_box = self.leader_ptr(p); // the leader box being replicated
                            if self.type_(leader_box) == RULE_NODE {
                                self.rule_ht = self.height(leader_box);
                                self.rule_dp = self.depth(leader_box);
                                goto_ = FIN_RULE;
                            } else {
                                let leader_wd = self.width(leader_box); // width of leader box being replicated
                                if (leader_wd > 0) && (self.rule_wd > 0) {
                                    self.rule_wd += 10; // compensate for floating-point rounding
                                    if self.cur_dir == RIGHT_TO_LEFT {
                                        self.cur_h -= 10; // etex.ch
                                    }
                                    let edge = self.cur_h + self.rule_wd; // right edge of leader space
                                    let mut lx = 0; // extra space between leader boxes
                                    // §627 Let `cur_h` be the position of the first box, and set
                                    // `leader_wd+lx` to the spacing between corresponding parts of boxes
                                    if self.subtype(p) == A_LEADERS {
                                        let save_h = self.cur_h;
                                        self.cur_h = left_edge
                                            + leader_wd * ((self.cur_h - left_edge) / leader_wd);
                                        if self.cur_h < save_h {
                                            self.cur_h += leader_wd;
                                        }
                                    } else {
                                        self.lq = self.rule_wd / leader_wd; // the number of box copies
                                        self.lr = self.rule_wd % leader_wd; // the remaining space
                                        if self.subtype(p) == C_LEADERS {
                                            self.cur_h += self.lr / 2;
                                        } else {
                                            lx = self.lr / (self.lq + 1);
                                            self.cur_h += (self.lr - (self.lq - 1) * lx) / 2;
                                        }
                                    }
                                    while self.cur_h + leader_wd <= edge {
                                        // §628 Output a leader box at `cur_h`, then advance
                                        // `cur_h` by `leader_wd+lx`
                                        self.cur_v = base_line + self.shift_amount(leader_box);
                                        self.synch_v();
                                        let save_v = self.dvi_v;
                                        self.synch_h();
                                        let save_h = self.dvi_h;
                                        self.temp_ptr = leader_box;
                                        if self.cur_dir == RIGHT_TO_LEFT {
                                            self.cur_h += leader_wd; // etex.ch
                                        }
                                        let outer_doing_leaders = self.doing_leaders;
                                        self.doing_leaders = true;
                                        if self.type_(leader_box) == VLIST_NODE {
                                            self.vlist_out();
                                        } else {
                                            self.hlist_out();
                                        }
                                        self.doing_leaders = outer_doing_leaders;
                                        self.dvi_v = save_v;
                                        self.dvi_h = save_h;
                                        self.cur_v = base_line;
                                        self.cur_h = save_h + leader_wd + lx;
                                    }
                                    if self.cur_dir == RIGHT_TO_LEFT {
                                        self.cur_h = edge; // etex.ch
                                    } else {
                                        self.cur_h = edge - 10;
                                    }
                                    goto_ = NEXT_P;
                                }
                            }
                        }
                    }
                    KERN_NODE => self.cur_h += self.width(p),
                    MATH_NODE => {
                        // §1447 Handle a math node in `hlist_out`
                        if self.etex_ex() {
                            // §1448 Adjust the LR stack for the `hlist_out` routine; if
                            // necessary reverse an hlist segment and `goto reswitch`
                            if self.end_lr(p) {
                                if self.info(self.lr_ptr) == self.end_lr_type(p) {
                                    self.pop_lr();
                                } else if self.subtype(p) > L_CODE {
                                    self.lr_problems += 1;
                                }
                            } else {
                                self.push_lr(p);
                                if self.lr_dir(p) != self.cur_dir {
                                    // §1453 Reverse an hlist segment and `goto reswitch`
                                    let save_h = self.cur_h;
                                    self.temp_ptr = self.link(p);
                                    self.rule_wd = self.width(p);
                                    self.free_node(p, SMALL_NODE_SIZE);
                                    self.cur_dir = self.reflected();
                                    p = self.new_edge(self.cur_dir, self.rule_wd);
                                    self.set_link(prev_p, p);
                                    self.cur_h = self.cur_h - left_edge + self.rule_wd;
                                    let t = self.new_edge(self.reflected(), 0);
                                    let l = self.reverse(this_box, t, &mut cur_g, &mut cur_glue);
                                    self.set_link(p, l);
                                    self.set_edge_dist(p, self.cur_h);
                                    self.cur_dir = self.reflected();
                                    self.cur_h = save_h;
                                    continue 'reswitch;
                                }
                            }
                            self.set_type(p, KERN_NODE);
                        }
                        self.cur_h += self.width(p);
                    }
                    EDGE_NODE => {
                        // §1451 Cases of `hlist_out` that arise in mixed direction text only
                        self.cur_h += self.width(p);
                        left_edge = self.cur_h + self.edge_dist(p);
                        self.cur_dir = self.subtype(p);
                    }
                    LIGATURE_NODE => {
                        // §652 Make node `p` look like a `char_node` and `goto reswitch`
                        self.mem[LIG_TRICK] = self.mem[self.lig_char(p)];
                        self.set_link(LIG_TRICK, self.link(p));
                        p = LIG_TRICK;
                        continue 'reswitch;
                    }
                    _ => {}
                }
                if goto_ == FIN_RULE {
                    // fin_rule: §624 Output a rule in an hlist
                    if self.is_running(self.rule_ht) {
                        self.rule_ht = self.height(this_box);
                    }
                    if self.is_running(self.rule_dp) {
                        self.rule_dp = self.depth(this_box);
                    }
                    self.rule_ht += self.rule_dp; // this is the rule thickness
                    if (self.rule_ht > 0) && (self.rule_wd > 0) {
                        // we don't output empty rules
                        self.synch_h();
                        self.cur_v = base_line + self.rule_dp;
                        self.synch_v();
                        self.dvi_out(SET_RULE);
                        self.dvi_four(self.rule_ht);
                        self.dvi_four(self.rule_wd);
                        self.cur_v = base_line;
                        self.dvi_h += self.rule_wd;
                    }
                    goto_ = MOVE_PAST;
                }
                if goto_ == MOVE_PAST {
                    // move_past:
                    self.cur_h += self.rule_wd;
                }
                // next_p:
                prev_p = p;
                p = self.link(p);
                break 'reswitch;
            }
        }
        if self.etex_ex() {
            // §1446 Finish `hlist_out` for mixed direction typesetting
            // §1449 Check for LR anomalies at the end of `hlist_out`
            while self.info(self.lr_ptr) != BEFORE {
                if self.info(self.lr_ptr) > L_CODE {
                    self.lr_problems += 10000;
                }
                self.pop_lr();
            }
            self.pop_lr();
            if self.box_lr(this_box) == DLIST {
                self.cur_dir = RIGHT_TO_LEFT;
            }
        }
        self.prune_movements(save_loc);
        if self.cur_s > 0 {
            self.dvi_pop(save_loc);
        }
        self.cur_s -= 1;
    }

    /// §629 `vlist_out`: output the `vlist_node` box `temp_ptr` whose
    /// reference point is `(cur_h,cur_v)`. Includes §630–§637 and the
    /// whatsit case of §1366; recursive with `hlist_out`.
    /// Example: `\vbox{\hbox{A}}` -> `push`, `down`, the hbox, `pop`.
    pub fn vlist_out(&mut self) {
        let mut cur_g: i32 = 0; // rounded equivalent of `cur_glue` times the glue ratio
        let mut cur_glue: f64 = float_constant(0); // glue seen so far
        let this_box = self.temp_ptr; // pointer to containing box
        let g_order = self.glue_order(this_box); // applicable order of infinity for glue
        let g_sign = self.glue_sign(this_box); // selects type of glue
        let mut p = self.list_ptr(this_box); // current position in the vlist
        self.cur_s += 1;
        if self.cur_s > 0 {
            self.dvi_out(PUSH);
        }
        if self.cur_s > self.max_push {
            self.max_push = self.cur_s;
        }
        let save_loc = self.dvi_offset + self.dvi_ptr; // DVI byte location upon entry
        let left_edge = self.cur_h; // the left coordinate for this box
        self.cur_v -= self.height(this_box);
        let top_edge = self.cur_v; // the top coordinate for this box
        while p != NULL {
            // §630 Output node `p` for `vlist_out` and move to the next node,
            // maintaining the condition `cur_h=left_edge`
            if self.is_char_node(p) {
                self.confusion("vlistout");
            } else {
                // §631 Output the non-`char_node` `p` for `vlist_out`
                let mut goto_ = NEXT_P;
                match self.type_(p) {
                    HLIST_NODE | VLIST_NODE => {
                        // §632 Output a box in a vlist
                        if self.list_ptr(p) == NULL {
                            self.cur_v += self.height(p) + self.depth(p);
                        } else {
                            self.cur_v += self.height(p);
                            self.synch_v();
                            let save_h = self.dvi_h;
                            let save_v = self.dvi_v;
                            if self.cur_dir == RIGHT_TO_LEFT {
                                self.cur_h = left_edge - self.shift_amount(p); // etex.ch
                            } else {
                                self.cur_h = left_edge + self.shift_amount(p); // shift the box right
                            }
                            self.temp_ptr = p;
                            if self.type_(p) == VLIST_NODE {
                                self.vlist_out();
                            } else {
                                self.hlist_out();
                            }
                            self.dvi_h = save_h;
                            self.dvi_v = save_v;
                            self.cur_v = save_v + self.depth(p);
                            self.cur_h = left_edge;
                        }
                    }
                    RULE_NODE => {
                        self.rule_ht = self.height(p);
                        self.rule_dp = self.depth(p);
                        self.rule_wd = self.width(p);
                        goto_ = FIN_RULE;
                    }
                    WHATSIT_NODE => {
                        // §1366 Output the whatsit node `p` in a vlist
                        self.out_what(p);
                    }
                    GLUE_NODE => {
                        // §634 Move down or output leaders
                        self.g = self.glue_ptr(p);
                        self.rule_ht = self.width(self.g) - cur_g;
                        if g_sign != NORMAL {
                            if g_sign == STRETCHING {
                                if self.stretch_order(self.g) == g_order {
                                    cur_glue += self.stretch(self.g) as f64;
                                    let glue_temp =
                                        vet_glue(float(self.glue_set(this_box)) * cur_glue);
                                    cur_g = round(glue_temp);
                                }
                            } else if self.shrink_order(self.g) == g_order {
                                cur_glue -= self.shrink(self.g) as f64;
                                let glue_temp = vet_glue(float(self.glue_set(this_box)) * cur_glue);
                                cur_g = round(glue_temp);
                            }
                        }
                        self.rule_ht += cur_g;
                        goto_ = MOVE_PAST;
                        if self.subtype(p) >= A_LEADERS {
                            // §635 Output leaders in a vlist, `goto fin_rule` if a rule
                            // or to `next_p` if done
                            let leader_box = self.leader_ptr(p); // the leader box being replicated
                            if self.type_(leader_box) == RULE_NODE {
                                self.rule_wd = self.width(leader_box);
                                self.rule_dp = 0;
                                goto_ = FIN_RULE;
                            } else {
                                // height of leader box being replicated
                                let leader_ht = self.height(leader_box) + self.depth(leader_box);
                                if (leader_ht > 0) && (self.rule_ht > 0) {
                                    self.rule_ht += 10; // compensate for floating-point rounding
                                    let edge = self.cur_v + self.rule_ht; // bottom boundary of leader space
                                    let mut lx = 0; // extra space between leader boxes
                                    // §636 Let `cur_v` be the position of the first box, and set
                                    // `leader_ht+lx` to the spacing between corresponding parts of boxes
                                    if self.subtype(p) == A_LEADERS {
                                        let save_v = self.cur_v;
                                        self.cur_v = top_edge
                                            + leader_ht * ((self.cur_v - top_edge) / leader_ht);
                                        if self.cur_v < save_v {
                                            self.cur_v += leader_ht;
                                        }
                                    } else {
                                        self.lq = self.rule_ht / leader_ht; // the number of box copies
                                        self.lr = self.rule_ht % leader_ht; // the remaining space
                                        if self.subtype(p) == C_LEADERS {
                                            self.cur_v += self.lr / 2;
                                        } else {
                                            lx = self.lr / (self.lq + 1);
                                            self.cur_v += (self.lr - (self.lq - 1) * lx) / 2;
                                        }
                                    }
                                    while self.cur_v + leader_ht <= edge {
                                        // §637 Output a leader box at `cur_v`, then advance
                                        // `cur_v` by `leader_ht+lx`
                                        if self.cur_dir == RIGHT_TO_LEFT {
                                            self.cur_h = left_edge - self.shift_amount(leader_box);
                                        } else {
                                            self.cur_h = left_edge + self.shift_amount(leader_box);
                                        }
                                        self.synch_h();
                                        let save_h = self.dvi_h;
                                        self.cur_v += self.height(leader_box);
                                        self.synch_v();
                                        let save_v = self.dvi_v;
                                        self.temp_ptr = leader_box;
                                        let outer_doing_leaders = self.doing_leaders;
                                        self.doing_leaders = true;
                                        if self.type_(leader_box) == VLIST_NODE {
                                            self.vlist_out();
                                        } else {
                                            self.hlist_out();
                                        }
                                        self.doing_leaders = outer_doing_leaders;
                                        self.dvi_v = save_v;
                                        self.dvi_h = save_h;
                                        self.cur_h = left_edge;
                                        self.cur_v =
                                            save_v - self.height(leader_box) + leader_ht + lx;
                                    }
                                    self.cur_v = edge - 10;
                                    goto_ = NEXT_P;
                                }
                            }
                        }
                    }
                    KERN_NODE => self.cur_v += self.width(p),
                    _ => {}
                }
                if goto_ == FIN_RULE {
                    // fin_rule: §633 Output a rule in a vlist, `goto next_p`
                    if self.is_running(self.rule_wd) {
                        self.rule_wd = self.width(this_box);
                    }
                    self.rule_ht += self.rule_dp; // this is the rule thickness
                    self.cur_v += self.rule_ht;
                    if (self.rule_ht > 0) && (self.rule_wd > 0) {
                        // we don't output empty rules
                        if self.cur_dir == RIGHT_TO_LEFT {
                            self.cur_h -= self.rule_wd; // etex.ch
                        }
                        self.synch_h();
                        self.synch_v();
                        self.dvi_out(PUT_RULE);
                        self.dvi_four(self.rule_ht);
                        self.dvi_four(self.rule_wd);
                        self.cur_h = left_edge; // etex.ch
                    }
                } else if goto_ == MOVE_PAST {
                    // move_past:
                    self.cur_v += self.rule_ht;
                }
            }
            // next_p:
            p = self.link(p);
        }
        self.prune_movements(save_loc);
        if self.cur_s > 0 {
            self.dvi_pop(save_loc);
        }
        self.cur_s -= 1;
    }

    /// §638 `ship_out`: output the box `p` as one DVI page, report
    /// `[\count0…]` on the terminal and flush the box. Includes §639–§641
    /// and §617.
    /// Example: `ship_out(box255)` with `\count0=1` -> prints `[1]`, one `bop`…`eop`.
    pub fn ship_out(&mut self, p: i32) {
        if self.tracing_output() > 0 {
            self.print_nl("");
            self.print_ln();
            self.print("Completed box being shipped out");
        }
        if self.term_offset > MAX_PRINT_LINE - 9 {
            self.print_ln();
        } else if (self.term_offset > 0) || (self.file_offset > 0) {
            self.print_char(b' ' as i32);
        }
        self.print_char(b'[' as i32);
        let mut j = 9; // indices to first ten count registers
        while (self.count(j) == 0) && (j > 0) {
            j -= 1;
        }
        for k in 0..=j {
            self.print_int(self.count(k));
            if k < j {
                self.print_char(b'.' as i32);
            }
        }
        self.update_terminal();
        if self.tracing_output() > 0 {
            self.print_char(b']' as i32);
            self.begin_diagnostic();
            self.show_box(p);
            self.end_diagnostic(true);
        }
        // §640 Ship box `p` out
        'done: {
            // §641 Update the values of `max_h` and `max_v`; but if the page
            // is too large, `goto done`
            if (self.height(p) > MAX_DIMEN)
                || (self.depth(p) > MAX_DIMEN)
                || (self.height(p) + self.depth(p) + self.v_offset() > MAX_DIMEN)
                || (self.width(p) + self.h_offset() > MAX_DIMEN)
            {
                self.print_err("Huge page cannot be shipped out");
                self.help(&[
                    "The page just created is more than 18 feet tall or",
                    "more than 18 feet wide, so I suspect something went wrong.",
                ]);
                self.error();
                if self.tracing_output() <= 0 {
                    self.begin_diagnostic();
                    self.print_nl("The following box has been deleted:");
                    self.show_box(p);
                    self.end_diagnostic(true);
                }
                break 'done;
            }
            if self.height(p) + self.depth(p) + self.v_offset() > self.max_v {
                self.max_v = self.height(p) + self.depth(p) + self.v_offset();
            }
            if self.width(p) + self.h_offset() > self.max_h {
                self.max_h = self.width(p) + self.h_offset();
            }
            // §617 Initialize variables as `ship_out` begins
            self.dvi_h = 0;
            self.dvi_v = 0;
            self.cur_h = self.h_offset();
            self.dvi_f = NULL_FONT;
            self.ensure_dvi_open();
            if self.total_pages == 0 {
                self.dvi_out(PRE);
                self.dvi_out(ID_BYTE); // output the preamble
                self.dvi_four(25400000);
                self.dvi_four(473628672); // conversion ratio for sp
                self.prepare_mag();
                self.dvi_four(self.mag()); // magnification factor is frozen
                let old_setting = self.selector; // saved `selector` setting
                self.selector = NEW_STRING;
                self.print(" TeX output ");
                self.print_int(self.year());
                self.print_char(b'.' as i32);
                self.print_two(self.month());
                self.print_char(b'.' as i32);
                self.print_two(self.day());
                self.print_char(b':' as i32);
                self.print_two(self.time() / 60);
                self.print_two(self.time() % 60);
                self.selector = old_setting;
                self.dvi_out(self.cur_length());
                for s in self.str_start[self.str_ptr]..=self.pool_ptr - 1 {
                    self.dvi_out(so(self.str_pool[s] as i32));
                }
                self.pool_ptr = self.str_start[self.str_ptr]; // flush the current string
            }
            let page_loc = self.dvi_offset + self.dvi_ptr; // location of the current `bop`
            self.dvi_out(BOP);
            for k in 0..=9 {
                self.dvi_four(self.count(k));
            }
            self.dvi_four(self.last_bop);
            self.last_bop = page_loc;
            self.cur_v = self.height(p) + self.v_offset();
            self.temp_ptr = p;
            if self.type_(p) == VLIST_NODE {
                self.vlist_out();
            } else {
                self.hlist_out();
            }
            self.dvi_out(EOP);
            self.total_pages += 1;
            self.cur_s = -1;
        }
        // done:
        if self.etex_ex() {
            // §1465 Check for LR anomalies at the end of `ship_out`
            if self.lr_problems > 0 {
                self.report_lr_problems();
                self.print_char(b')' as i32);
                self.print_ln();
            }
            if (self.lr_ptr != NULL) || (self.cur_dir != LEFT_TO_RIGHT) {
                self.confusion("LR3");
            }
        }
        if self.tracing_output() <= 0 {
            self.print_char(b']' as i32);
        }
        self.dead_cycles = 0;
        self.update_terminal(); // progress report
        // §639 Flush the box from memory, showing statistics if requested
        if self.tracing_stats() > 1 {
            self.print_nl("Memory usage before: ");
            self.print_int(self.var_used);
            self.print_char(b'&' as i32);
            self.print_int(self.dyn_used);
            self.print_char(b';' as i32);
        }
        self.flush_node_list(p);
        if self.tracing_stats() > 1 {
            self.print(" after: ");
            self.print_int(self.var_used);
            self.print_char(b'&' as i32);
            self.print_int(self.dyn_used);
            self.print("; still untouched: ");
            self.print_int(self.hi_mem_min - self.lo_mem_max - 1);
            self.print_ln();
        }
    }
}

/// §625 `vet_glue(#)`: `glue_temp:=#`, clamped to `±billion` so that
/// `round` cannot overflow.
/// Example: `vet_glue(2e9) -> 1e9`, `vet_glue(3.5) -> 3.5`.
#[inline]
// tex.web spells the clamp as an if-chain; `f64::clamp` differs on NaN.
#[allow(clippy::manual_clamp)]
pub fn vet_glue(g: f64) -> f64 {
    let mut glue_temp = g;
    if glue_temp > BILLION {
        glue_temp = BILLION;
    } else if glue_temp < -BILLION {
        glue_temp = -BILLION;
    }
    glue_temp
}
