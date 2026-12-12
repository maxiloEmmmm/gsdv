//! [10] The output phase, pltotf.web §127–§145: subfile sizes, header,
//! `char_info`, dimensions, the lig/kern program with its `lk_offset`
//! redirection, extensible recipes and parameters.

use super::globals::Globals;
use super::names::{DEPTH, HEIGHT, ITALIC, WIDTH};
use super::numeric::UNITY;
use super::store::*;
use crate::pascal_io::{real, round};

/// §138 One entry of `label_table`: a sorted label value and its character.
/// Example: `LabelEntry { rr: 0, cc: 102 }` for `(LABEL C f)` at step 0.
#[derive(Clone, Copy, Debug, Default)]
pub struct LabelEntry {
    /// `rr`: sorted label value (`-1` is the sentinel).
    pub rr: i32,
    /// `cc`: associated character.
    pub cc: i32,
}

impl Globals {
    /// §127 `out(#)`: `write(tfm_file,#)`, one byte of the TFM file. A packed
    /// file of `0..255` keeps the low eight bits, as the C implementations do.
    /// Example: `out(255)` appends byte `0xFF`.
    pub fn out(&mut self, b: i32) {
        self.tfm_file.push(b as u8);
    }

    /// §131 `out_size(#)`: a sixteen-bit value, high byte first.
    /// Example: `out_size(258)` -> bytes `1 2`.
    pub fn out_size(&mut self, x: i32) {
        self.out(x / 256);
        self.out(x % 256);
    }

    /// §128 `Do the output`: writes the whole TFM file.
    /// Example: trip.pl -> the bytes of trip.tfm.
    pub fn do_the_output(&mut self) {
        self.compute_the_twelve_subfile_sizes();
        self.output_the_twelve_subfile_sizes();
        self.output_the_header_block();
        self.output_the_character_info();
        self.output_the_dimensions_themselves();
        self.output_the_lig_kern_program();
        self.output_the_extensible_character_recipes();
        self.output_the_parameters();
    }

    /// §130 `Compute the twelve subfile sizes` (`bc`, `ec`, `lh`, `lf`, and
    /// §139 `lk_offset`).
    /// Example: characters `'101..'132` only -> `bc=65`, `ec=90`.
    fn compute_the_twelve_subfile_sizes(&mut self) {
        self.lh = self.header_ptr / 4;
        self.not_found = true;
        self.bc = 0;
        while self.not_found {
            if self.char_wd[self.bc] > 0 || self.bc == 255 {
                self.not_found = false;
            } else {
                self.bc += 1;
            }
        }
        self.not_found = true;
        self.ec = 255;
        while self.not_found {
            if self.char_wd[self.ec] > 0 || self.ec == 0 {
                self.not_found = false;
            } else {
                self.ec -= 1;
            }
        }
        if self.bc > self.ec {
            self.bc = 1;
        }
        self.memory[WIDTH] += 1;
        self.memory[HEIGHT] += 1;
        self.memory[DEPTH] += 1;
        self.memory[ITALIC] += 1;
        self.compute_the_lig_kern_program_offset();
        self.lf = 6
            + self.lh
            + (self.ec - self.bc + 1)
            + self.memory[WIDTH]
            + self.memory[HEIGHT]
            + self.memory[DEPTH]
            + self.memory[ITALIC]
            + self.nl
            + self.lk_offset
            + self.nk
            + self.ne
            + self.np;
    }

    /// §131 `Output the twelve subfile sizes`.
    /// Example: the first two bytes are `lf`.
    fn output_the_twelve_subfile_sizes(&mut self) {
        self.out_size(self.lf);
        self.out_size(self.lh);
        self.out_size(self.bc);
        self.out_size(self.ec);
        self.out_size(self.memory[WIDTH]);
        self.out_size(self.memory[HEIGHT]);
        self.out_size(self.memory[DEPTH]);
        self.out_size(self.memory[ITALIC]);
        self.out_size(self.nl + self.lk_offset);
        self.out_size(self.nk);
        self.out_size(self.ne);
        self.out_size(self.np);
    }

    /// §133 `Output the header block` (with §134 `Compute the check sum`).
    /// Example: design size 10pt -> header bytes 4..7 are `00 A0 00 00`.
    fn output_the_header_block(&mut self) {
        if !self.check_sum_specified {
            self.compute_the_check_sum();
        }
        // this works since design_size>0
        self.header_bytes[DESIGN_SIZE_LOC] = self.design_size / 0o100000000;
        self.header_bytes[DESIGN_SIZE_LOC + 1] = (self.design_size / 0o200000) % 256;
        self.header_bytes[DESIGN_SIZE_LOC + 2] = (self.design_size / 256) % 256;
        self.header_bytes[DESIGN_SIZE_LOC + 3] = self.design_size % 256;
        if !self.seven_unsafe {
            self.header_bytes[SEVEN_FLAG_LOC] = 128;
        }
        for j in 0..=self.header_ptr - 1 {
            self.j = j;
            self.out(self.header_bytes[j]);
        }
    }

