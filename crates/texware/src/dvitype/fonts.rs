//! [7] Defining fonts, dvitype.web §57–§66: `define_font` for `fnt_def`
//! commands in pages and in the postamble, and the TFM file name.
//!
//! System-dependent (§65, §66): the default font area is `TeXfonts/` (the
//! Unix form of `TeXfonts:`, the same length), and the TFM name keeps the
//! case of the DVI font name and gets the suffix `.tfm`, since Unix file
//! names are case-sensitive and TeX's TFM files have lower-case names.

use super::globals::Globals;
use super::intro::{MAX_FONTS, NAME_LENGTH, NAME_SIZE};
use super::options::{ERRORS_ONLY, THE_WORKS};
use crate::pascal_io::{int, round};

/// §64 `default_directory_name`: where the standard fonts are kept.
pub const DEFAULT_DIRECTORY_NAME: &str = "TeXfonts/";
/// §64 `default_directory_name_length`.
pub const DEFAULT_DIRECTORY_NAME_LENGTH: i32 = 9;

impl Globals {
    /// §59 `define_font(e)`: a `fnt_def` for external font number `e`:
    /// reads its parameters and name, and loads it (first definition) or
    /// checks it against the earlier one.
    /// Example: `fntdef1 0: trip---loaded at size 655360 DVI units`.
    pub fn define_font(&mut self, e: i32) {
        if self.nf == MAX_FONTS {
            let s = int(MAX_FONTS as i64, 1);
            self.abort(&format!("DVItype capacity exceeded (max fonts={s})!"));
        }
        let nf = self.nf;
        self.font_num[nf] = e;
        let mut f = 0;
        while self.font_num[f] != e {
            f += 1;
        }
        // §61 Read the font parameters into position for font nf, and print
        // the font name
        let c = self.signed_quad(); // check sum
        self.font_check_sum[nf] = c;
        let q = self.signed_quad(); // scaled size
        self.font_scaled_size[nf] = q;
        let d = self.signed_quad(); // design size
        self.font_design_size[nf] = d;
        let m = if q <= 0 || d <= 0 {
            1000
        } else {
            round((1000.0 * self.conv * q as f64) / (self.true_conv * d as f64))
        };
        let p = self.get_byte(); // length of the area/directory spec
        let n = self.get_byte(); // length of the font name proper
        if self.font_name[nf] + n + p > NAME_SIZE {
            let s = int(NAME_SIZE as i64, 1);
            self.abort(&format!("DVItype capacity exceeded (name size={s})!"));
        }
        self.font_name[nf + 1] = self.font_name[nf] + n + p;
        if self.showing {
            self.print(": "); // the font number has already been printed
        } else {
            let s = int(e as i64, 1);
            self.print(&format!("Font {s}: "));
        }
        if n + p == 0 {
            self.print("null font name!");
        } else {
            for k in self.font_name[nf]..=self.font_name[nf + 1] - 1 {
                self.names[k] = self.get_byte();
            }
        }
        self.print_font(nf);
        if !self.showing && m != 1000 {
            let s = int(m as i64, 1);
            self.print(&format!(" scaled {s}"));
        }
        if (self.out_mode == THE_WORKS && self.in_postamble)
            || (self.out_mode < THE_WORKS && !self.in_postamble)
        {
            if f < nf {
                self.print_ln("---this font was already defined!");
            }
        } else if f == nf {
            self.print_ln("---this font wasn't loaded before!");
        }
        if f == nf {
            self.load_the_new_font(p, c, q, d);
        } else {
            // §60 Check that the current font definition matches the old one
            if self.font_check_sum[f] != c {
                self.print_ln("---check sum doesn't match previous definition!");
            }
            if self.font_scaled_size[f] != q {
                self.print_ln("---scaled size doesn't match previous definition!");
            }
            if self.font_design_size[f] != d {
                self.print_ln("---design size doesn't match previous definition!");
            }
            let mut j = self.font_name[f];
            let mut k = self.font_name[nf];
            let mismatch = if self.font_name[f + 1] - j != self.font_name[nf + 1] - k {
                true
            } else {
                let mut mismatch = false;
                while j < self.font_name[f + 1] {
                    if self.names[j] != self.names[k] {
                        mismatch = true;
                    }
                    j += 1;
                    k += 1;
                }
                mismatch
            };
            if mismatch {
                self.print_ln("---font name doesn't match previous definition!");
            }
        }
    }

