//! [8] The input phase, pltotf.web §81–§108: reading the outer property
//! list, `FONTDIMEN`, `LIGTABLE`, `CHARACTER` and `VARCHAR` lists.
//! `read_lig_kern`, `read_char_info` and `read_input` are the packaged
//! procedures of §146 that hold §94, §103 and §82.

use super::globals::Globals;
use super::intro::{MAX_HEADER_BYTES, MAX_KERNS, MAX_LIG_STEPS, MAX_PARAM_WORDS};
use super::names::*;
use super::numeric::UNITY;
use super::scanning::ch;
use super::store::*;
use crate::pascal_io::int;

/// §98 `stop_flag`: value indicating `STOP` in a lig/kern program.
pub const STOP_FLAG: i32 = 128;
/// §98 `kern_flag`: op code for a kern step.
pub const KERN_FLAG: i32 = 128;

impl Globals {
    /// §146 `read_input` with §82 `Read all the input`: the outer level of
    /// the PL file, up to the end of the file.
    /// Example: `(DESIGNSIZE R 10.0)(CHARACTER C A)` -> both stored.
    pub fn read_input(&mut self) {
        self.cur_char = ch(b' ');
        loop {
            while self.cur_char == ch(b' ') {
                self.get_next();
            }
            if self.cur_char == ch(b'(') {
                self.read_a_font_property_value();
            } else if self.cur_char == ch(b')') && !self.input_has_ended {
                self.err_print("Extra right parenthesis");
                self.loc += 1;
                self.cur_char = ch(b' ');
            } else if !self.input_has_ended {
                self.junk_error();
            }
            if self.input_has_ended {
                break;
            }
        }
    }

    /// §83 `junk_error`: gets past material between properties.
    /// Example: `FOO (CHECKSUM O 0)` -> error, then stops at `(`.
    pub fn junk_error(&mut self) {
        self.err_print("There's junk here that is not in parentheses");
        self.skip_to_paren();
    }

    /// §84 `Read a font property value` with §85, the `case` on
    /// `cur_code`.
    /// Example: `(FAMILY NOVA)` -> `read_BCPL(family_loc,20)`.
    fn read_a_font_property_value(&mut self) {
        self.get_name();
        if self.cur_code == COMMENT_CODE {
            self.skip_to_end_of_item();
        } else if self.cur_code > CHARACTER_CODE {
            self.flush_error("This property name doesn't belong on the outer level");
        } else {
            match self.cur_code {
                CHECK_SUM_CODE => {
                    self.check_sum_specified = true;
                    self.read_four_bytes(CHECK_SUM_LOC);
                }
                DESIGN_SIZE_CODE => {
                    // §88 Read the design size
                    self.next_d = self.get_fix();
                    if self.next_d < UNITY {
                        self.err_print("The design size must be at least 1");
                    } else {
                        self.design_size = self.next_d;
                    }
                }
                DESIGN_UNITS_CODE => {
                    // §89 Read the design units
                    self.next_d = self.get_fix();
                    if self.next_d <= 0 {
                        self.err_print("The number of units per design size must be positive");
                    } else {
                        self.design_units = self.next_d;
                    }
                }
                CODING_SCHEME_CODE => self.read_bcpl(CODING_SCHEME_LOC, 40),
                FAMILY_CODE => self.read_bcpl(FAMILY_LOC, 20),
                FACE_CODE => {
                    let b = self.get_byte();
                    self.header_bytes[FACE_LOC] = b;
                }
                SEVEN_BIT_SAFE_FLAG_CODE => {
                    // §90 Read the seven-bit-safe flag
                    while self.cur_char == ch(b' ') {
                        self.get_next();
                    }
                    if self.cur_char == ch(b'T') {
                        self.seven_bit_safe_flag = true;
                    } else if self.cur_char == ch(b'F') {
                        self.seven_bit_safe_flag = false;
                    } else {
                        self.err_print("The flag value should be \"TRUE\" or \"FALSE\"");
                    }
                    self.skip_to_paren();
                }
                HEADER_CODE => self.read_an_indexed_header_word(),
                FONT_DIMEN_CODE => self.read_font_parameter_list(),
                LIG_TABLE_CODE => self.read_lig_kern(),
                BOUNDARY_CHAR_CODE => self.bchar = self.get_byte(),
                CHARACTER_CODE => self.read_char_info(),
                _ => {}
            }
            self.finish_the_property();
        }
    }

