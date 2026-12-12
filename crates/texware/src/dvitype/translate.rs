//! [9] Translation to symbolic form, dvitype.web §71–§94: `first_par`,
//! `rule_pixels`, and the interpreter `do_page` with `special_cases`.
//!
//! The WEB labels of `do_page` (`fin_set`, `fin_rule`, `move_right`,
//! `show_state`, `done`, 9998, 9999) and of `special_cases` (`move_down`,
//! `change_font`, `done`, 9998) are the variants of [`Label`]: each piece
//! of code returns the label it would `goto`, and the code at a label runs
//! when the previous piece returned it, in WEB order.
//!
//! Arithmetic that can overflow 32 bits on hostile input before DVItype's
//! own overflow checks (`h+p` in the pixel rounding, `-h`, `abs(h)`) wraps
//! as in the C implementations.

use super::dvi_format::*;
use super::font_info::{INVALID_FONT, INVALID_WIDTH};
use super::globals::Globals;
use super::intro::STACK_SIZE;
use super::options::{ERRORS_ONLY, MNEMONICS_ONLY, TERSE};

/// §91 `infinity`: 2^31-1, approximately.
pub const INFINITY: i32 = 0o17777777777;
/// §91 `max_drift`: we insist that `abs(hh-pixel_round(h))<=max_drift`.
pub const MAX_DRIFT: i32 = 2;

/// The labels of §77 (`do_page`) and §82 (`special_cases`).
/// Example: a `set_char` command continues at `FinSet`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Label {
    /// `fin_set`: finish a command that sets or puts a character.
    FinSet,
    /// `fin_rule`: finish a command that sets or puts a rule.
    FinRule,
    /// `move_right`: finish a command that changes `h`.
    MoveRight,
    /// `move_down`: finish a command that changes `v`.
    MoveDown,
    /// `show_state`: finish a command that changes `s`.
    ShowState,
    /// `change_font`: finish a command that changes `cur_font`.
    ChangeFont,
    /// `done`: the command is finished.
    Done,
    /// 9998: premature termination.
    Fail,
    /// 9999: `eop` ended the page.
    Exit,
}

impl Globals {
    /// §75 `first_par(o)`: the first parameter of opcode `o`.
    /// Example: `first_par(65)` -> 65; `first_par(w0)` -> `w`.
    pub fn first_par(&mut self, o: i32) -> i32 {
        match o {
            0..=127 => o - SET_CHAR_0,
            // set1, put1, fnt1, xxx1, fnt_def1
            128 | 133 | 235 | 239 | 243 => self.get_byte(),
            129 | 134 | 236 | 240 | 244 => self.get_two_bytes(),
            130 | 135 | 237 | 241 | 245 => self.get_three_bytes(),
            // right1, w1, x1, down1, y1, z1
            143 | 148 | 153 | 157 | 162 | 167 => self.signed_byte(),
            144 | 149 | 154 | 158 | 163 | 168 => self.signed_pair(),
            145 | 150 | 155 | 159 | 164 | 169 => self.signed_trio(),
            // set1+3, set_rule, put1+3, put_rule, right1+3, w1+3, x1+3,
            // down1+3, y1+3, z1+3, fnt1+3, xxx1+3, fnt_def1+3
            131 | 132 | 136 | 137 | 146 | 151 | 156 | 160 | 165 | 170 | 238 | 242 | 246 => {
                self.signed_quad()
            }
            // nop, bop, eop, push, pop, pre, post, post_post, undefined_commands
            138..=142 | 247..=255 => 0,
            W0 => self.w,
            X0 => self.x,
            Y0 => self.y,
            Z0 => self.z,
            171..=234 => o - FNT_NUM_0, // sixty_four_cases(fnt_num_0)
            _ => 0,
        }
    }

    /// §76 `rule_pixels(x)`: `ceiling(conv*x)`.
    /// Example: `conv=0.5`, `rule_pixels(3)` -> 2.
    pub fn rule_pixels(&self, x: i32) -> i32 {
        let n = (self.conv * x as f64).trunc() as i32;
        if (n as f64) < self.conv * x as f64 {
            n + 1
        } else {
            n
        }
    }

    /// §80 `show(#)`: flushes the text and starts showing command `a`.
    /// Example: `show(87, "down4 129105920")` -> `87: down4 129105920`.
    fn show(&mut self, a: i32, s: &str) {
        self.flush_text();
        self.showing = true;
        self.print(&format!("{a}: {s}"));
    }

