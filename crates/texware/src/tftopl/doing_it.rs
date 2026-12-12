//! [5] Doing it, tftopl.web §44–§87: the error macros, the header, the
//! parameters, the `fix_word` checks, the ligature/kern program with its
//! label table and `activity`, the characters, and the extensible recipes.

use super::globals::Globals;
use super::intro::LIG_SIZE;
use super::tfm_format::*;
use super::unpacked::*;

/// §65 `unreachable`: a program step not known to be reachable.
pub const UNREACHABLE: i32 = 0;
/// §65 `pass_through`: a program step passed through on initialization.
pub const PASS_THROUGH: i32 = 1;
/// §65 `accessible`: a program step that can be relevant.
pub const ACCESSIBLE: i32 = 2;

impl Globals {
    /// §47 `bad(#)`: `Bad TFM file: #`, and the file is not `perfect`.
    /// Example: `bad("width[0] should be zero.")`.
    pub fn bad(&mut self, msg: &str) {
        self.perfect = false;
        if self.chars_on_line > 0 {
            self.print_ln(" ");
        }
        self.chars_on_line = 0;
        self.print_ln(&format!("Bad TFM file: {msg}"));
    }

    /// §47 `range_error(#)`: an index of character `c` is too large.
    /// Example: `Width index for character '101 is too large;`.
    pub fn range_error(&mut self, what: &str) {
        self.perfect = false;
        self.print_ln(" ");
        self.print(&format!("{what} index for character "));
        let c = self.c;
        self.print_octal(c);
        self.print_ln(" is too large;");
        self.print_ln("so I reset it to zero.");
    }

    /// §47 `bad_char(#)(x)`: a reference to nonexistent character `x`.
    /// Example: `Bad TFM file: Character list link to nonexistent character '202.`
    pub fn bad_char(&mut self, what: &str, x: i32) {
        self.perfect = false;
        if self.chars_on_line > 0 {
            self.print_ln(" ");
        }
        self.chars_on_line = 0;
        self.print(&format!("Bad TFM file: {what} nonexistent character "));
        self.print_octal(x);
        self.print_ln(".");
    }

    /// §47 `correct_bad_char(#)(k)`: like `bad_char` for `tfm[k]`, which is
    /// then replaced by `bc`.
    /// Example: a kern step for a missing character now names `bc`.
    pub fn correct_bad_char(&mut self, what: &str, k: i32) {
        self.perfect = false;
        if self.chars_on_line > 0 {
            self.print_ln(" ");
        }
        self.chars_on_line = 0;
        self.print(&format!("Bad TFM file: {what} nonexistent character "));
        let x = self.tfm[k];
        self.print_octal(x);
        self.print_ln(".");
        self.tfm[k] = self.bc;
    }

    /// §48 `Do the header` (§49–§57).
    /// Example: trip.tfm -> `(FAMILY UNSPECIFIED)`, `(FACE F MRR)`, ….
    pub fn do_the_header(&mut self) {
        self.font_type = VANILLA;
        if self.lh >= 12 {
            self.set_the_true_font_type();
            if self.lh >= 17 {
                // §55 Output the family name
                self.left();
                self.out("FAMILY");
                self.check_bcpl(FAMILY, 20);
                self.out_bcpl(FAMILY);
                self.right();
                if self.lh >= 18 {
                    // §56 Output the rest of the header
                    self.left();
                    self.out("FACE");
                    self.out_face(RANDOM_WORD + 3);
                    self.right();
                    for i in 18..=self.lh - 1 {
                        self.i = i;
                        self.left();
                        self.out(&format!("HEADER D {i}"));
                        self.out_octal(CHECK_SUM + 4 * i, 4);
                        self.right();
                    }
                }
            }
            // §54 Output the character coding scheme
            self.left();
            self.out("CODINGSCHEME");
            self.out_bcpl(SCHEME);
            self.right();
        }
        // §51 Output the design size
        self.left();
        self.out("DESIGNSIZE");
        if self.tfm[DESIGN_SIZE] > 127 {
            self.bad_design("negative");
        } else if self.tfm[DESIGN_SIZE] == 0 && self.tfm[DESIGN_SIZE + 1] < 16 {
            self.bad_design("too small");
        } else {
            self.out_fix(DESIGN_SIZE);
        }
        self.right();
        self.out("(COMMENT DESIGNSIZE IS IN POINTS)");
        self.out_ln();
        self.out("(COMMENT OTHER SIZES ARE MULTIPLES OF DESIGNSIZE)");
        self.out_ln();
        // §49 Output the check sum
        self.left();
        self.out("CHECKSUM");
        self.out_octal(CHECK_SUM, 4);
        self.right();
        // §57 Output the seven_bit_safe_flag
        if self.lh > 17 && self.tfm[RANDOM_WORD] > 127 {
            self.left();
            self.out("SEVENBITSAFEFLAG TRUE");
            self.right();
        }
    }