    /// §86 `read_four_bytes(l)`: a four-byte value into
    /// `header_bytes[l..l+3]`.
    /// Example: `(CHECKSUM O 32107654321)` -> bytes `D1 1F 58 D1` at 0.
    pub fn read_four_bytes(&mut self, l: i32) {
        self.get_four_bytes();
        self.header_bytes[l] = self.cur_bytes.b0;
        self.header_bytes[l + 1] = self.cur_bytes.b1;
        self.header_bytes[l + 2] = self.cur_bytes.b2;
        self.header_bytes[l + 3] = self.cur_bytes.b3;
    }

    /// §87 `read_BCPL(l,n)`: a string of at most `n-1` characters into the
    /// header in BCPL format (length byte first), padded with nulls.
    /// Example: `(FAMILY NOVA)` -> `4 "NOVA" 0…` at `family_loc`.
    pub fn read_bcpl(&mut self, l: i32, n: i32) {
        let mut k = l;
        while self.cur_char == ch(b' ') {
            self.get_next();
        }
        while self.cur_char != ch(b'(') && self.cur_char != ch(b')') {
            if k < l + n {
                k += 1;
            }
            if k < l + n {
                self.header_bytes[k] = self.cur_char;
            }
            self.get_next();
        }
        if k == l + n {
            let msg = format!(
                "String is too long; its first {} characters will be kept",
                int((n - 1) as i64, 1)
            );
            self.err_print(&msg);
            k -= 1;
        }
        self.header_bytes[l] = k - l;
        while k < l + n - 1 {
            // tidy up the remaining bytes by setting them to nulls
            k += 1;
            self.header_bytes[k] = 0;
        }
    }

    /// §91 `Read an indexed header word`: `(HEADER D c O value)`.
    /// Example: `(HEADER D 18 O 1)` -> `header_bytes[72..75] = 0 0 0 1`.
    fn read_an_indexed_header_word(&mut self) {
        self.c = self.get_byte();
        if self.c < 18 {
            self.skip_error("HEADER indices should be 18 or more");
        } else if 4 * self.c + 4 > MAX_HEADER_BYTES {
            self.skip_error("This HEADER index is too big for my present table size");
        } else {
            while self.header_ptr < 4 * self.c + 4 {
                self.header_bytes[self.header_ptr] = 0;
                self.header_ptr += 1;
            }
            self.read_four_bytes(4 * self.c);
        }
    }

    /// §92 `finish_inner_property_list`: puts the `)` back so that
    /// `finish_the_property` will be happy.
    /// Example: at the end of `(FONTDIMEN …)` -> `cur_char=")"`, `level+1`.
    fn finish_inner_property_list(&mut self) {
        self.loc -= 1;
        self.level += 1;
        self.cur_char = ch(b')');
    }