    /// §80 `major(#)`: a major command, shown unless `errors_only`.
    /// Example: `major(a, "push")`.
    fn major(&mut self, a: i32, s: &str) {
        if self.out_mode > ERRORS_ONLY {
            self.show(a, s);
        }
    }

    /// §80 `minor(#)`: a minor command, shown above `terse`.
    /// Example: `minor(a, "setchar65")`.
    fn minor(&mut self, a: i32, s: &str) {
        if self.out_mode > TERSE {
            self.showing = true;
            self.print(&format!("{a}: {s}"));
        }
    }

    /// §80 `error(#)`: an error, shown with the command if not yet shown.
    /// Example: `error(a, "bop occurred before eop!")`.
    fn error(&mut self, a: i32, s: &str) {
        if !self.showing {
            self.show(a, s);
        } else {
            self.print(" ");
            self.print(s);
        }
    }

    /// §79 `do_page`: translates one page after its `bop`; `true` at its
    /// `eop`, `false` if DVItype should stop.
    /// Example: page 1 of trip.dvi -> `push`, `right3 1310720`, … `eop`.
    pub fn do_page(&mut self) -> bool {
        self.cur_font = INVALID_FONT; // set current font undefined
        self.s = 0;
        self.h = 0;
        self.v = 0;
        self.w = 0;
        self.x = 0;
        self.y = 0;
        self.z = 0;
        self.hh = 0;
        self.vv = 0; // initialize the state variables
        loop {
            // §80 Translate the next command in the DVI file
            let a = self.cur_loc; // byte number of the current command
            self.showing = false;
            let o = self.get_byte(); // operation code of the current command
            let mut p = self.first_par(o);
            if self.dvi_file.eof() {
                self.bad_dvi("the file ended prematurely");
            }
            let mut q = 0;
            let mut label = self.start_translation(o, p, &mut q, a);
            if label == Label::FinSet {
                label = self.finish_set_or_put_char(o, &mut p, &mut q, a);
            }
            if label == Label::FinRule {
                label = self.finish_set_or_put_rule(o, p, &mut q);
            }
            if label == Label::MoveRight {
                label = self.finish_move_right(q, a);
            }
            if label == Label::ShowState {
                label = self.show_the_state();
            }
            match label {
                Label::Fail => {
                    self.print_ln("!");
                    return false;
                }
                Label::Exit => return true,
                _ => {}
            }
            // done:
            if self.showing {
                self.print_ln(" ");
            }
        }
    }

    /// §81 `Start translation of command o and goto the appropriate label
    /// to finish the job` (with §83 `nop`…`pop`, §84 horizontal motion and
    /// §88 `set_char`).
    /// Example: `o=push` -> `ShowState`.
    fn start_translation(&mut self, o: i32, p: i32, q: &mut i32, a: i32) -> Label {
        if o < SET_CHAR_0 + 128 {
            // §88 Translate a set_char command
            if o > b' ' as i32 && o <= b'~' as i32 {
                self.out_text(p);
                self.minor(a, &format!("setchar{p}"));
            } else {
                self.major(a, &format!("setchar{p}"));
            }
            return Label::FinSet;
        }
        match o {
            128..=131 => {
                self.major(a, &format!("set{} {p}", o - SET1 + 1));
                Label::FinSet
            }
            133..=136 => {
                self.major(a, &format!("put{} {p}", o - PUT1 + 1));
                Label::FinSet
            }
            SET_RULE => {
                self.major(a, "setrule");
                Label::FinRule
            }
            PUT_RULE => {
                self.major(a, "putrule");
                Label::FinRule
            }
            // §83 Cases for commands nop, bop, …, pop
            NOP => {
                self.minor(a, "nop");
                Label::Done
            }
            BOP => {
                self.error(a, "bop occurred before eop!");
                Label::Fail
            }
            EOP => {
                self.major(a, "eop");
                if self.s != 0 {
                    let s = self.s;
                    self.error(a, &format!("stack not empty at end of page (level {s})!"));
                }
                self.print_ln(" ");
                Label::Exit
            }
            PUSH => {
                self.major(a, "push");
                if self.s == self.max_s_so_far {
                    self.max_s_so_far = self.s + 1;
                    if self.s == self.max_s {
                        self.error(a, "deeper than claimed in postamble!");
                    }
                    if self.s == STACK_SIZE {
                        self.error(
                            a,
                            &format!("DVItype capacity exceeded (stack size={STACK_SIZE})"),
                        );
                        return Label::Fail;
                    }
                }
                let s = self.s;
                self.hstack[s] = self.h;
                self.vstack[s] = self.v;
                self.wstack[s] = self.w;
                self.xstack[s] = self.x;
                self.ystack[s] = self.y;
                self.zstack[s] = self.z;
                self.hhstack[s] = self.hh;
                self.vvstack[s] = self.vv;
                self.s += 1;
                self.ss = self.s - 1;
                Label::ShowState
            }
            POP => {
                self.major(a, "pop");
                if self.s == 0 {
                    self.error(a, "(illegal at level zero)!");
                } else {
                    self.s -= 1;
                    let s = self.s;
                    self.hh = self.hhstack[s];
                    self.vv = self.vvstack[s];
                    self.h = self.hstack[s];
                    self.v = self.vstack[s];
                    self.w = self.wstack[s];
                    self.x = self.xstack[s];
                    self.y = self.ystack[s];
                    self.z = self.zstack[s];
                }
                self.ss = self.s;
                Label::ShowState
            }
            // §84 Cases for horizontal motion
            143..=146 => self.out_space(p, q, a, &format!("right{}", o - RIGHT1 + 1)),
            147..=151 => {
                self.w = p;
                self.out_space(p, q, a, &format!("w{}", o - W0))
            }
            152..=156 => {
                self.x = p;
                self.out_space(p, q, a, &format!("x{}", o - X0))
            }
            _ => {
                if self.special_cases(o, p, a) {
                    Label::Done
                } else {
                    Label::Fail
                }
            }
        }
    }