    /// §50 `bad_design(#)`: an incorrect design size becomes 10 points.
    /// Example: `Bad TFM file: Design size negative!`.
    fn bad_design(&mut self, what: &str) {
        self.bad(&format!("Design size {what}!"));
        self.print_ln("I've set it to 10 points.");
        self.out(" D 10");
    }

    /// §52 `check_BCPL(k,l)`: makes the BCPL string at `tfm[k]` shorter
    /// than `l`, free of parentheses and nonstandard codes, upper case.
    /// Example: `(abc` -> `/ABC` with one message.
    pub fn check_bcpl(&mut self, k: i32, l: i32) {
        if self.tfm[k] >= l {
            self.bad("String is too long; I've shortened it drastically.");
            self.tfm[k] = 1;
        }
        for j in k + 1..=k + self.tfm[k] {
            let c = self.tfm[j]; // character being checked
            if c == b'(' as i32 || c == b')' as i32 {
                self.bad("Parenthesis in string has been changed to slash.");
                self.tfm[j] = b'/' as i32;
            } else if c < b' ' as i32 || c > b'~' as i32 {
                self.bad("Nonstandard ASCII code has been blotted out.");
                self.tfm[j] = b'?' as i32;
            } else if c >= b'a' as i32 && c <= b'z' as i32 {
                self.tfm[j] = c + b'A' as i32 - b'a' as i32; // upper-casify letters
            }
        }
    }

    /// §53 `Set the true font_type` from the coding scheme.
    /// Example: `TEX MATH SYMBOLS` -> `mathsy`.
    fn set_the_true_font_type(&mut self) {
        self.check_bcpl(SCHEME, 40);
        let s = |g: &Self, k: i32, ch: u8| g.tfm[SCHEME + k] == ch as i32;
        if self.tfm[SCHEME] >= 11
            && s(self, 1, b'T')
            && s(self, 2, b'E')
            && s(self, 3, b'X')
            && s(self, 4, b' ')
            && s(self, 5, b'M')
            && s(self, 6, b'A')
            && s(self, 7, b'T')
            && s(self, 8, b'H')
            && s(self, 9, b' ')
        {
            if s(self, 10, b'S') && s(self, 11, b'Y') {
                self.font_type = MATHSY;
            } else if s(self, 10, b'E') && s(self, 11, b'X') {
                self.font_type = MATHEX;
            }
        }
    }

    /// §58 `Do the parameters` (§59–§61).
    /// Example: trip.tfm -> `(FONTDIMEN (SLANT R -2.0) …)`.
    pub fn do_the_parameters(&mut self) {
        if self.np > 0 {
            self.left();
            self.out("FONTDIMEN");
            self.out_ln();
            for i in 1..=self.np {
                self.i = i;
                // §60 Check and output the i-th parameter
                self.left();
                if i == 1 {
                    self.out("SLANT"); // this parameter is not checked
                } else {
                    let a = self.param(i);
                    self.check_fix(a, "Parameter");
                    self.output_the_name_of_parameter(i);
                }
                let a = self.param(i);
                self.out_fix(a);
                self.right();
            }
            self.right();
        }
        // §59 Check to see if np is complete for this font type
        let np = self.np;
        if self.font_type == MATHSY && np != 22 {
            self.print_ln(&format!(
                "Unusual number of fontdimen parameters for a math symbols font ({np} not 22)."
            ));
        } else if self.font_type == MATHEX && np != 13 {
            self.print_ln(&format!(
                "Unusual number of fontdimen parameters for an extension font ({np} not 13)."
            ));
        }
    }

    /// §60 `check_fix(#)(msg)`: a `fix_word` of magnitude 16 or more is
    /// set to zero, with a message naming it by `i`.
    /// Example: `Bad TFM file: Width 3 is too big;`.
    fn check_fix(&mut self, a: i32, what: &str) {
        if self.tfm[a] > 0 && self.tfm[a] < 255 {
            self.tfm[a] = 0;
            self.tfm[a + 1] = 0;
            self.tfm[a + 2] = 0;
            self.tfm[a + 3] = 0;
            let i = self.i;
            self.bad(&format!("{what} {i} is too big;"));
            self.print_ln("I have set it to zero.");
        }
    }