    /// §134 `Compute the check sum` the way METAFONT does.
    /// Example: no characters -> `bc ec bc ec` (here `1 0 1 0`).
    fn compute_the_check_sum(&mut self) {
        self.cur_bytes.b0 = self.bc;
        self.cur_bytes.b1 = self.ec;
        self.cur_bytes.b2 = self.bc;
        self.cur_bytes.b3 = self.ec;
        for c in self.bc..=self.ec {
            self.c = c;
            if self.char_wd[c] > 0 {
                self.temp_width = self.memory[self.char_wd[c]];
                if self.design_units != UNITY {
                    self.temp_width =
                        round((self.temp_width as f64 / self.design_units as f64) * 1048576.0);
                }
                // this should be positive
                self.temp_width = self.temp_width.wrapping_add((c + 4) * 0o20000000);
                let cb = &mut self.cur_bytes;
                cb.b0 = (cb.b0 + cb.b0).wrapping_add(self.temp_width) % 255;
                cb.b1 = (cb.b1 + cb.b1).wrapping_add(self.temp_width) % 253;
                cb.b2 = (cb.b2 + cb.b2).wrapping_add(self.temp_width) % 251;
                cb.b3 = (cb.b3 + cb.b3).wrapping_add(self.temp_width) % 247;
            }
        }
        self.header_bytes[CHECK_SUM_LOC] = self.cur_bytes.b0;
        self.header_bytes[CHECK_SUM_LOC + 1] = self.cur_bytes.b1;
        self.header_bytes[CHECK_SUM_LOC + 2] = self.cur_bytes.b2;
        self.header_bytes[CHECK_SUM_LOC + 3] = self.cur_bytes.b3;
    }

    /// §135 `Output the character info`: the packed `char_info` words.
    /// Example: a character with width index 3, no height -> `3 0 0 0`.
    fn output_the_character_info(&mut self) {
        self.index[0] = 0;
        for c in self.bc..=self.ec {
            self.c = c;
            self.out(self.index[self.char_wd[c]]);
            self.out(self.index[self.char_ht[c]] * 16 + self.index[self.char_dp[c]]);
            self.out(self.index[self.char_ic[c]] * 4 + self.char_tag[c]);
            self.out(self.char_remainder[c]);
        }
    }

    /// §136 `out_scaled(x)`: a `fix_word` divided by `design_units`,
    /// complaining if its magnitude reaches 16 design sizes.
    /// Example: `out_scaled(-unity)` -> bytes `FF F0 00 00`.
    pub fn out_scaled(&mut self, mut x: i32) {
        if (x as f64 / self.design_units as f64).abs() >= 16.0 {
            let r = real(x as f64 / 0o4000000 as f64, 1, 3);
            self.print_ln(&format!("The relative dimension {r} is too large."));
            self.print("  (Must be less than 16*designsize");
            if self.design_units != UNITY {
                let u = real(self.design_units as f64 / 0o200000 as f64, 1, 3);
                self.print(&format!(" ={u} designunits"));
            }
            self.print_ln(")");
            x = 0;
        }
        if self.design_units != UNITY {
            x = round((x as f64 / self.design_units as f64) * 1048576.0);
        }
        if x < 0 {
            self.out(255);
            x += 0o100000000;
            if x <= 0 {
                x = 1;
            }
        } else {
            self.out(0);
            if x >= 0o100000000 {
                x = 0o77777777;
            }
        }
        let n = x / 0o200000; // the first byte after the sign
        let m = x % 0o200000; // the two least significant bytes
        self.out(n);
        self.out(m / 256);
        self.out(m % 256);
    }

    /// §137 `Output the dimensions themselves`: the four lists, each led
    /// by a zero word.
    /// Example: one width 0.5 -> `0 0 0 0` then `00 08 00 00`.
    fn output_the_dimensions_themselves(&mut self) {
        for q in WIDTH..=ITALIC {
            self.q = q;
            self.out(0);
            self.out(0);
            self.out(0);
            self.out(0); // output the zero word
            self.p = self.link[q]; // head of list
            while self.p > 0 {
                self.out_scaled(self.memory[self.p]);
                self.p = self.link[self.p];
            }
        }
    }

    /// §139 `Compute the ligature/kern program offset` (with §140 and
    /// §141); stores the boundary label in the last step.
    /// Example: all labels below 256 and no `bchar` -> `lk_offset=0`.
    fn compute_the_lig_kern_program_offset(&mut self) {
        self.insert_all_labels_into_label_table();
        if self.bchar < 256 {
            self.extra_loc_needed = true;
            self.lk_offset = 1;
        } else {
            self.extra_loc_needed = false;
            self.lk_offset = 0;
        }
        self.find_the_minimum_lk_offset();
        if self.bchar_label() < 0o77777 {
            let nl = self.nl;
            self.lig_kern[nl - 1].b2 = (self.bchar_label() + self.lk_offset) / 256;
            self.lig_kern[nl - 1].b3 = (self.bchar_label() + self.lk_offset) % 256;
        }
    }