    /// §92 `Read font parameter list` with §93 `Read a parameter value`.
    /// Example: `(FONTDIMEN (SLANT R -.25) (QUAD D 18))` -> `param[1]`,
    /// `param[6]`, `np=6`.
    fn read_font_parameter_list(&mut self) {
        while self.level == 1 {
            while self.cur_char == ch(b' ') {
                self.get_next();
            }
            if self.cur_char == ch(b'(') {
                // §93 Read a parameter value
                self.get_name();
                if self.cur_code == COMMENT_CODE {
                    self.skip_to_end_of_item();
                } else if self.cur_code < PARAMETER_CODE || self.cur_code >= CHAR_WD_CODE {
                    self.flush_error("This property name doesn't belong in a FONTDIMEN list");
                } else {
                    if self.cur_code == PARAMETER_CODE {
                        self.c = self.get_byte();
                    } else {
                        self.c = self.cur_code - PARAMETER_CODE;
                    }
                    if self.c == 0 {
                        self.flush_error("PARAMETER index must not be zero");
                    } else if self.c > MAX_PARAM_WORDS {
                        self.flush_error(
                            "This PARAMETER index is too big for my present table size",
                        );
                    } else {
                        while self.np < self.c {
                            self.np += 1;
                            self.param[self.np] = 0;
                        }
                        let v = self.get_fix();
                        self.param[self.c] = v;
                        self.finish_the_property();
                    }
                }
            } else if self.cur_char == ch(b')') {
                self.skip_to_end_of_item();
            } else {
                self.junk_error();
            }
        }
        self.finish_inner_property_list();
    }

    /// §146 `read_lig_kern` with §94 `Read ligature/kern list` and §95
    /// `Read a ligature/kern command` (§97 label, §99 stop, §100 skip,
    /// §101 ligature, §102 kerning steps).
    /// Example: `(LIGTABLE (LABEL C f)(LIG C i O 14)(STOP))` -> one step.
    pub fn read_lig_kern(&mut self) {
        self.lk_step_ended = false;
        while self.level == 1 {
            while self.cur_char == ch(b' ') {
                self.get_next();
            }
            if self.cur_char == ch(b'(') {
                // §95 Read a ligature/kern command
                self.get_name();
                if self.cur_code == COMMENT_CODE {
                    self.skip_to_end_of_item();
                } else if self.cur_code < LABEL_CODE {
                    self.flush_error("This property name doesn't belong in a LIGTABLE list");
                } else {
                    match self.cur_code {
                        LABEL_CODE => self.read_a_label_step(),
                        STOP_CODE => self.read_a_stop_step(),
                        SKIP_CODE => self.read_a_skip_step(),
                        KRN_CODE => self.read_a_kerning_step(),
                        _ => self.read_a_ligature_step(), // lig_code+0,1,2,3,5,6,7,11
                    }
                    self.finish_the_property();
                }
            } else if self.cur_char == ch(b')') {
                self.skip_to_end_of_item();
            } else {
                self.junk_error();
            }
        }
        self.finish_inner_property_list();
    }

    /// §96 `check_tag(c)`: complains if `c` already has a tag.
    /// Example: a second `LABEL C f` -> `This character already appeared…`.
    pub fn check_tag(&mut self, c: i32) {
        match self.char_tag[c] {
            NO_TAG => {}
            LIG_TAG => self.err_print("This character already appeared in a LIGTABLE LABEL"),
            LIST_TAG => self.err_print("This character already has a NEXTLARGER spec"),
            EXT_TAG => self.err_print("This character already has a VARCHAR spec"),
            _ => {}
        }
    }

    /// §97 `Read a label step`.
    /// Example: `(LABEL C f)` at `nl=3` -> `char_remainder["f"]=3`.
    fn read_a_label_step(&mut self) {
        while self.cur_char == ch(b' ') {
            self.get_next();
        }
        if self.cur_char == ch(b'B') {
            let nl = self.nl;
            self.set_bchar_label(nl);
            self.skip_to_paren(); // LABEL BOUNDARYCHAR
        } else {
            self.backup();
            let c = self.get_byte();
            self.check_tag(c);
            self.char_tag[c] = LIG_TAG;
            self.char_remainder[c] = self.nl;
        }
        if self.min_nl <= self.nl {
            self.min_nl = self.nl + 1;
        }
        self.lk_step_ended = false;
    }