    /// §61 `Output the name of parameter i`.
    /// Example: 6 -> `QUAD`; 9 in a vanilla font -> `PARAMETER D 9`.
    fn output_the_name_of_parameter(&mut self, i: i32) {
        if i <= 7 {
            match i {
                2 => self.out("SPACE"),
                3 => self.out("STRETCH"),
                4 => self.out("SHRINK"),
                5 => self.out("XHEIGHT"),
                6 => self.out("QUAD"),
                7 => self.out("EXTRASPACE"),
                _ => {}
            }
        } else if i <= 22 && self.font_type == MATHSY {
            let name = match i {
                8 => "NUM1",
                9 => "NUM2",
                10 => "NUM3",
                11 => "DENOM1",
                12 => "DENOM2",
                13 => "SUP1",
                14 => "SUP2",
                15 => "SUP3",
                16 => "SUB1",
                17 => "SUB2",
                18 => "SUPDROP",
                19 => "SUBDROP",
                20 => "DELIM1",
                21 => "DELIM2",
                _ => "AXISHEIGHT",
            };
            self.out(name);
        } else if i <= 13 && self.font_type == MATHEX {
            if i == 8 {
                self.out("DEFAULTRULETHICKNESS");
            } else {
                self.out(&format!("BIGOPSPACING{}", i - 8));
            }
        } else {
            self.out(&format!("PARAMETER D {i}"));
        }
    }

    /// §62 `nonzero_fix(#)`.
    /// Example: `00 00 00 01` -> `true`.
    fn nonzero_fix(&self, a: i32) -> bool {
        self.tfm[a] > 0 || self.tfm[a + 1] > 0 || self.tfm[a + 2] > 0 || self.tfm[a + 3] > 0
    }

    /// §62 `Check the fix_word entries`.
    /// Example: a nonzero `width[0]` -> `width[0] should be zero.`
    pub fn check_the_fix_word_entries(&mut self) {
        if self.nonzero_fix(4 * self.width_base) {
            self.bad("width[0] should be zero.");
        }
        if self.nonzero_fix(4 * self.height_base) {
            self.bad("height[0] should be zero.");
        }
        if self.nonzero_fix(4 * self.depth_base) {
            self.bad("depth[0] should be zero.");
        }
        if self.nonzero_fix(4 * self.italic_base) {
            self.bad("italic[0] should be zero.");
        }
        for i in 0..=self.nw - 1 {
            self.i = i;
            self.check_fix(4 * (self.width_base + i), "Width");
        }
        for i in 0..=self.nh - 1 {
            self.i = i;
            self.check_fix(4 * (self.height_base + i), "Height");
        }
        for i in 0..=self.nd - 1 {
            self.i = i;
            self.check_fix(4 * (self.depth_base + i), "Depth");
        }
        for i in 0..=self.ni - 1 {
            self.i = i;
            self.check_fix(4 * (self.italic_base + i), "Italic correction");
        }
        if self.nk > 0 {
            for i in 0..=self.nk - 1 {
                self.i = i;
                let a = self.kern(i);
                self.check_fix(a, "Kern");
            }
        }
    }

    /// §66 `Do the ligatures and kerns`; `false` if §90 went to
    /// `final_end` (a ligature loop, or no room in the hash table).
    /// Example: trip.tfm -> `(BOUNDARYCHAR C Z)` and the `LIGTABLE`.
    pub fn do_the_ligatures_and_kerns(&mut self) -> bool {
        if self.nl > 0 {
            for ai in 0..=self.nl - 1 {
                self.activity[ai] = UNREACHABLE;
            }
            self.check_for_a_boundary_char();
        }
        self.build_the_label_table();
        if self.nl > 0 {
            self.left();
            self.out("LIGTABLE");
            self.out_ln();
            self.compute_the_activity_array();
            self.output_and_correct_the_lig_kern_program();
            self.right();
            if !self.check_for_ligature_cycles() {
                return false;
            }
        }
        true
    }

