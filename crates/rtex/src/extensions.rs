//! [53] Extensions (tex.web §1340–§1378).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &["", ".tex"];

// §586 DVI opcodes used by `special_out` (§1368) and the `synch_h`/`synch_v`
// macros (§616). The skeleton's [31] does not export them yet; these private
// copies shadow the prelude glob, so a later `pub const` there is harmless.
/// §586 `right1`: move right.
const RIGHT1: i32 = 143;
/// §586 `down1`: move down.
const DOWN1: i32 = 157;
/// §586 `xxx1`: extension to DVI primitives.
const XXX1: i32 = 239;
/// §586 `xxx4`: potentially long extension to DVI primitives.
const XXX4: i32 = 242;

/// §1341 `close_node`: `subtype` in whatsits that represent streams to .{closeout}
pub const CLOSE_NODE: i32 = 2;
/// §1341 `language_node`: `subtype` in whatsits that change the current language
pub const LANGUAGE_NODE: i32 = 4;
/// §1341 `open_node`: `subtype` in whatsits that represent files to .{openout}
pub const OPEN_NODE: i32 = 0;
/// §1341 `open_node_size`: number of words in an open/whatsit node
pub const OPEN_NODE_SIZE: i32 = 3;
/// §1341 `special_node`: `subtype` in whatsits that represent .{special} things
pub const SPECIAL_NODE: i32 = 3;
/// §1341 `write_node`: `subtype` in whatsits that represent things to .{write}
pub const WRITE_NODE: i32 = 1;
/// §1341 `write_node_size`: number of words in a write/whatsit node
pub const WRITE_NODE_SIZE: i32 = 2;
/// §1344 `immediate_code`: command modifier for .{immediate}
pub const IMMEDIATE_CODE: i32 = 4;
/// §1344 `set_language_code`: command modifier for .{setlanguage}
pub const SET_LANGUAGE_CODE: i32 = 5;
/// §1371 `end_write_token`.
pub const END_WRITE_TOKEN: i32 = CS_TOKEN_FLAG + END_WRITE;

impl Globals {
    crate::mem_field!(
        /// §1341 `what_lang(#)==link(#+1)`: language number, in the range `0..255`.
        what_lang, set_what_lang, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §1341 `what_lhm(#)==type(#+1)`: minimum left fragment, in the range `1..63`.
        what_lhm, set_what_lhm, b0, set_b0, 1
    );
    crate::mem_field!(
        /// §1341 `what_rhm(#)==subtype(#+1)`: minimum right fragment, in the range `1..63`.
        what_rhm, set_what_rhm, b1, set_b1, 1
    );
    crate::mem_field!(
        /// §1341 `write_tokens(#)==link(#+1)`: reference count of token list to write.
        write_tokens, set_write_tokens, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §1341 `write_stream(#)==info(#+1)`: stream number (0 to 17).
        write_stream, set_write_stream, lh, set_lh, 1
    );
    crate::mem_field!(
        /// §1341 `open_name(#)==link(#+1)`: string number of file name to open.
        open_name, set_open_name, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §1341 `open_area(#)==info(#+2)`: string number of file area for `open_name`.
        open_area, set_open_area, lh, set_lh, 2
    );
    crate::mem_field!(
        /// §1341 `open_ext(#)==link(#+2)`: string number of file extension for `open_name`.
        open_ext, set_open_ext, rh, set_rh, 2
    );

    /// §1362 `adv_past(#)`: a language whatsit `p` passed by the
    /// `line_break` (§866) or pre-hyphenation (§896) loop sets the current
    /// language and hyphen minima. Example: `\setlanguage1` node ->
    /// `cur_lang=1`, `l_hyf=what_lhm(p)`, `r_hyf=what_rhm(p)`.
    #[inline]
    pub fn adv_past(&mut self, p: i32) {
        if self.subtype(p) == LANGUAGE_NODE {
            self.cur_lang = self.what_lang(p);
            self.l_hyf = self.what_lhm(p);
            self.r_hyf = self.what_rhm(p);
        }
    }