    /// §84 `out_space(#)`: a horizontal move of `p`; a large one shows as a
    /// blank in the text and rounds `h+p`, a small one (a kern) rounds `p`.
    /// Example: `right3 1310720` with a thin space of 109226 -> `[ ]`.
    fn out_space(&mut self, p: i32, q: &mut i32, a: i32, name: &str) -> Label {
        let fs = self.font_space[self.cur_font];
        if p >= fs || p <= -4 * fs {
            self.out_text(b' ' as i32);
            self.hh = self.pixel_round(self.h.wrapping_add(p));
        } else {
            self.hh += self.pixel_round(p);
        }
        self.minor(a, &format!("{name} {p}"));
        *q = p;
        Label::MoveRight
    }

    /// §82 `special_cases(o,p,a)`: the rest of the switch of §81 (§85
    /// vertical motion, §86 fonts, §87 `xxx`, `pre`, `post`, undefined);
    /// `false` if DVItype should stop.
    /// Example: `o=fnt_num_0` -> `fntnum0`, `true`.
    pub fn special_cases(&mut self, o: i32, p: i32, a: i32) -> bool {
        let mut pure = true; // is the command error-free?
        let mut p = p;
        let mut label = match o {
            // §85 Cases for vertical motion
            157..=160 => self.out_vmove(p, a, &format!("down{}", o - DOWN1 + 1)),
            161..=165 => {
                self.y = p;
                self.out_vmove(p, a, &format!("y{}", o - Y0))
            }
            166..=170 => {
                self.z = p;
                self.out_vmove(p, a, &format!("z{}", o - Z0))
            }
            // §86 Cases for fonts
            171..=234 => {
                self.major(a, &format!("fntnum{p}"));
                Label::ChangeFont
            }
            235..=238 => {
                self.major(a, &format!("fnt{} {p}", o - FNT1 + 1));
                Label::ChangeFont
            }
            243..=246 => {
                self.major(a, &format!("fntdef{} {p}", o - FNT_DEF1 + 1));
                self.define_font(p);
                Label::Done
            }
            239..=242 => self.translate_an_xxx_command(p, a),
            PRE => {
                self.error(a, "preamble command within a page!");
                Label::Fail
            }
            POST | POST_POST => {
                self.error(a, "postamble command within a page!");
                Label::Fail
            }
            _ => {
                self.error(a, &format!("undefined command {o}!"));
                Label::Done
            }
        };
        if label == Label::MoveDown {
            label = self.finish_move_down(&mut p, a);
        }
        if label == Label::ChangeFont {
            label = self.finish_change_font(p, a);
        }
        if label == Label::Fail {
            pure = false;
        }
        pure
    }