    /// §67 `Build the label table` (with §68 `Insert (c,r) into
    /// label_table`).
    /// Example: labels sorted by starting step, sentinel `lig_size` at the end.
    fn build_the_label_table(&mut self) {
        for c in self.bc..=self.ec {
            self.c = c;
            if self.tag(c) == LIG_TAG {
                self.r = self.remainder(c);
                if self.r < self.nl {
                    let s = self.lig_step(self.r);
                    if self.tfm[s] > STOP_FLAG {
                        self.r = 256 * self.tfm[s + 2] + self.tfm[s + 3];
                        if self.r < self.nl {
                            let rc = self.remainder(c);
                            if self.activity[rc] == UNREACHABLE {
                                self.activity[rc] = PASS_THROUGH;
                            }
                        }
                    }
                }
                if self.r >= self.nl {
                    self.perfect = false;
                    self.print_ln(" ");
                    self.print("Ligature/kern starting index for character ");
                    self.print_octal(c);
                    self.print_ln(" is too large;");
                    self.print_ln("so I removed it.");
                    self.reset_tag(c);
                } else {
                    // §68 Insert (c,r) into label_table
                    let r = self.r;
                    self.sort_ptr = self.label_ptr; // there's a hole at position sort_ptr+1
                    while self.label_table[self.sort_ptr].rr > r {
                        self.label_table[self.sort_ptr + 1] = self.label_table[self.sort_ptr];
                        self.sort_ptr -= 1; // move the hole
                    }
                    self.label_table[self.sort_ptr + 1].cc = c;
                    self.label_table[self.sort_ptr + 1].rr = r; // fill the hole
                    self.label_ptr += 1;
                    self.activity[r] = ACCESSIBLE;
                }
            }
        }
        self.label_table[self.label_ptr + 1].rr = LIG_SIZE; // "infinite" sentinel
    }

    /// §69 `Check for a boundary char`.
    /// Example: first step `255 Z 0 0` -> `(BOUNDARYCHAR C Z)`.
    fn check_for_a_boundary_char(&mut self) {
        let s0 = self.lig_step(0);
        if self.tfm[s0] == 255 {
            self.left();
            self.out("BOUNDARYCHAR");
            self.boundary_char = self.tfm[s0 + 1];
            let b = self.boundary_char;
            self.out_char(b);
            self.right();
            self.activity[0] = PASS_THROUGH;
        }
        let sl = self.lig_step(self.nl - 1);
        if self.tfm[sl] == 255 {
            self.r = 256 * self.tfm[sl + 2] + self.tfm[sl + 3];
            if self.r >= self.nl {
                self.perfect = false;
                self.print_ln(" ");
                self.print("Ligature/kern starting index for boundarychar is too large;");
                self.print_ln("so I removed it.");
            } else {
                let r = self.r;
                self.label_ptr = 1;
                self.label_table[1].cc = 256;
                self.label_table[1].rr = r;
                self.bchar_label = r;
                self.activity[r] = ACCESSIBLE;
            }
            self.activity[self.nl - 1] = PASS_THROUGH;
        }
    }

    /// §70 `Compute the activity array`: steps reachable by skips.
    /// Example: a `SKIP` past the end -> `… skips too far;` and a stop.
    fn compute_the_activity_array(&mut self) {
        for ai in 0..=self.nl - 1 {
            self.ai = ai;
            if self.activity[ai] == ACCESSIBLE {
                let s = self.lig_step(ai);
                self.r = self.tfm[s];
                if self.r < STOP_FLAG {
                    self.r = self.r + ai + 1;
                    if self.r >= self.nl {
                        self.bad(&format!("Ligature/kern step {ai} skips too far;"));
                        self.print_ln("I made it stop.");
                        self.tfm[s] = STOP_FLAG;
                    } else {
                        let r = self.r;
                        self.activity[r] = ACCESSIBLE;
                    }
                }
            }
        }
    }

    /// §71 `Output and correct the ligature/kern program` (§72, §73, §74).
    /// Example: `(LABEL C t)(KRN O 0 R -1.0)…(STOP)`.
    fn output_and_correct_the_lig_kern_program(&mut self) {
        self.sort_ptr = 1; // point to the next label that will be needed
        for acti in 0..=self.nl - 1 {
            self.acti = acti;
            if self.activity[acti] != PASS_THROUGH {
                self.i = acti;
                // §73 Take care of commenting out unreachable steps
                if self.activity[self.i] == UNREACHABLE {
                    if self.level == 1 {
                        self.left();
                        self.out("COMMENT THIS PART OF THE PROGRAM IS NEVER USED!");
                        self.out_ln();
                    }
                } else if self.level == 2 {
                    self.right();
                }
                // §72 Output any labels for step i
                while self.i == self.label_table[self.sort_ptr].rr {
                    self.left();
                    self.out("LABEL");
                    let cc = self.label_table[self.sort_ptr].cc;
                    if cc == 256 {
                        self.out(" BOUNDARYCHAR");
                    } else {
                        self.out_char(cc);
                    }
                    self.right();
                    self.sort_ptr += 1;
                }
                self.output_step_i();
            }
        }
        if self.level == 2 {
            self.right(); // the final step was unreachable
        }
    }