    /// §1348 `do_extension`: carries out an `extension` command
    /// (`\openout`, `\write`, `\closeout`, `\special`, `\immediate`,
    /// `\setlanguage`) in any mode; §1351–§1354, §1375 and §1377 are
    /// its cases. Example: `\special{x}` -> a `special_node` whatsit
    /// appended to the current list.
    pub fn do_extension(&mut self) {
        match self.cur_chr {
            OPEN_NODE => {
                // §1351 Implement \openout
                self.new_write_whatsit(OPEN_NODE_SIZE);
                self.scan_optional_equals();
                self.scan_file_name();
                let tail = self.cur_list.tail_field;
                self.set_open_name(tail, self.cur_name);
                self.set_open_area(tail, self.cur_area);
                self.set_open_ext(tail, self.cur_ext);
            }
            WRITE_NODE => {
                // §1352 Implement \write
                let k = self.cur_cs;
                self.new_write_whatsit(WRITE_NODE_SIZE);
                self.cur_cs = k;
                let _p = self.scan_toks(false, false);
                let tail = self.cur_list.tail_field;
                self.set_write_tokens(tail, self.def_ref);
            }
            CLOSE_NODE => {
                // §1353 Implement \closeout
                self.new_write_whatsit(WRITE_NODE_SIZE);
                let tail = self.cur_list.tail_field;
                self.set_write_tokens(tail, NULL);
            }
            SPECIAL_NODE => {
                // §1354 Implement \special
                self.new_whatsit(SPECIAL_NODE, WRITE_NODE_SIZE);
                let tail = self.cur_list.tail_field;
                self.set_write_stream(tail, NULL);
                let _p = self.scan_toks(false, true);
                let tail = self.cur_list.tail_field;
                self.set_write_tokens(tail, self.def_ref);
            }
            IMMEDIATE_CODE => {
                // §1375 Implement \immediate
                self.get_x_token();
                if self.cur_cmd == EXTENSION && self.cur_chr <= CLOSE_NODE {
                    let p = self.cur_list.tail_field;
                    self.do_extension(); // append a whatsit node
                    self.out_what(self.cur_list.tail_field); // do the action immediately
                    self.flush_node_list(self.cur_list.tail_field);
                    self.cur_list.tail_field = p;
                    self.set_link(p, NULL);
                } else {
                    self.back_input();
                }
            }
            SET_LANGUAGE_CODE => {
                // §1377 Implement \setlanguage
                if self.cur_list.mode_field.abs() != HMODE {
                    self.report_illegal_case();
                } else {
                    self.new_whatsit(LANGUAGE_NODE, SMALL_NODE_SIZE);
                    self.scan_int();
                    // clang == aux.hh.rh (§213)
                    if self.cur_val <= 0 {
                        self.cur_list.aux_field.set_rh(0);
                    } else if self.cur_val > 255 {
                        self.cur_list.aux_field.set_rh(0);
                    } else {
                        self.cur_list.aux_field.set_rh(self.cur_val);
                    }
                    let tail = self.cur_list.tail_field;
                    self.set_what_lang(tail, self.cur_list.aux_field.rh());
                    let lhm = self.norm_min(self.left_hyphen_min());
                    self.set_what_lhm(tail, lhm);
                    let rhm = self.norm_min(self.right_hyphen_min());
                    self.set_what_rhm(tail, rhm);
                }
            }
            _ => self.confusion("ext1"),
        }
    }

    /// §1349 `new_whatsit`: appends a whatsit of subtype `s` and `w`
    /// words to the current list; only its first word is initialized.
    /// Example: `new_whatsit(special_node, write_node_size)` -> `tail` is
    /// the new node.
    pub fn new_whatsit(&mut self, s: i32, w: i32) {
        let p = self.get_node(w);
        self.set_type(p, WHATSIT_NODE);
        self.set_subtype(p, s);
        self.set_link(self.cur_list.tail_field, p);
        self.cur_list.tail_field = p;
    }

