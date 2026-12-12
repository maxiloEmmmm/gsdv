//! [50] Dumping and undumping the tables (tex.web §1299–§1329).
//!
//! The format file is a `word_file` (`io::WordFile`): every item is one
//! `memory_word`, written with `dump_*` and read back with `undump_*`
//! (§1305–§1306), in exactly the order of tex.web §1307–§1327.

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &["", ".fmt"];

/// §1303 `goto bad_fmt`: the format file is unacceptable. `load_fmt_file`
/// runs its undump steps in a closure returning `Result<(), BadFmt>`, so
/// the local `goto` becomes `?`/`return Err(BadFmt)` and the label is the
/// closure's caller.
struct BadFmt;

/// The string-pool check value that TANGLE writes as `@$` (§1307, §1308):
/// "check that strings are the same". rtex has no `TEX.POOL`; its pool
/// constants are `strings::POOL_STRINGS`, so the check value is computed
/// over them (length and characters of each string, in order) with
/// TANGLE's recurrence `c:=c+c+x` modulo `check_sum_prime` (2^29-73),
/// starting at 271828. A format written by an rtex with other pool
/// constants is rejected. Example: same build -> same value.
fn pool_check_sum() -> i32 {
    /// TANGLE's `check_sum_prime`, `@'3777777667`.
    const CHECK_SUM_PRIME: i64 = 0o3777777667;
    let mut c: i64 = 271828;
    let mut fold = |x: i64| {
        c = c + c + x;
        while c > CHECK_SUM_PRIME {
            c -= CHECK_SUM_PRIME;
        }
    };
    for lit in POOL_STRINGS.iter().flat_map(|p| p.iter()) {
        fold(lit.len() as i64);
        for b in lit.bytes() {
            fold(b as i64);
        }
    }
    c as i32
}

impl Globals {
    /// §1305 `dump_wd(#)`: `fmt_file^:=#; put(fmt_file)`.
    /// Example: `dump_wd(mem[k])` -> one word written.
    fn dump_wd(&mut self, w: MemoryWord) {
        self.fmt_file.put(w);
    }

    /// §1305 `dump_int(#)`: `fmt_file^.int:=#; put(fmt_file)`.
    /// Example: `dump_int(69069)` -> a word whose `int` is 69069.
    fn dump_int(&mut self, x: i32) {
        let mut w = MemoryWord(0);
        w.set_int(x);
        self.fmt_file.put(w);
    }

    /// §1305 `dump_hh(#)`: `fmt_file^.hh:=#; put(fmt_file)`.
    /// Example: `dump_hh(hash[p])`.
    fn dump_hh(&mut self, w: TwoHalves) {
        self.fmt_file.put(w);
    }

    /// §1305 `dump_qqqq(#)`: `fmt_file^.qqqq:=#; put(fmt_file)`.
    /// Example: `dump_qqqq(font_check[k])`.
    fn dump_qqqq(&mut self, w: FourQuarters) {
        self.fmt_file.put(w);
    }

    /// §1306 `undump_wd(#)`: `get(fmt_file); #:=fmt_file^`.
    /// Example: `mem[k] = undump_wd()`.
    fn undump_wd(&mut self) -> MemoryWord {
        self.fmt_file.get();
        self.fmt_file.cur()
    }

    /// §1306 `undump_int(#)`: `get(fmt_file); #:=fmt_file^.int`.
    /// Example: the word written by `dump_int(5)` -> `5`.
    fn undump_int(&mut self) -> i32 {
        self.fmt_file.get();
        self.fmt_file.cur().int()
    }

    /// §1306 `undump_hh(#)`: `get(fmt_file); #:=fmt_file^.hh`.
    /// Example: `hash[p] = undump_hh()`.
    fn undump_hh(&mut self) -> TwoHalves {
        self.fmt_file.get();
        self.fmt_file.cur()
    }