    /// §74 `Output step i of the ligature/kern program` (§75–§77).
    /// Example: step `0 "i" 0 "\014"` -> `(LIG C i O 14)`.
    fn output_step_i(&mut self) {
        self.k = self.lig_step(self.i);
        let k = self.k;
        if self.tfm[k] > STOP_FLAG {
            if 256 * self.tfm[k + 2] + self.tfm[k + 3] >= self.nl {
                self.bad("Ligature unconditional stop command address is too big.");
            }
        } else if self.tfm[k + 2] >= KERN_FLAG {
            // §76 Output a kern step
            if self.nonexistent(self.tfm[k + 1]) && self.tfm[k + 1] != self.boundary_char {
                self.correct_bad_char("Kern step for", k + 1);
            }
            self.left();
            self.out("KRN");
            let x = self.tfm[k + 1];
            self.out_char(x);
            self.r = 256 * (self.tfm[k + 2] - KERN_FLAG) + self.tfm[k + 3];
            if self.r >= self.nk {
                self.bad("Kern index too large.");
                self.out(" R 0.0");
            } else {
                let a = self.kern(self.r);
                self.out_fix(a);
            }
            self.right();
        } else {
            // §77 Output a ligature step
            if self.nonexistent(self.tfm[k + 1]) && self.tfm[k + 1] != self.boundary_char {
                self.correct_bad_char("Ligature step for", k + 1);
            }
            if self.nonexistent(self.tfm[k + 3]) {
                self.correct_bad_char("Ligature step produces the", k + 3);
            }
            self.left();
            self.r = self.tfm[k + 2];
            if self.r == 4 || (self.r > 7 && self.r != 11) {
                self.print_ln("Ligature step with nonstandard code changed to LIG");
                self.r = 0;
                self.tfm[k + 2] = 0;
            }
            if self.r % 4 > 1 {
                self.out("/");
            }
            self.out("LIG");
            if self.r % 2 == 1 {
                self.out("/");
            }
            while self.r > 3 {
                self.out(">");
                self.r -= 4;
            }
            let (x, y) = (self.tfm[k + 1], self.tfm[k + 3]);
            self.out_char(x);
            self.out_char(y);
            self.right();
        }
        if self.tfm[k] > 0 && self.level == 1 {
            // §75 Output either SKIP or STOP
            if self.tfm[k] >= STOP_FLAG {
                self.out("(STOP)");
            } else {
                self.count = 0;
                for ai in self.i + 1..=self.i + self.tfm[k] {
                    self.ai = ai;
                    if self.activity[ai] == ACCESSIBLE {
                        self.count += 1;
                    }
                }
                let n = self.count;
                self.out(&format!("(SKIP D {n})")); // possibly count=0, so who cares
            }
            self.out_ln();
        }
    }

    /// §78 `Do the characters` (§79–§86), with the octal progress report.
    /// Example: `(CHARACTER C A (CHARWD R 0.2) …)`.
    pub fn do_the_characters(&mut self) {
        self.sort_ptr = 0; // this will suppress `STOP' lines in ligature comments
        for c in self.bc..=self.ec {
            self.c = c;
            if self.width_index(c) > 0 {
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
                self.left();
                self.out("CHARACTER");
                self.out_char(c);
                self.out_ln();
                // §79 Output the character's width
                self.left();
                self.out("CHARWD");
                if self.width_index(c) >= self.nw {
                    self.range_error("Width");
                } else {
                    let a = self.width(c);
                    self.out_fix(a);
                }
                self.right();
                if self.height_index(c) > 0 {
                    // §80 Output the character's height
                    if self.height_index(c) >= self.nh {
                        self.range_error("Height");
                    } else {
                        self.left();
                        self.out("CHARHT");
                        let a = self.height(c);
                        self.out_fix(a);
                        self.right();
                    }
                }
                if self.depth_index(c) > 0 {
                    // §81 Output the character's depth
                    if self.depth_index(c) >= self.nd {
                        self.range_error("Depth");
                    } else {
                        self.left();
                        self.out("CHARDP");
                        let a = self.depth(c);
                        self.out_fix(a);
                        self.right();
                    }
                }
                if self.italic_index(c) > 0 {
                    // §82 Output the italic correction
                    if self.italic_index(c) >= self.ni {
                        self.range_error("Italic correction");
                    } else {
                        self.left();
                        self.out("CHARIC");
                        let a = self.italic(c);
                        self.out_fix(a);
                        self.right();
                    }
                }
                match self.tag(c) {
                    NO_TAG => {}
                    LIG_TAG => self.output_the_lig_kern_program_as_a_comment(c),
                    LIST_TAG => self.output_the_character_link(c),
                    _ => self.output_an_extensible_character_recipe(c),
                }
                self.right();
            }
        }
    }