    /// §85 `out_vmove(#)`: a vertical move of `p`, rounding `v+p` when it
    /// is at least five thin spaces.
    /// Example: `down4 129105920`.
    fn out_vmove(&mut self, p: i32, a: i32, name: &str) -> Label {
        if p.wrapping_abs() >= 5 * self.font_space[self.cur_font] {
            self.vv = self.pixel_round(self.v.wrapping_add(p));
        } else {
            self.vv += self.pixel_round(p);
        }
        self.major(a, &format!("{name} {p}"));
        Label::MoveDown
    }

    /// §87 `Translate an xxx command and goto done`.
    /// Example: `xxx '-12'`.
    fn translate_an_xxx_command(&mut self, p: i32, a: i32) -> Label {
        self.major(a, "xxx '");
        let mut bad_char = false; // has a non-ASCII character code appeared?
        if p < 0 {
            self.error(a, "string of negative length!");
        }
        for _ in 1..=p {
            let q = self.get_byte();
            if q < b' ' as i32 || q > b'~' as i32 {
                bad_char = true;
            }
            if self.showing {
                let c = self.xchr[q];
                self.output.print_bytes(&[c]);
            }
        }
        if self.showing {
            self.print("'");
        }
        if bad_char {
            self.error(a, "non-ASCII character in xxx command!");
        }
        Label::Done
    }

    /// §89 `Finish a command that either sets or puts a character, then
    /// goto move_right or done`.
    /// Example: `setchar65` in font trip -> `q` = width of `A`.
    fn finish_set_or_put_char(&mut self, o: i32, p: &mut i32, q: &mut i32, a: i32) -> Label {
        if *p < 0 {
            *p = 255 - ((-1 - *p) % 256);
        } else if *p >= 256 {
            *p %= 256; // width computation for oriental fonts
        }
        let f = self.cur_font;
        if *p < self.font_bc[f] || *p > self.font_ec[f] {
            *q = INVALID_WIDTH;
        } else {
            *q = self.char_width(f, *p);
        }
        if *q == INVALID_WIDTH {
            let pp = *p;
            self.error(a, &format!("character {pp} invalid in font "));
            self.print_font(f);
            if f != INVALID_FONT {
                self.print("!"); // the invalid font has `!' in its name
            }
        }
        if o >= PUT1 {
            return Label::Done;
        }
        if *q == INVALID_WIDTH {
            *q = 0;
        } else {
            self.hh += self.char_pixel_width(f, *p);
        }
        Label::MoveRight
    }

    /// §90 `Finish a command that either sets or puts a rule, then goto
    /// move_right or done`.
    /// Example: `setrule height 65536, width 65536`.
    fn finish_set_or_put_rule(&mut self, o: i32, p: i32, q: &mut i32) -> Label {
        *q = self.signed_quad();
        if self.showing {
            let qq = *q;
            self.print(&format!(" height {p}, width {qq}"));
            if self.out_mode > MNEMONICS_ONLY {
                if p <= 0 || qq <= 0 {
                    self.print(" (invisible)");
                } else {
                    let (rp, rq) = (self.rule_pixels(p), self.rule_pixels(qq));
                    self.print(&format!(" ({rp}x{rq} pixels)"));
                }
            }
        }
        if o == PUT_RULE {
            return Label::Done;
        }
        if self.showing && self.out_mode > MNEMONICS_ONLY {
            self.print_ln(" ");
        }
        self.hh += self.rule_pixels(*q);
        Label::MoveRight
    }

    /// §91 `Finish a command that sets h:=h+q, then goto done`, with the
    /// overflow and `max_drift` checks.
    /// Example: `right3 1310720` -> ` h:=0+1310720=1310720, hh:=20` (verbose).
    fn finish_move_right(&mut self, mut q: i32, a: i32) -> Label {
        if self.h > 0 && q > 0 && self.h > INFINITY - q {
            let to = INFINITY - self.h;
            self.error(
                a,
                &format!("arithmetic overflow! parameter changed from {q} to {to}"),
            );
            q = to;
        }
        if self.h < 0 && q < 0 && self.h.wrapping_neg() > q + INFINITY {
            let to = self.h.wrapping_neg() - INFINITY;
            self.error(
                a,
                &format!("arithmetic overflow! parameter changed from {q} to {to}"),
            );
            q = to;
        }
        let hhh = self.pixel_round(self.h.wrapping_add(q)); // h, rounded to the nearest pixel
        if (hhh - self.hh).abs() > MAX_DRIFT {
            if hhh > self.hh {
                self.hh = hhh - MAX_DRIFT;
            } else {
                self.hh = hhh + MAX_DRIFT;
            }
        }
        if self.showing && self.out_mode > MNEMONICS_ONLY {
            let h = self.h;
            self.print(&format!(" h:={h}"));
            if q >= 0 {
                self.print("+");
            }
            let (sum, hh) = (h.wrapping_add(q), self.hh);
            self.print(&format!("{q}={sum}, hh:={hh}"));
        }
        self.h = self.h.wrapping_add(q);
        if self.h.wrapping_abs() > self.max_h_so_far {
            if self.h.wrapping_abs() > self.max_h.wrapping_add(99) {
                let m = self.max_h;
                self.error(a, &format!("warning: |h|>{m}!"));
                self.max_h = self.h.wrapping_abs();
            }
            self.max_h_so_far = self.h.wrapping_abs();
        }
        Label::Done
    }