    /// §140 `Insert all labels into label_table`, sorted by `rr`.
    /// Example: labels 5 (`a`) and 2 (`b`) -> table `-1, 2:b, 5:a`.
    fn insert_all_labels_into_label_table(&mut self) {
        self.label_ptr = 0;
        self.label_table[0].rr = -1; // sentinel
        for c in self.bc..=self.ec {
            self.c = c;
            if self.char_tag[c] == LIG_TAG {
                self.sort_ptr = self.label_ptr; // there's a hole at position sort_ptr+1
                while self.label_table[self.sort_ptr].rr > self.char_remainder[c] {
                    self.label_table[self.sort_ptr + 1] = self.label_table[self.sort_ptr];
                    self.sort_ptr -= 1; // move the hole
                }
                self.label_table[self.sort_ptr + 1].cc = c;
                self.label_table[self.sort_ptr + 1].rr = self.char_remainder[c];
                self.label_ptr += 1;
            }
        }
    }

    /// §141 `Find the minimum lk_offset and adjust all remainders`.
    /// Example: a label at step 300 -> `lk_offset=1`, redirected.
    fn find_the_minimum_lk_offset(&mut self) {
        self.sort_ptr = self.label_ptr; // the largest unallocated label
        if self.label_table[self.sort_ptr].rr + self.lk_offset > 255 {
            self.lk_offset = 0;
            self.extra_loc_needed = false; // location 0 can do double duty
            loop {
                let cc = self.label_table[self.sort_ptr].cc;
                self.char_remainder[cc] = self.lk_offset;
                while self.label_table[self.sort_ptr - 1].rr == self.label_table[self.sort_ptr].rr {
                    self.sort_ptr -= 1;
                    let cc = self.label_table[self.sort_ptr].cc;
                    self.char_remainder[cc] = self.lk_offset;
                }
                self.lk_offset += 1;
                self.sort_ptr -= 1;
                // N.B.: lk_offset=256 satisfies this when sort_ptr=0
                if self.lk_offset + self.label_table[self.sort_ptr].rr < 256 {
                    break;
                }
            }
        }
        if self.lk_offset > 0 {
            while self.sort_ptr > 0 {
                let cc = self.label_table[self.sort_ptr].cc;
                self.char_remainder[cc] += self.lk_offset;
                self.sort_ptr -= 1;
            }
        }
    }

    /// §142 `Output the ligature/kern program`: redirection words, the
    /// steps, then the kerns.
    /// Example: `bchar` with `lk_offset=1` -> first word `255 bchar 0 0`.
    fn output_the_lig_kern_program(&mut self) {
        if self.extra_loc_needed {
            // lk_offset=1
            self.out(255);
            self.out(self.bchar);
            self.out(0);
            self.out(0);
        } else {
            for sort_ptr in 1..=self.lk_offset {
                // output the redirection specs
                self.sort_ptr = sort_ptr;
                self.t = self.label_table[self.label_ptr].rr;
                if self.bchar < 256 {
                    self.out(255);
                    self.out(self.bchar);
                } else {
                    self.out(254);
                    self.out(0);
                }
                self.out_size(self.t + self.lk_offset);
                loop {
                    self.label_ptr -= 1;
                    if self.label_table[self.label_ptr].rr < self.t {
                        break;
                    }
                }
            }
        }
        if self.nl > 0 {
            for lig_ptr in 0..=self.nl - 1 {
                self.lig_ptr = lig_ptr;
                let w = self.lig_kern[lig_ptr];
                self.out(w.b0);
                self.out(w.b1);
                self.out(w.b2);
                self.out(w.b3);
            }
        }
        if self.nk > 0 {
            for krn_ptr in 0..=self.nk - 1 {
                self.krn_ptr = krn_ptr;
                self.out_scaled(self.kern[krn_ptr]);
            }
        }
    }

    /// §143 `Output the extensible character recipes`.
    /// Example: `exten[0]=0o70 0 0 0o76` -> bytes `38 00 00 3E`.
    fn output_the_extensible_character_recipes(&mut self) {
        if self.ne > 0 {
            for c in 0..=self.ne - 1 {
                self.c = c;
                let e = self.exten[c];
                self.out(e.b0);
                self.out(e.b1);
                self.out(e.b2);
                self.out(e.b3);
            }
        }
    }

    /// §144 `Output the parameters` (§145 the slant without scaling).
    /// Example: `SLANT R -.25` -> bytes `FF C0 00 00`.
    fn output_the_parameters(&mut self) {
        for par_ptr in 1..=self.np {
            self.par_ptr = par_ptr;
            if par_ptr == 1 {
                // §145 Output the slant (param[1]) without scaling
                if self.param[1] < 0 {
                    self.param[1] += 0o10000000000;
                    self.out((self.param[1] / 0o100000000) + 256 - 64);
                } else {
                    self.out(self.param[1] / 0o100000000);
                }
                self.out((self.param[1] / 0o200000) % 256);
                self.out((self.param[1] / 256) % 256);
                self.out(self.param[1] % 256);
            } else {
                self.out_scaled(self.param[par_ptr]);
            }
        }
    }
}