    /// §1306 `undump_qqqq(#)`: `get(fmt_file); #:=fmt_file^.qqqq`.
    /// Example: `font_check[k] = undump_qqqq()`.
    fn undump_qqqq(&mut self) -> FourQuarters {
        self.fmt_file.get();
        self.fmt_file.cur()
    }

    /// §1306 `undump(a)(b)(#)`: reads an integer that must lie in
    /// `a..=b`, else `goto bad_fmt`.
    /// Example: `undump(0, 255)` on 300 -> `Err(BadFmt)`.
    fn undump(&mut self, a: i32, b: i32) -> Result<i32, BadFmt> {
        let x = self.undump_int();
        if x < a || x > b { Err(BadFmt) } else { Ok(x) }
    }

    /// §1306 `undump_size(a)(b)(name)(#)`: reads an integer that must be
    /// at least `a`; above `b` it reports `too_small(name)` (§1303) and
    /// goes to `bad_fmt`.
    /// Example: `undump_size(0, pool_size, "string pool size")` on a too
    /// large value -> `---! Must increase the string pool size`, `Err`.
    fn undump_size(&mut self, a: i32, b: i32, name: &'static str) -> Result<i32, BadFmt> {
        let x = self.undump_int();
        if x < a {
            return Err(BadFmt);
        }
        if x > b {
            // §1303 too_small(#): wake_up_terminal (do_nothing)
            self.wterm(b"---! Must increase the ");
            self.wterm_ln(name.as_bytes());
            return Err(BadFmt);
        }
        Ok(x)
    }

    /// §1309 `dump_four_ASCII`: dumps `str_pool[k..k+4)` as one `qqqq`.
    /// Example: `"abcd"` at `k` -> `qqqq(97,98,99,100)`.
    fn dump_four_ascii(&mut self, k: i32) {
        let w = MemoryWord::qqqq(
            qi(so(self.str_pool[k] as i32)),
            qi(so(self.str_pool[k + 1] as i32)),
            qi(so(self.str_pool[k + 2] as i32)),
            qi(so(self.str_pool[k + 3] as i32)),
        );
        self.dump_qqqq(w);
    }

    /// §1310 `undump_four_ASCII`: restores `str_pool[k..k+4)` from one
    /// `qqqq`. Example: `qqqq(97,98,99,100)` -> `"abcd"` at `k`.
    fn undump_four_ascii(&mut self, k: i32) {
        let w = self.undump_qqqq();
        self.str_pool[k] = si(qo(w.b0())) as u8;
        self.str_pool[k + 1] = si(qo(w.b1())) as u8;
        self.str_pool[k + 2] = si(qo(w.b2())) as u8;
        self.str_pool[k + 3] = si(qo(w.b3())) as u8;
    }