    /// §92 `Finish a command that sets v:=v+p, then goto done`.
    /// Example: `down4 129105920` -> ` v:=0+129105920=129105920, vv:=…`.
    fn finish_move_down(&mut self, p: &mut i32, a: i32) -> Label {
        if self.v > 0 && *p > 0 && self.v > INFINITY - *p {
            let to = INFINITY - self.v;
            let pp = *p;
            self.error(
                a,
                &format!("arithmetic overflow! parameter changed from {pp} to {to}"),
            );
            *p = to;
        }
        if self.v < 0 && *p < 0 && self.v.wrapping_neg() > *p + INFINITY {
            let to = self.v.wrapping_neg() - INFINITY;
            let pp = *p;
            self.error(
                a,
                &format!("arithmetic overflow! parameter changed from {pp} to {to}"),
            );
            *p = to;
        }
        let vvv = self.pixel_round(self.v.wrapping_add(*p)); // v, rounded to the nearest pixel
        if (vvv - self.vv).abs() > MAX_DRIFT {
            if vvv > self.vv {
                self.vv = vvv - MAX_DRIFT;
            } else {
                self.vv = vvv + MAX_DRIFT;
            }
        }
        if self.showing && self.out_mode > MNEMONICS_ONLY {
            let v = self.v;
            self.print(&format!(" v:={v}"));
            if *p >= 0 {
                self.print("+");
            }
            let (pp, sum, vv) = (*p, v.wrapping_add(*p), self.vv);
            self.print(&format!("{pp}={sum}, vv:={vv}"));
        }
        self.v = self.v.wrapping_add(*p);
        if self.v.wrapping_abs() > self.max_v_so_far {
            if self.v.wrapping_abs() > self.max_v.wrapping_add(99) {
                let m = self.max_v;
                self.error(a, &format!("warning: |v|>{m}!"));
                self.max_v = self.v.wrapping_abs();
            }
            self.max_v_so_far = self.v.wrapping_abs();
        }
        Label::Done
    }

    /// §93 `Show the values of ss, h, v, w, x, y, z, hh, and vv; then goto
    /// done` (verbose modes only).
    /// Example: `level 0:(h=0,v=0,w=0,x=0,y=0,z=0,hh=0,vv=0)`.
    fn show_the_state(&mut self) -> Label {
        if self.showing && self.out_mode > MNEMONICS_ONLY {
            self.print_ln(" ");
            let s = format!(
                "level {}:(h={},v={},w={},x={},y={},z={},hh={},vv={})",
                self.ss, self.h, self.v, self.w, self.x, self.y, self.z, self.hh, self.vv
            );
            self.print(&s);
        }
        Label::Done
    }

    /// §94 `Finish a command that changes the current font, then goto
    /// done`.
    /// Example: `fntnum0` -> `cur_font` is the internal number of font 0.
    fn finish_change_font(&mut self, p: i32, a: i32) -> Label {
        let nf = self.nf;
        self.font_num[nf] = p;
        self.cur_font = 0;
        while self.font_num[self.cur_font] != p {
            self.cur_font += 1;
        }
        if self.cur_font == nf {
            self.cur_font = INVALID_FONT;
            self.error(
                a,
                &format!("invalid font selection: font {p} was never defined!"),
            );
        }
        if self.showing && self.out_mode > MNEMONICS_ONLY {
            self.print(" current font is ");
            let f = self.cur_font;
            self.print_font(f);
        }
        Label::Done
    }
}
