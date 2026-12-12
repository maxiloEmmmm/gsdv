//! [53a] e-TeX pseudo files: `\scantokens` and `\readline`
//! (etex.web §1482–§1496).
//!
//! `Cases for input` (§1484) is spliced into `expand` §378,
//! `Handle \readline and goto done` (§1496) into `read_toks` §483.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §1488 `pseudo_start`: `\scantokens`: scans a general text, turns
    /// it into a pseudo file and starts reading it like `\input`.
    /// Example: `\scantokens{a}` reads the line `a ` from a pseudo file.
    pub fn pseudo_start(&mut self) {
        self.scan_general_text();
        let old_setting = self.selector;
        self.selector = NEW_STRING;
        self.token_show(TEMP_HEAD);
        self.selector = old_setting;
        self.flush_list(self.link(TEMP_HEAD));
        self.str_room(1);
        let s = self.make_string(); // string to be converted into a pseudo file
        // §1489 Convert string s into a new pseudo file
        self.str_pool[self.pool_ptr] = b' ';
        let mut l = self.str_start[s]; // index into str_pool
        let nl = self.new_line_char();
        let p = self.get_avail();
        let mut q = p;
        while l < self.pool_ptr {
            let mut m = l; // index into str_pool
            while l < self.pool_ptr && self.str_pool[l] as i32 != nl {
                l += 1;
            }
            let mut sz = (l - m + 7) / 4;
            if sz == 1 {
                sz = 2;
            }
            let mut r = self.get_node(sz);
            self.set_link(q, r);
            q = r;
            self.set_info(q, hi(sz));
            while sz > 2 {
                sz -= 1;
                r += 1;
                let w = MemoryWord::qqqq(
                    qi(self.str_pool[m] as i32),
                    qi(self.str_pool[m + 1] as i32),
                    qi(self.str_pool[m + 2] as i32),
                    qi(self.str_pool[m + 3] as i32),
                );
                self.mem[r] = w;
                m += 4;
            }
            let mut w = MemoryWord::qqqq(
                qi(b' ' as i32),
                qi(b' ' as i32),
                qi(b' ' as i32),
                qi(b' ' as i32),
            );
            if l > m {
                w.set_b0(qi(self.str_pool[m] as i32));
                if l > m + 1 {
                    w.set_b1(qi(self.str_pool[m + 1] as i32));
                    if l > m + 2 {
                        w.set_b2(qi(self.str_pool[m + 2] as i32));
                        if l > m + 3 {
                            w.set_b3(qi(self.str_pool[m + 3] as i32));
                        }
                    }
                }
            }
            self.mem[r + 1] = w;
            if self.str_pool[l] as i32 == nl {
                l += 1;
            }
        }
        self.set_info(p, self.link(p));
        self.set_link(p, self.pseudo_files);
        self.pseudo_files = p;
        self.flush_string();
        // §1490 Initiate input from new pseudo file
        self.begin_file_reading(); // set up cur_file and new level of input
        self.line = 0;
        self.cur_input.limit_field = self.cur_input.start_field;
        self.cur_input.loc_field = self.cur_input.limit_field + 1; // force line read
        if self.tracing_scan_tokens() > 0 {
            if self.term_offset > MAX_PRINT_LINE - 3 {
                self.print_ln();
            } else if self.term_offset > 0 || self.file_offset > 0 {
                self.print_char(b' ' as i32);
            }
            self.cur_input.name_field = 19;
            self.print("( ");
            self.open_parens += 1;
            self.update_terminal();
        } else {
            self.cur_input.name_field = 18;
        }
    }

    /// §1491 `pseudo_input`: inputs the next line of the current pseudo
    /// file into `buffer[first..last)`, or returns `false` at its end.
    /// Example: pseudo file `a\nb` -> `a`, `b`, then `false`.
    pub fn pseudo_input(&mut self) -> bool {
        self.last = self.first; // cf. Matthew 19:30
        let p = self.info(self.pseudo_files); // current line from pseudo file
        if p == NULL {
            false
        } else {
            self.set_info(self.pseudo_files, self.link(p));
            let sz = ho(self.info(p)); // size of node p
            if 4 * sz - 3 >= BUF_SIZE - self.last {
                // §35 Report overflow of the input buffer, and abort
                if self.format_ident == 0 {
                    self.wterm_ln(b"Buffer size exceeded!");
                    std::panic::panic_any(JumpOut(FINAL_END));
                } else {
                    self.cur_input.loc_field = self.first;
                    self.cur_input.limit_field = self.last - 1;
                    self.overflow("buffer size", BUF_SIZE);
                }
            }
            self.last = self.first;
            for r in p + 1..=p + sz - 1 {
                let w = self.mem[r];
                self.buffer[self.last] = w.b0();
                self.buffer[self.last + 1] = w.b1();
                self.buffer[self.last + 2] = w.b2();
                self.buffer[self.last + 3] = w.b3();
                self.last += 4;
            }
            if self.last >= self.max_buf_stack {
                self.max_buf_stack = self.last + 1;
            }
            while self.last > self.first && self.buffer[self.last - 1] == b' ' as i32 {
                self.last -= 1;
            }
            self.free_node(p, sz);
            true
        }
    }

    /// §1492 `pseudo_close`: closes the top level pseudo file.
    /// Example: after `\scantokens{x}` ends -> `pseudo_files` popped.
    pub fn pseudo_close(&mut self) {
        let mut p = self.link(self.pseudo_files);
        let mut q = self.info(self.pseudo_files);
        self.free_avail(self.pseudo_files);
        self.pseudo_files = p;
        while q != NULL {
            p = q;
            q = self.link(p);
            self.free_node(p, ho(self.info(p)));
        }
    }
}
