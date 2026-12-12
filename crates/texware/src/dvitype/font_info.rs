//! [5] Reading the font information, dvitype.web §29–§40: the font
//! tables, `print_font`, `in_TFM` with its exact fixed-point width scaling,
//! and the pixel widths.

use super::globals::Globals;
use super::intro::MAX_FONTS;
use super::intro::MAX_WIDTHS;
use crate::pascal_io::round;

/// §30 `invalid_width`: marks a character that is not in the font.
pub const INVALID_WIDTH: i32 = 0o17777777777;
/// §30 `invalid_font`: the internal number of an undefined font.
pub const INVALID_FONT: i32 = MAX_FONTS;

/// Why §34 `in_TFM` gives up: `goto 9997` (the format is bad, which prints
/// a message and falls through to 9998) or `goto 9998` (the information
/// cannot be loaded).
/// Example: `nw=0` -> `Bad`.
enum TfmFail {
    /// §34 label 9997.
    Bad,
    /// §34 label 9998.
    NotLoaded,
}

impl Globals {
    /// §30 `char_width(f)(c)`: `width[width_base[f]+c]`.
    /// Example: `char_width(0, 65)` -> the DVI width of `A` in font 0.
    pub fn char_width(&self, f: i32, c: i32) -> i32 {
        self.width[self.width_base[f] + c]
    }

    /// §39 `char_pixel_width(f)(c)`: `pixel_width[width_base[f]+c]`.
    /// Example: `char_pixel_width(0, 65)` -> its width in pixels.
    pub fn char_pixel_width(&self, f: i32, c: i32) -> i32 {
        self.pixel_width[self.width_base[f] + c]
    }

    /// §40 `pixel_round(#)`: `round(conv*(#))`.
    /// Example: `conv=0.5`, `pixel_round(3)` -> 2.
    pub fn pixel_round(&self, x: i32) -> i32 {
        round(self.conv * x as f64)
    }

    /// §32 `print_font(f)`: the external name of internal font `f`.
    /// Example: `print_font(invalid_font)` -> `UNDEFINED!`.
    pub fn print_font(&mut self, f: i32) {
        if f == INVALID_FONT {
            self.print("UNDEFINED!");
        } else {
            for k in self.font_name[f]..=self.font_name[f + 1] - 1 {
                let c = self.xchr[self.names[k]];
                self.output.print_bytes(&[c]);
            }
        }
    }

    /// §34 `in_TFM(z)`: reads the TFM data of font `nf` at scale `z`
    /// (`0<z<2^27`); `false` if anything is amiss.
    /// Example: trip.tfm at `z=655360` -> `true`, widths in DVI units.
    pub fn in_tfm(&mut self, z: i32) -> bool {
        match self.in_tfm_body(z) {
            Ok(()) => true,
            Err(TfmFail::Bad) => {
                self.print_ln("---not loaded, TFM file is bad");
                false
            }
            Err(TfmFail::NotLoaded) => false,
        }
    }

    /// §34 the body of `in_TFM` up to `goto 9999` (§35–§38, §40).
    /// Example: see [`Globals::in_tfm`].
    fn in_tfm_body(&mut self, mut z: i32) -> Result<(), TfmFail> {
        let nf = self.nf;
        // §35 Read past the header data; goto 9997 if there is a problem
        self.read_tfm_word();
        let lh = self.b2 * 256 + self.b3; // length of the header data
        self.read_tfm_word();
        self.font_bc[nf] = self.b0 * 256 + self.b1;
        self.font_ec[nf] = self.b2 * 256 + self.b3;
        if self.font_ec[nf] < self.font_bc[nf] {
            self.font_bc[nf] = self.font_ec[nf] + 1;
        }
        if self.width_ptr + self.font_ec[nf] - self.font_bc[nf] + 1 > MAX_WIDTHS {
            self.print_ln("---not loaded, DVItype needs larger width table");
            return Err(TfmFail::NotLoaded);
        }
        // new value of width_ptr after successful input
        let wp = self.width_ptr + self.font_ec[nf] - self.font_bc[nf] + 1;
        self.read_tfm_word();
        let nw = self.b0 * 256 + self.b1; // number of words in the width table
        if nw == 0 || nw > 256 {
            return Err(TfmFail::Bad);
        }
        for k in 1..=3 + lh {
            if self.tfm_file.eof() {
                return Err(TfmFail::Bad);
            }
            self.read_tfm_word();
            let (b0, b1, b2, b3) = (self.b0, self.b1, self.b2, self.b3);
            if k == 4 {
                if b0 < 128 {
                    self.tfm_check_sum = ((b0 * 256 + b1) * 256 + b2) * 256 + b3;
                } else {
                    self.tfm_check_sum = (((b0 - 256) * 256 + b1) * 256 + b2) * 256 + b3;
                }
            } else if k == 5 {
                if b0 < 128 {
                    self.tfm_design_size =
                        round(self.tfm_conv * ((((b0 * 256 + b1) * 256 + b2) * 256 + b3) as f64));
                } else {
                    return Err(TfmFail::Bad);
                }
            }
        }
        // §36 Store character-width indices at the end of the width table
        if wp > 0 {
            for k in self.width_ptr..=wp - 1 {
                self.read_tfm_word();
                if self.b0 > nw {
                    return Err(TfmFail::Bad);
                }
                self.width[k] = self.b0;
            }
        }
        // §37 Read and convert the width values, setting up in_width
        // §38 Replace z by z' and compute alpha, beta
        let mut alpha = 16;
        while z >= 0o40000000 {
            z /= 2;
            alpha += alpha;
        }
        let beta = 256 / alpha;
        alpha *= z;
        for k in 0..=nw - 1 {
            self.read_tfm_word();
            let (b0, b1, b2, b3) = (self.b0, self.b1, self.b2, self.b3);
            self.in_width[k] = ((((b3 * z) / 0o400) + (b2 * z)) / 0o400 + (b1 * z)) / beta;
            if b0 > 0 {
                if b0 < 255 {
                    return Err(TfmFail::Bad);
                } else {
                    self.in_width[k] -= alpha;
                }
            }
        }
        // §40 Move the widths from in_width to width, and append pixel_width
        if self.in_width[0] != 0 {
            return Err(TfmFail::Bad); // the first width should be zero
        }
        self.width_base[nf] = self.width_ptr - self.font_bc[nf];
        if wp > 0 {
            for k in self.width_ptr..=wp - 1 {
                if self.width[k] == 0 {
                    self.width[k] = INVALID_WIDTH;
                    self.pixel_width[k] = 0;
                } else {
                    self.width[k] = self.in_width[self.width[k]];
                    self.pixel_width[k] = self.pixel_round(self.width[k]);
                }
            }
        }
        self.width_ptr = wp;
        Ok(())
    }
}