    /// §83 `Output the applicable part of the ligature/kern program as a
    /// comment`.
    /// Example: `(COMMENT (KRN O 0 R -1.0) …)` under `CHARACTER C t`.
    fn output_the_lig_kern_program_as_a_comment(&mut self, c: i32) {
        self.left();
        self.out("COMMENT");
        self.out_ln();
        self.i = self.remainder(c);
        self.r = self.lig_step(self.i);
        let r = self.r;
        if self.tfm[r] > STOP_FLAG {
            self.i = 256 * self.tfm[r + 2] + self.tfm[r + 3];
        }
        loop {
            self.output_step_i();
            let k = self.k;
            if self.tfm[k] >= STOP_FLAG {
                self.i = self.nl;
            } else {
                self.i = self.i + 1 + self.tfm[k];
            }
            if self.i >= self.nl {
                break;
            }
        }
        self.right();
    }

    /// §84 `Output the character link unless there is a problem`.
    /// Example: `(NEXTLARGER C B)`; a cycle is broken at its largest code.
    fn output_the_character_link(&mut self, c: i32) {
        self.r = self.remainder(c);
        if self.nonexistent(self.r) {
            let r = self.r;
            self.bad_char("Character list link to", r);
            self.reset_tag(c);
        } else {
            while self.r < c && self.tag(self.r) == LIST_TAG {
                self.r = self.remainder(self.r);
            }
            if self.r == c {
                self.bad("Cycle in a character list!");
                self.print("Character ");
                self.print_octal(c);
                self.print_ln(" now ends the list.");
                self.reset_tag(c);
            } else {
                self.left();
                self.out("NEXTLARGER");
                let x = self.remainder(c);
                self.out_char(x);
                self.right();
            }
        }
    }

    /// §85 `Output an extensible character recipe` (§86 the pieces).
    /// Example: `(VARCHAR (TOP O 70) (REP O 76))`.
    fn output_an_extensible_character_recipe(&mut self, c: i32) {
        if self.remainder(c) >= self.ne {
            self.range_error("Extensible");
            self.reset_tag(c);
        } else {
            self.left();
            self.out("VARCHAR");
            self.out_ln();
            // §86 Output the extensible pieces that exist
            for k in 0..=3 {
                self.k = k;
                let a = self.exten(c) + k;
                if k == 3 || self.tfm[a] > 0 {
                    self.left();
                    match k {
                        0 => self.out("TOP"),
                        1 => self.out("MID"),
                        2 => self.out("BOT"),
                        _ => self.out("REP"),
                    }
                    if self.nonexistent(self.tfm[a]) {
                        self.out_char(c);
                    } else {
                        let x = self.tfm[a];
                        self.out_char(x);
                    }
                    self.right();
                }
            }
            self.right();
        }
    }

    /// §87 `Check the extensible recipes`, used or not.
    /// Example: a recipe naming a missing character -> message, piece 0.
    pub fn check_the_extensible_recipes(&mut self) {
        if self.ne > 0 {
            for c in 0..=self.ne - 1 {
                self.c = c;
                for d in 0..=3 {
                    self.d = d;
                    self.k = 4 * (self.exten_base + c) + d;
                    let k = self.k;
                    if (self.tfm[k] > 0 || d == 3) && self.nonexistent(self.tfm[k]) {
                        let x = self.tfm[k];
                        self.bad_char("Extensible recipe involves the", x);
                        if d < 3 {
                            self.tfm[k] = 0;
                        }
                    }
                }
            }
        }
    }
}