    /// §62 `Load the new font, unless there are problems` (with §66 for the
    /// file name and §63 to finish).
    /// Example: a missing TFM -> `---not loaded, TFM file can't be opened!`.
    fn load_the_new_font(&mut self, p: i32, c: i32, q: i32, d: i32) {
        self.move_font_name_into_cur_name(p);
        self.open_tfm_file();
        if self.tfm_file.eof() {
            self.print("---not loaded, TFM file can't be opened!");
        } else if q <= 0 || q >= 0o1000000000 {
            let s = int(q as i64, 1);
            self.print(&format!("---not loaded, bad scale ({s})!"));
        } else if d <= 0 || d >= 0o1000000000 {
            let s = int(d as i64, 1);
            self.print(&format!("---not loaded, bad design size ({s})!"));
        } else if self.in_tfm(q) {
            self.finish_loading_the_new_font_info(c, q, d);
        }
        if self.out_mode == ERRORS_ONLY {
            self.print_ln(" ");
        }
    }

    /// §63 `Finish loading the new font info`.
    /// Example: `---loaded at size 655360 DVI units` and
    /// ` (this font is magnified 200%)`.
    fn finish_loading_the_new_font_info(&mut self, c: i32, q: i32, mut d: i32) {
        let nf = self.nf;
        self.font_space[nf] = q / 6; // this is a 3-unit "thin space"
        if c != 0 && self.tfm_check_sum != 0 && c != self.tfm_check_sum {
            self.print_ln("---beware: check sums do not agree!");
            let (a, b) = (int(c as i64, 1), int(self.tfm_check_sum as i64, 1));
            self.print_ln(&format!("   ({a} vs. {b})"));
            self.print("   ");
        }
        if (self.tfm_design_size - d).abs() > 2 {
            self.print_ln("---beware: design sizes do not agree!");
            let (a, b) = (int(d as i64, 1), int(self.tfm_design_size as i64, 1));
            self.print_ln(&format!("   ({a} vs. {b})"));
            self.print("   ");
        }
        let s = int(q as i64, 1);
        self.print(&format!("---loaded at size {s} DVI units"));
        d = round((100.0 * self.conv * q as f64) / (self.true_conv * d as f64));
        if d != 100 {
            self.print_ln(" ");
            let s = int(d as i64, 1);
            self.print(&format!(" (this font is magnified {s}%)"));
        }
        self.nf += 1; // now the new font is officially present
    }

    /// §66 `Move font name into the cur_name string`: the TFM file name,
    /// with the default area when the DVI gives none (`p=0`).
    /// Example: font `trip`, `p=0` -> `cur_name = "TeXfonts/trip.tfm"`.
    fn move_font_name_into_cur_name(&mut self, p: i32) {
        let mut name: Vec<u8> = Vec::new();
        let mut r = if p == 0 {
            name.extend_from_slice(self.default_directory.as_bytes());
            DEFAULT_DIRECTORY_NAME_LENGTH
        } else {
            0
        };
        for k in self.font_name[self.nf]..=self.font_name[self.nf + 1] - 1 {
            r += 1;
            if r + 4 > NAME_LENGTH {
                let s = int(NAME_LENGTH as i64, 1);
                self.abort(&format!(
                    "DVItype capacity exceeded (max font name length={s})!"
                ));
            }
            name.push(self.xchr[self.names[k]]);
        }
        name.extend_from_slice(b".tfm");
        self.cur_name = String::from_utf8_lossy(&name).into_owned();
    }
}