    /// §99 `Read a stop step`.
    /// Example: `(STOP)` after a `LIG` -> `lig_kern[nl-1].b0=stop_flag`.
    fn read_a_stop_step(&mut self) {
        if !self.lk_step_ended {
            self.err_print("STOP must follow LIG or KRN");
        } else {
            self.lig_kern[self.nl - 1].b0 = STOP_FLAG;
            self.lk_step_ended = false;
        }
    }

    /// §100 `Read a skip step`.
    /// Example: `(SKIP D 1)` -> `lig_kern[nl-1].b0=1`.
    fn read_a_skip_step(&mut self) {
        if !self.lk_step_ended {
            self.err_print("SKIP must follow LIG or KRN");
        } else {
            let c = self.get_byte();
            if c >= 128 {
                self.err_print("Maximum SKIP amount is 127");
            } else if self.nl + c >= MAX_LIG_STEPS {
                self.err_print("Sorry, LIGTABLE too long for me to handle");
            } else {
                self.lig_kern[self.nl - 1].b0 = c;
                if self.min_nl <= self.nl + c {
                    self.min_nl = self.nl + c + 1;
                }
            }
            self.lk_step_ended = false;
        }
    }

    /// §101 `Read a ligature step`.
    /// Example: `(/LIG C a C b)` -> step `0 "a" 2 "b"`.
    fn read_a_ligature_step(&mut self) {
        let nl = self.nl;
        self.lig_kern[nl].b0 = 0;
        self.lig_kern[nl].b2 = self.cur_code - LIG_CODE;
        let b1 = self.get_byte();
        self.lig_kern[nl].b1 = b1;
        let b3 = self.get_byte();
        self.lig_kern[nl].b3 = b3;
        if self.nl >= MAX_LIG_STEPS - 1 {
            self.err_print("Sorry, LIGTABLE too long for me to handle");
        } else {
            self.nl += 1;
        }
        self.lk_step_ended = true;
    }

    /// §102 `Read a kerning step`: the kern amount is shared with equal
    /// earlier kerns.
    /// Example: `(KRN C A R -0.5)` -> step `0 "A" 128 k` with `kern[k]`.
    fn read_a_kerning_step(&mut self) {
        let nl = self.nl;
        self.lig_kern[nl].b0 = 0;
        let b1 = self.get_byte();
        self.lig_kern[nl].b1 = b1;
        let v = self.get_fix();
        self.kern[self.nk] = v;
        // `krn_ptr` is the local of `read_lig_kern` (§146)
        let mut krn_ptr = 0;
        while self.kern[krn_ptr] != self.kern[self.nk] {
            krn_ptr += 1;
        }
        if krn_ptr == self.nk {
            if self.nk < MAX_KERNS {
                self.nk += 1;
            } else {
                self.err_print("Sorry, too many different kerns for me to handle");
                krn_ptr -= 1;
            }
        }
        self.lig_kern[nl].b2 = KERN_FLAG + (krn_ptr / 256);
        self.lig_kern[nl].b3 = krn_ptr % 256;
        if self.nl >= MAX_LIG_STEPS - 1 {
            self.err_print("Sorry, LIGTABLE too long for me to handle");
        } else {
            self.nl += 1;
        }
        self.lk_step_ended = true;
    }