    /// §1350 `new_write_whatsit`: a whatsit of subtype `cur_chr` with
    /// `w` words and a `write_stream` number. `\write`/`\closeout`
    /// (`w=write_node_size`) map out-of-range streams to 16 (positive)
    /// or 17 (negative). Example: `\write-1` -> `write_stream=17`.
    pub fn new_write_whatsit(&mut self, w: i32) {
        self.new_whatsit(self.cur_chr, w);
        if w != WRITE_NODE_SIZE {
            self.scan_four_bit_int();
        } else {
            self.scan_int();
            if self.cur_val < 0 {
                self.cur_val = 17;
            } else if self.cur_val > 15 {
                self.cur_val = 16;
            }
        }
        let tail = self.cur_list.tail_field;
        self.set_write_stream(tail, self.cur_val);
    }

    /// §1355 `print_write_whatsit`: prints `\s` and the stream number
    /// of whatsit `p` (`*` for 16, `-` for 17).
    /// Example: `("write", p)` with stream 3 -> `\write3`.
    pub fn print_write_whatsit(&mut self, s: impl Into<PStr>, p: i32) {
        self.print_esc(s);
        if self.write_stream(p) < 16 {
            self.print_int(self.write_stream(p));
        } else if self.write_stream(p) == 16 {
            self.print_char(b'*' as i32);
        } else {
            self.print_char(b'-' as i32);
        }
    }

    /// §1368 `special_out`: sends the expanded token list of `\special`
    /// whatsit `p` to the DVI file as an `xxx1`/`xxx4` command.
    /// Example: `\special{ab}` -> DVI bytes `xxx1 2 'a' 'b'`.
    pub fn special_out(&mut self, p: i32) {
        /// §598 `dvi_out(#)` (a macro of [31]), expanded here so this
        /// module declares no method that chapter will own.
        /// Example: `dvi_out(g, xxx1)` -> one byte into `dvi_buf`.
        fn dvi_out(g: &mut Globals, x: i32) {
            g.dvi_buf[g.dvi_ptr] = x as u8;
            g.dvi_ptr += 1;
            if g.dvi_ptr == g.dvi_limit {
                g.dvi_swap();
            }
        }
        // §616 synch_h
        if self.cur_h != self.dvi_h {
            self.movement(self.cur_h - self.dvi_h, RIGHT1);
            self.dvi_h = self.cur_h;
        }
        // §616 synch_v
        if self.cur_v != self.dvi_v {
            self.movement(self.cur_v - self.dvi_v, DOWN1);
            self.dvi_v = self.cur_v;
        }
        let old_setting = self.selector;
        self.selector = NEW_STRING;
        self.show_token_list(
            self.link(self.write_tokens(p)),
            NULL,
            POOL_SIZE - self.pool_ptr,
        );
        self.selector = old_setting;
        self.str_room(1);
        if self.cur_length() < 256 {
            dvi_out(self, XXX1);
            dvi_out(self, self.cur_length());
        } else {
            dvi_out(self, XXX4);
            self.dvi_four(self.cur_length());
        }
        for k in self.str_start[self.str_ptr]..self.pool_ptr {
            dvi_out(self, so(self.str_pool[k] as i32));
        }
        self.pool_ptr = self.str_start[self.str_ptr]; // erase the string
    }