    /// §1302 `store_fmt_file`: INITEX's `\dump`: writes the string pool,
    /// dynamic memory, `eqtb`, hash, fonts and hyphenation tables to
    /// `<jobname>.fmt` (§1304–§1329), printing statistics as it goes.
    /// Example: `initex '\dump'` -> `texput.fmt` and `Beginning to dump on
    /// file texput.fmt`.
    pub fn store_fmt_file(&mut self) {
        // §1304 If dumping is not allowed, abort
        if self.save_ptr != 0 {
            self.print_err("You can't dump inside a group");
            self.help(&["`{...\\dump}' is a no-no."]);
            // §93 succumb (expanded: errors.rs keeps the macro private)
            if self.interaction == ERROR_STOP_MODE {
                self.interaction = SCROLL_MODE; // no more interaction
            }
            if self.log_opened {
                self.error();
            }
            if cfg!(feature = "debug") && self.interaction > BATCH_MODE {
                self.debug_help();
            }
            self.history = FATAL_ERROR_STOP;
            self.jump_out(); // irrecoverable error
        }
        // §1328 Create the format_ident, open the format file, and inform
        // the user that dumping has begun
        self.selector = NEW_STRING;
        self.print(" (preloaded format=");
        self.print(self.job_name);
        self.print_char(b' ' as i32);
        self.print_int(self.year());
        self.print_char(b'.' as i32);
        self.print_int(self.month());
        self.print_char(b'.' as i32);
        self.print_int(self.day());
        self.print_char(b')' as i32);
        if self.interaction == BATCH_MODE {
            self.selector = LOG_ONLY;
        } else {
            self.selector = TERM_AND_LOG;
        }
        self.str_room(1);
        self.format_ident = self.make_string();
        self.pack_job_name(".fmt"); // format_extension (§520)
        loop {
            let path = file_path(&self.name_of_file, self.name_length);
            if w_open_out(&mut self.fmt_file, &path) {
                break;
            }
            self.prompt_file_name("format file name", ".fmt");
        }
        self.print_nl("Beginning to dump on file ");
        let s = self.make_name_string(); // w_make_name_string(fmt_file)
        self.slow_print(s);
        self.flush_string();
        self.print_nl("");
        self.slow_print(self.format_ident);

        // §1307 Dump constants for consistency check
        self.dump_int(pool_check_sum()); // @$
        self.dump_int(MEM_BOT);
        self.dump_int(MEM_TOP);
        self.dump_int(EQTB_SIZE);
        self.dump_int(HASH_PRIME);
        self.dump_int(HYPH_SIZE);

        // §1309 Dump the string pool
        self.dump_int(self.pool_ptr);
        self.dump_int(self.str_ptr);
        for k in 0..=self.str_ptr {
            self.dump_int(self.str_start[k]);
        }
        let mut k = 0;
        while k + 4 < self.pool_ptr {
            self.dump_four_ascii(k);
            k += 4;
        }
        k = self.pool_ptr - 4;
        self.dump_four_ascii(k);
        self.print_ln();
        self.print_int(self.str_ptr);
        self.print(" strings of total length ");
        self.print_int(self.pool_ptr);

        // §1311 Dump the dynamic memory
        self.sort_avail();
        self.var_used = 0;
        self.dump_int(self.lo_mem_max);
        self.dump_int(self.rover);
        let mut p = MEM_BOT;
        let mut q = self.rover;
        let mut x = 0;
        loop {
            for k in p..=q + 1 {
                self.dump_wd(self.mem[k]);
            }
            x = x + q + 2 - p;
            self.var_used = self.var_used + q - p;
            p = q + self.node_size(q);
            q = self.rlink(q);
            if q == self.rover {
                break;
            }
        }
        self.var_used = self.var_used + self.lo_mem_max - p;
        self.dyn_used = self.mem_end + 1 - self.hi_mem_min;
        for k in p..=self.lo_mem_max {
            self.dump_wd(self.mem[k]);
        }
        x = x + self.lo_mem_max + 1 - p;
        self.dump_int(self.hi_mem_min);
        self.dump_int(self.avail);
        for k in self.hi_mem_min..=self.mem_end {
            self.dump_wd(self.mem[k]);
        }
        x = x + self.mem_end + 1 - self.hi_mem_min;
        p = self.avail;
        while p != NULL {
            self.dyn_used -= 1;
            p = self.link(p);
        }
        self.dump_int(self.var_used);
        self.dump_int(self.dyn_used);
        self.print_ln();
        self.print_int(x);
        self.print(" memory locations dumped; current usage is ");
        self.print_int(self.var_used);
        self.print_char(b'&' as i32);
        self.print_int(self.dyn_used);

        // §1313 Dump the table of equivalents
        // §1315 Dump regions 1 to 4 of eqtb
        k = ACTIVE_BASE;
        let mut j;
        let mut l;
        loop {
            j = k;
            'done1: {
                'found1: {
                    while j < INT_BASE - 1 {
                        if self.equiv(j) == self.equiv(j + 1)
                            && self.eq_type(j) == self.eq_type(j + 1)
                            && self.eq_level(j) == self.eq_level(j + 1)
                        {
                            break 'found1;
                        }
                        j += 1;
                    }
                    l = INT_BASE;
                    break 'done1; // j=int_base-1
                }
                // found1:
                j += 1;
                l = j;
                while j < INT_BASE - 1 {
                    if self.equiv(j) != self.equiv(j + 1)
                        || self.eq_type(j) != self.eq_type(j + 1)
                        || self.eq_level(j) != self.eq_level(j + 1)
                    {
                        break 'done1;
                    }
                    j += 1;
                }
            }
            // done1:
            self.dump_int(l - k);
            while k < l {
                self.dump_wd(self.eqtb[k]);
                k += 1;
            }
            k = j + 1;
            self.dump_int(k - l);
            if k == INT_BASE {
                break;
            }
        }
        // §1316 Dump regions 5 and 6 of eqtb
        loop {
            j = k;
            'done2: {
                'found2: {
                    while j < EQTB_SIZE {
                        if self.eqtb[j].int() == self.eqtb[j + 1].int() {
                            break 'found2;
                        }
                        j += 1;
                    }
                    l = EQTB_SIZE + 1;
                    break 'done2; // j=eqtb_size
                }
                // found2:
                j += 1;
                l = j;
                while j < EQTB_SIZE {
                    if self.eqtb[j].int() != self.eqtb[j + 1].int() {
                        break 'done2;
                    }
                    j += 1;
                }
            }
            // done2:
            self.dump_int(l - k);
            while k < l {
                self.dump_wd(self.eqtb[k]);
                k += 1;
            }
            k = j + 1;
            self.dump_int(k - l);
            if k > EQTB_SIZE {
                break;
            }
        }
        self.dump_int(self.par_loc);
        self.dump_int(self.write_loc);
        // §1318 Dump the hash table
        self.dump_int(self.hash_used);
        self.cs_count = FROZEN_CONTROL_SEQUENCE - 1 - self.hash_used;
        for p in HASH_BASE..=self.hash_used {
            if self.text(p) != 0 {
                self.dump_int(p);
                self.dump_hh(self.hash[p]);
                self.cs_count += 1;
            }
        }
        for p in self.hash_used + 1..=UNDEFINED_CONTROL_SEQUENCE - 1 {
            self.dump_hh(self.hash[p]);
        }
        self.dump_int(self.cs_count);
        self.print_ln();
        self.print_int(self.cs_count);
        self.print(" multiletter control sequences");

        // §1320 Dump the font information
        self.dump_int(self.fmem_ptr);
        for k in 0..=self.fmem_ptr - 1 {
            self.dump_wd(self.font_info[k]);
        }
        self.dump_int(self.font_ptr);
        for k in NULL_FONT..=self.font_ptr {
            // §1322 Dump the array info for internal font number k
            self.dump_qqqq(self.font_check[k]);
            self.dump_int(self.font_size[k]);
            self.dump_int(self.font_dsize[k]);
            self.dump_int(self.font_params[k]);
            self.dump_int(self.hyphen_char[k]);
            self.dump_int(self.skew_char[k]);
            self.dump_int(self.font_name[k]);
            self.dump_int(self.font_area[k]);
            self.dump_int(self.font_bc[k]);
            self.dump_int(self.font_ec[k]);
            self.dump_int(self.char_base[k]);
            self.dump_int(self.width_base[k]);
            self.dump_int(self.height_base[k]);
            self.dump_int(self.depth_base[k]);
            self.dump_int(self.italic_base[k]);
            self.dump_int(self.lig_kern_base[k]);
            self.dump_int(self.kern_base[k]);
            self.dump_int(self.exten_base[k]);
            self.dump_int(self.param_base[k]);
            self.dump_int(self.font_glue[k]);
            self.dump_int(self.bchar_label[k]);
            self.dump_int(self.font_bchar[k]);
            self.dump_int(self.font_false_bchar[k]);
            self.print_nl("\\font");
            self.print_esc(self.font_id_text(k));
            self.print_char(b'=' as i32);
            self.print_file_name(self.font_name[k], self.font_area[k], self.s(""));
            if self.font_size[k] != self.font_dsize[k] {
                self.print(" at ");
                self.print_scaled(self.font_size[k]);
                self.print("pt");
            }
        }
        self.print_ln();
        self.print_int(self.fmem_ptr - 7);
        self.print(" words of font info for ");
        self.print_int(self.font_ptr - FONT_BASE);
        self.print(" preloaded font");
        if self.font_ptr != FONT_BASE + 1 {
            self.print_char(b's' as i32);
        }

        // §1324 Dump the hyphenation tables
        self.dump_int(self.hyph_count);
        for k in 0..=HYPH_SIZE {
            if self.hyph_word[k] != 0 {
                self.dump_int(k);
                self.dump_int(self.hyph_word[k]);
                self.dump_int(self.hyph_list[k]);
            }
        }
        self.print_ln();
        self.print_int(self.hyph_count);
        self.print(" hyphenation exception");
        if self.hyph_count != 1 {
            self.print_char(b's' as i32);
        }
        if self.trie_not_ready {
            self.init_trie();
        }
        self.dump_int(self.trie_max);
        for k in 0..=self.trie_max {
            self.dump_hh(self.trie[k]);
        }
        self.dump_int(self.trie_op_ptr);
        for k in 1..=self.trie_op_ptr {
            self.dump_int(self.hyf_distance[k]);
            self.dump_int(self.hyf_num[k]);
            self.dump_int(self.hyf_next[k]);
        }
        self.print_nl("Hyphenation trie of length ");
        self.print_int(self.trie_max);
        self.print(" has ");
        self.print_int(self.trie_op_ptr);
        self.print(" op");
        if self.trie_op_ptr != 1 {
            self.print_char(b's' as i32);
        }
        self.print(" out of ");
        self.print_int(TRIE_OP_SIZE);
        for k in (0..=255).rev() {
            if self.trie_used[k] > MIN_QUARTERWORD {
                self.print_nl("  ");
                self.print_int(qo(self.trie_used[k]));
                self.print(" for language ");
                self.print_int(k);
                self.dump_int(k);
                self.dump_int(qo(self.trie_used[k]));
            }
        }

        // §1326 Dump a couple more things and the closing check word
        self.dump_int(self.interaction);
        self.dump_int(self.format_ident);
        self.dump_int(69069);
        self.set_tracing_stats(0);

        // §1329 Close the format file
        w_close(&mut self.fmt_file);
    }

    /// §1303 `load_fmt_file`: reads the format file opened by
    /// `open_fmt_file` (§524) back into the tables (§1308–§1327);
    /// `false` if it is incompatible with this TeX's table sizes or
    /// damaged. Example: a `plain.fmt` dumped by this rtex -> `true`; a
    /// truncated file -> `(Fatal format file error; I'm stymied)`, `false`.
    pub fn load_fmt_file(&mut self) -> bool {
        let undumped = (|| -> Result<(), BadFmt> {
            // §1308 Undump constants for consistency check
            let mut x = self.fmt_file.cur().int();
            if x != pool_check_sum() {
                return Err(BadFmt); // check that strings are the same
            }
            x = self.undump_int();
            if x != MEM_BOT {
                return Err(BadFmt);
            }
            x = self.undump_int();
            if x != MEM_TOP {
                return Err(BadFmt);
            }
            x = self.undump_int();
            if x != EQTB_SIZE {
                return Err(BadFmt);
            }
            x = self.undump_int();
            if x != HASH_PRIME {
                return Err(BadFmt);
            }
            x = self.undump_int();
            if x != HYPH_SIZE {
                return Err(BadFmt);
            }

            // §1310 Undump the string pool
            self.pool_ptr = self.undump_size(0, POOL_SIZE, "string pool size")?;
            self.str_ptr = self.undump_size(0, MAX_STRINGS, "max strings")?;
            for k in 0..=self.str_ptr {
                self.str_start[k] = self.undump(0, self.pool_ptr)?;
            }
            let mut k = 0;
            while k + 4 < self.pool_ptr {
                self.undump_four_ascii(k);
                k += 4;
            }
            k = self.pool_ptr - 4;
            self.undump_four_ascii(k);
            self.init_str_ptr = self.str_ptr;
            self.init_pool_ptr = self.pool_ptr;

            // §1312 Undump the dynamic memory
            self.lo_mem_max = self.undump(LO_MEM_STAT_MAX + 1000, HI_MEM_STAT_MIN - 1)?;
            self.rover = self.undump(LO_MEM_STAT_MAX + 1, self.lo_mem_max)?;
            let mut p = MEM_BOT;
            let mut q = self.rover;
            loop {
                for k in p..=q + 1 {
                    self.mem[k] = self.undump_wd();
                }
                p = q + self.node_size(q);
                if p > self.lo_mem_max || (q >= self.rlink(q) && self.rlink(q) != self.rover) {
                    return Err(BadFmt);
                }
                q = self.rlink(q);
                if q == self.rover {
                    break;
                }
            }
            for k in p..=self.lo_mem_max {
                self.mem[k] = self.undump_wd();
            }
            if MEM_MIN < MEM_BOT - 2 {
                // make more low memory available
                p = self.llink(self.rover);
                q = MEM_MIN + 1;
                self.set_link(MEM_MIN, NULL);
                self.set_info(MEM_MIN, NULL); // we don't use the bottom word
                self.set_rlink(p, q);
                self.set_llink(self.rover, q);
                self.set_rlink(q, self.rover);
                self.set_llink(q, p);
                self.set_link(q, EMPTY_FLAG);
                self.set_node_size(q, MEM_BOT - q);
            }
            self.hi_mem_min = self.undump(self.lo_mem_max + 1, HI_MEM_STAT_MIN)?;
            self.avail = self.undump(NULL, MEM_TOP)?;
            self.mem_end = MEM_TOP;
            for k in self.hi_mem_min..=self.mem_end {
                self.mem[k] = self.undump_wd();
            }
            self.var_used = self.undump_int();
            self.dyn_used = self.undump_int();

            // §1314 Undump the table of equivalents
            // §1317 Undump regions 1 to 6 of eqtb
            k = ACTIVE_BASE;
            loop {
                x = self.undump_int();
                if x < 1 || k + x > EQTB_SIZE + 1 {
                    return Err(BadFmt);
                }
                for j in k..=k + x - 1 {
                    self.eqtb[j] = self.undump_wd();
                }
                k += x;
                x = self.undump_int();
                if x < 0 || k + x > EQTB_SIZE + 1 {
                    return Err(BadFmt);
                }
                for j in k..=k + x - 1 {
                    self.eqtb[j] = self.eqtb[k - 1];
                }
                k += x;
                if k > EQTB_SIZE {
                    break;
                }
            }
            self.par_loc = self.undump(HASH_BASE, FROZEN_CONTROL_SEQUENCE)?;
            self.par_token = CS_TOKEN_FLAG + self.par_loc;
            self.write_loc = self.undump(HASH_BASE, FROZEN_CONTROL_SEQUENCE)?;
            // §1319 Undump the hash table
            self.hash_used = self.undump(HASH_BASE, FROZEN_CONTROL_SEQUENCE)?;
            p = HASH_BASE - 1;
            loop {
                p = self.undump(p + 1, self.hash_used)?;
                self.hash[p] = self.undump_hh();
                if p == self.hash_used {
                    break;
                }
            }
            for p in self.hash_used + 1..=UNDEFINED_CONTROL_SEQUENCE - 1 {
                self.hash[p] = self.undump_hh();
            }
            self.cs_count = self.undump_int();

            // §1321 Undump the font information
            self.fmem_ptr = self.undump_size(7, FONT_MEM_SIZE, "font mem size")?;
            for k in 0..=self.fmem_ptr - 1 {
                self.font_info[k] = self.undump_wd();
            }
            self.font_ptr = self.undump_size(FONT_BASE, FONT_MAX, "font max")?;
            for k in NULL_FONT..=self.font_ptr {
                // §1323 Undump the array info for internal font number k
                self.font_check[k] = self.undump_qqqq();
                self.font_size[k] = self.undump_int();
                self.font_dsize[k] = self.undump_int();
                self.font_params[k] = self.undump(MIN_HALFWORD, MAX_HALFWORD)?;
                self.hyphen_char[k] = self.undump_int();
                self.skew_char[k] = self.undump_int();
                self.font_name[k] = self.undump(0, self.str_ptr)?;
                self.font_area[k] = self.undump(0, self.str_ptr)?;
                self.font_bc[k] = self.undump(0, 255)?;
                self.font_ec[k] = self.undump(0, 255)?;
                self.char_base[k] = self.undump_int();
                self.width_base[k] = self.undump_int();
                self.height_base[k] = self.undump_int();
                self.depth_base[k] = self.undump_int();
                self.italic_base[k] = self.undump_int();
                self.lig_kern_base[k] = self.undump_int();
                self.kern_base[k] = self.undump_int();
                self.exten_base[k] = self.undump_int();
                self.param_base[k] = self.undump_int();
                self.font_glue[k] = self.undump(MIN_HALFWORD, self.lo_mem_max)?;
                self.bchar_label[k] = self.undump(0, self.fmem_ptr - 1)?;
                self.font_bchar[k] = self.undump(MIN_QUARTERWORD, NON_CHAR)?;
                self.font_false_bchar[k] = self.undump(MIN_QUARTERWORD, NON_CHAR)?;
            }

            // §1325 Undump the hyphenation tables
            self.hyph_count = self.undump(0, HYPH_SIZE)?;
            for _k in 1..=self.hyph_count {
                let j = self.undump(0, HYPH_SIZE)?;
                self.hyph_word[j] = self.undump(0, self.str_ptr)?;
                self.hyph_list[j] = self.undump(MIN_HALFWORD, MAX_HALFWORD)?;
            }
            let mut j = self.undump_size(0, TRIE_SIZE, "trie size")?;
            self.trie_max = j; // init..tini
            for k in 0..=j {
                self.trie[k] = self.undump_hh();
            }
            j = self.undump_size(0, TRIE_OP_SIZE, "trie op size")?;
            self.trie_op_ptr = j; // init..tini
            for k in 1..=j {
                self.hyf_distance[k] = self.undump(0, 63)?; // a small_number
                self.hyf_num[k] = self.undump(0, 63)?;
                self.hyf_next[k] = self.undump(MIN_QUARTERWORD, MAX_QUARTERWORD)?;
            }
            for k in 0..=255 {
                self.trie_used[k] = MIN_QUARTERWORD; // init..tini
            }
            k = 256;
            while j > 0 {
                k = self.undump(0, k - 1)?;
                x = self.undump(1, j)?;
                self.trie_used[k] = qi(x); // init..tini
                j -= x;
                self.op_start[k] = qo(j);
            }
            self.trie_not_ready = false; // init..tini

            // §1327 Undump a couple more things and the closing check word
            self.interaction = self.undump(BATCH_MODE, ERROR_STOP_MODE)?;
            self.format_ident = self.undump(0, self.str_ptr)?;
            x = self.undump_int();
            if x != 69069 || self.fmt_file.eof() {
                return Err(BadFmt);
            }
            Ok(())
        })();
        match undumped {
            Ok(()) => true, // it worked!
            Err(BadFmt) => {
                // bad_fmt: wake_up_terminal (do_nothing)
                self.wterm_ln(b"(Fatal format file error; I'm stymied)");
                false
            }
        }
    }
}