    /// §146 `read_char_info` with §103 `Read character info list` and §104
    /// `Read a character property`.
    /// Example: `(CHARACTER C f (CHARWD D 6))` prints `'146`, stores width.
    pub fn read_char_info(&mut self) {
        let c = self.get_byte(); // read the character code that is being specified
        self.print_c_in_octal(c);
        while self.level == 1 {
            while self.cur_char == ch(b' ') {
                self.get_next();
            }
            if self.cur_char == ch(b'(') {
                // §104 Read a character property
                self.get_name();
                if self.cur_code == COMMENT_CODE {
                    self.skip_to_end_of_item();
                } else if self.cur_code < CHAR_WD_CODE || self.cur_code > VAR_CHAR_CODE {
                    self.flush_error("This property name doesn't belong in a CHARACTER list");
                } else {
                    match self.cur_code {
                        CHAR_WD_CODE => {
                            let d = self.get_fix();
                            self.char_wd[c] = self.sort_in(WIDTH, d);
                        }
                        CHAR_HT_CODE => {
                            let d = self.get_fix();
                            self.char_ht[c] = self.sort_in(HEIGHT, d);
                        }
                        CHAR_DP_CODE => {
                            let d = self.get_fix();
                            self.char_dp[c] = self.sort_in(DEPTH, d);
                        }
                        CHAR_IC_CODE => {
                            let d = self.get_fix();
                            self.char_ic[c] = self.sort_in(ITALIC, d);
                        }
                        NEXT_LARGER_CODE => {
                            self.check_tag(c);
                            self.char_tag[c] = LIST_TAG;
                            self.char_remainder[c] = self.get_byte();
                        }
                        VAR_CHAR_CODE => self.read_an_extensible_recipe(c),
                        _ => {}
                    }
                    self.finish_the_property();
                }
            } else if self.cur_char == ch(b')') {
                self.skip_to_end_of_item();
            } else {
                self.junk_error();
            }
        }
        if self.char_wd[c] == 0 {
            self.char_wd[c] = self.sort_in(WIDTH, 0); // legitimatize c
        }
        self.finish_inner_property_list();
    }

    /// §105 `Read an extensible recipe for c` with §106 `Read an
    /// extensible piece`.
    /// Example: `(VARCHAR (TOP O 70)(REP O 76))` -> `exten[ne]=0o70 0 0 0o76`.
    fn read_an_extensible_recipe(&mut self, c: i32) {
        if self.ne == 256 {
            self.err_print("At most 256 VARCHAR specs are allowed");
        } else {
            self.check_tag(c);
            self.char_tag[c] = EXT_TAG;
            self.char_remainder[c] = self.ne;
            self.exten[self.ne] = Default::default();
            while self.level == 2 {
                while self.cur_char == ch(b' ') {
                    self.get_next();
                }
                if self.cur_char == ch(b'(') {
                    // §106 Read an extensible piece
                    self.get_name();
                    if self.cur_code == COMMENT_CODE {
                        self.skip_to_end_of_item();
                    } else if self.cur_code < VAR_CHAR_CODE + 1 || self.cur_code > VAR_CHAR_CODE + 4
                    {
                        self.flush_error("This property name doesn't belong in a VARCHAR list");
                    } else {
                        let ne = self.ne;
                        match self.cur_code - (VAR_CHAR_CODE + 1) {
                            0 => self.exten[ne].b0 = self.get_byte(),
                            1 => self.exten[ne].b1 = self.get_byte(),
                            2 => self.exten[ne].b2 = self.get_byte(),
                            3 => self.exten[ne].b3 = self.get_byte(),
                            _ => {}
                        }
                        self.finish_the_property();
                    }
                } else if self.cur_char == ch(b')') {
                    self.skip_to_end_of_item();
                } else {
                    self.junk_error();
                }
            }
            self.ne += 1;
            self.finish_inner_property_list();
        }
    }

    /// §107 `print_octal(c)`: three octal digits after a `'`.
    /// Example: `print_octal(102)` -> `'146`.
    pub fn print_octal(&mut self, c: i32) {
        let s = format!(
            "'{}{}{}",
            int((c / 64) as i64, 1),
            int(((c / 8) % 8) as i64, 1),
            int((c % 8) as i64, 1)
        );
        self.print(&s);
    }

    /// §108 `Print c in octal notation`: the progress report, eight codes
    /// per line.
    /// Example: the ninth character starts a new line.
    fn print_c_in_octal(&mut self, c: i32) {
        if self.chars_on_line == 8 {
            self.print_ln(" ");
            self.chars_on_line = 1;
        } else {
            if self.chars_on_line > 0 {
                self.print(" ");
            }
            self.chars_on_line += 1;
        }
        self.print_octal(c); // progress report
    }
}