    /// §1370 `write_out`: expands the token list of `\write` whatsit `p`
    /// (§1371, with `\endwrite` as stopper) and prints it on its stream,
    /// or on the terminal/log if the stream is not open.
    /// Example: `\write16{x}` shipped out -> `x` on terminal and log.
    pub fn write_out(&mut self, p: i32) {
        // §1371 Expand macros in the token list and make link(def_ref)
        // point to the result
        let mut q = self.get_avail();
        self.set_info(q, RIGHT_BRACE_TOKEN + b'}' as i32);
        let r = self.get_avail();
        self.set_link(q, r);
        self.set_info(r, END_WRITE_TOKEN);
        self.begin_token_list(q, INSERTED); // §323 ins_list(q)
        self.begin_token_list(self.write_tokens(p), WRITE_TEXT);
        q = self.get_avail();
        self.set_info(q, LEFT_BRACE_TOKEN + b'{' as i32);
        self.begin_token_list(q, INSERTED); // §323 ins_list(q)
        // now we're ready to scan `{<token list>} \endwrite'
        let old_mode = self.cur_list.mode_field;
        // disable \prevdepth, \spacefactor, \lastskip, \prevgraf
        self.cur_list.mode_field = 0;
        self.cur_cs = self.write_loc;
        let _q = self.scan_toks(false, true); // expand macros, etc.
        self.get_token();
        if self.cur_tok != END_WRITE_TOKEN {
            // §1372 Recover from an unbalanced write command
            self.print_err("Unbalanced write command");
            self.help(&[
                "On this page there's a \\write with fewer real {'s than }'s.",
                "I can't handle that very well; good luck.",
            ]);
            self.error();
            loop {
                self.get_token();
                if self.cur_tok == END_WRITE_TOKEN {
                    break;
                }
            }
        }
        self.cur_list.mode_field = old_mode;
        self.end_token_list(); // conserve stack space
        let old_setting = self.selector;
        let j = self.write_stream(p);
        if self.write_open[j as usize] {
            self.selector = j;
        } else {
            // write to the terminal if file isn't open
            if j == 17 && self.selector == TERM_AND_LOG {
                self.selector = LOG_ONLY;
            }
            self.print_nl("");
        }
        self.token_show(self.def_ref);
        self.print_ln();
        self.flush_list(self.def_ref);
        self.selector = old_setting;
    }

    /// §1373 `out_what`: outputs whatsit `p` for `hlist_out`/`vlist_out`:
    /// opens, writes or closes a `\write` stream (§1374, not inside
    /// leaders) or emits a `\special`.
    /// Example: an `open_node` for stream 2 -> `write_file[2]` opened.
    pub fn out_what(&mut self, p: i32) {
        match self.subtype(p) {
            OPEN_NODE | WRITE_NODE | CLOSE_NODE => {
                // §1374 Do some work that has been queued up for \write
                if !self.doing_leaders {
                    let j = self.write_stream(p);
                    if self.subtype(p) == WRITE_NODE {
                        self.write_out(p);
                    } else {
                        if self.write_open[j as usize] {
                            a_close(&mut self.write_file[j]);
                        }
                        if self.subtype(p) == CLOSE_NODE {
                            self.write_open[j as usize] = false;
                        } else if j < 16 {
                            self.cur_name = self.open_name(p);
                            self.cur_area = self.open_area(p);
                            self.cur_ext = self.open_ext(p);
                            if self.cur_ext == self.s("") {
                                self.cur_ext = self.s(".tex");
                            }
                            // §529 pack_cur_name
                            self.pack_file_name(self.cur_name, self.cur_area, self.cur_ext);
                            loop {
                                let path = file_path(&self.name_of_file, self.name_length);
                                if a_open_out(&mut self.write_file[j], &path) {
                                    break;
                                }
                                self.prompt_file_name("output file name", ".tex");
                            }
                            self.write_open[j as usize] = true;
                        }
                    }
                }
            }
            SPECIAL_NODE => self.special_out(p),
            LANGUAGE_NODE => {} // do_nothing
            _ => self.confusion("ext4"),
        }
    }

    /// §1376 `fix_language`: appends a language whatsit when the
    /// `\language` in force differs from `clang` of the paragraph.
    /// Example: `\language=1` before a letter in a `clang=0` paragraph ->
    /// whatsit with `what_lang=1`, `clang=1`.
    pub fn fix_language(&mut self) {
        let l = if self.language() <= 0 {
            0
        } else if self.language() > 255 {
            0
        } else {
            self.language()
        };
        // clang == aux.hh.rh (§213)
        if l != self.cur_list.aux_field.rh() {
            self.new_whatsit(LANGUAGE_NODE, SMALL_NODE_SIZE);
            let tail = self.cur_list.tail_field;
            self.set_what_lang(tail, l);
            self.cur_list.aux_field.set_rh(l);
            let lhm = self.norm_min(self.left_hyphen_min());
            self.set_what_lhm(tail, lhm);
            let rhm = self.norm_min(self.right_hyphen_min());
            self.set_what_rhm(tail, rhm);
        }
    }
}
