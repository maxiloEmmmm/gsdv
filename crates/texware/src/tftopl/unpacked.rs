//! [3] Unpacked representation, tftopl.web §18–§25: reading the whole TFM
//! file into `tfm`, checking the subfile sizes, the base addresses, the
//! access macros of §24 and `font_type`.

use super::globals::Globals;
use super::intro::{LIG_SIZE, TFM_SIZE};
use super::tfm_format::NO_TAG;

/// §24 `check_sum`: `tfm` address of the check sum.
pub const CHECK_SUM: i32 = 24;
/// §24 `design_size`.
pub const DESIGN_SIZE: i32 = CHECK_SUM + 4;
/// §24 `scheme`: the coding scheme (BCPL string).
pub const SCHEME: i32 = DESIGN_SIZE + 4;
/// §24 `family`: the family name (BCPL string).
pub const FAMILY: i32 = SCHEME + 40;
/// §24 `random_word`: seven-bit-safe flag and face byte.
pub const RANDOM_WORD: i32 = FAMILY + 20;

/// §25 `vanilla`: not a special scheme.
pub const VANILLA: i32 = 0;
/// §25 `mathsy`: `TeX math symbols` scheme.
pub const MATHSY: i32 = 1;
/// §25 `mathex`: `TeX math extension` scheme.
pub const MATHEX: i32 = 2;

/// §3 the label `final_end`: `organize` (§96) gives up and the program
/// ends.
/// Example: `abort("The input file is only one byte long!")` -> `Err(FinalEnd)`.
#[derive(Debug)]
pub struct FinalEnd;

impl Globals {
    /// §20 `abort(#)`: the message and the standard apology; the caller then
    /// goes to `final_end` (returns `Err`).
    /// Example: `abort("The file claims to have length zero, …")`.
    fn abort(&mut self, msg: &str) -> Result<(), FinalEnd> {
        self.print_ln(msg);
        self.print_ln("Sorry, but I can't go on; are you sure this is a TFM?");
        Err(FinalEnd)
    }

    /// §20 `Read the whole input file` into `tfm[0..4*lf-1]`.
    /// Example: trip.tfm -> `lf=779`, 3116 bytes.
    pub fn read_the_whole_input_file(&mut self) -> Result<(), FinalEnd> {
        self.tfm[0] = self.tfm_file.read();
        if self.tfm[0] > 127 {
            return self.abort("The first byte of the input file exceeds 127!");
        }
        if self.tfm_file.eof() {
            return self.abort("The input file is only one byte long!");
        }
        self.tfm[1] = self.tfm_file.read();
        self.lf = self.tfm[0] * 0o400 + self.tfm[1];
        if self.lf == 0 {
            return self.abort("The file claims to have length zero, but that's impossible!");
        }
        if 4 * self.lf - 1 > TFM_SIZE {
            return self.abort("The file is bigger than I can handle!");
        }
        for tfm_ptr in 2..=4 * self.lf - 1 {
            if self.tfm_file.eof() {
                return self.abort("The file has fewer bytes than it claims!");
            }
            self.tfm[tfm_ptr] = self.tfm_file.read();
        }
        if !self.tfm_file.eof() {
            self.print_ln("There's some extra junk at the end of the TFM file,");
            self.print_ln("but I'll proceed as if it weren't there.");
        }
        Ok(())
    }

    /// §21 `eval_two_bytes(#)`: a nonnegative sixteen-bit subfile size at
    /// `tfm_ptr`.
    /// Example: bytes `0 18` -> 18.
    fn eval_two_bytes(&mut self, tfm_ptr: &mut i32) -> Result<i32, FinalEnd> {
        if self.tfm[*tfm_ptr] > 127 {
            self.abort("One of the subfile sizes is negative!")?;
        }
        let v = self.tfm[*tfm_ptr] * 0o400 + self.tfm[*tfm_ptr + 1];
        *tfm_ptr += 2;
        Ok(v)
    }

    /// §21 `Set subfile sizes lh, bc, …, np` and check them.
    /// Example: trip.tfm -> `lh=18`, `bc=0`, `ec=130`.
    pub fn set_subfile_sizes(&mut self) -> Result<(), FinalEnd> {
        let mut tfm_ptr = 2;
        self.lh = self.eval_two_bytes(&mut tfm_ptr)?;
        self.bc = self.eval_two_bytes(&mut tfm_ptr)?;
        self.ec = self.eval_two_bytes(&mut tfm_ptr)?;
        self.nw = self.eval_two_bytes(&mut tfm_ptr)?;
        self.nh = self.eval_two_bytes(&mut tfm_ptr)?;
        self.nd = self.eval_two_bytes(&mut tfm_ptr)?;
        self.ni = self.eval_two_bytes(&mut tfm_ptr)?;
        self.nl = self.eval_two_bytes(&mut tfm_ptr)?;
        self.nk = self.eval_two_bytes(&mut tfm_ptr)?;
        self.ne = self.eval_two_bytes(&mut tfm_ptr)?;
        self.np = self.eval_two_bytes(&mut tfm_ptr)?;
        if self.lh < 2 {
            let lh = self.lh;
            return self.abort(&format!("The header length is only {lh}!"));
        }
        if self.nl > LIG_SIZE {
            return self.abort("The lig/kern program is longer than I can handle!");
        }
        if self.bc > self.ec + 1 || self.ec > 255 {
            let (bc, ec) = (self.bc, self.ec);
            return self.abort(&format!("The character code range {bc}..{ec} is illegal!"));
        }
        if self.nw == 0 || self.nh == 0 || self.nd == 0 || self.ni == 0 {
            return self.abort("Incomplete subfiles for character dimensions!");
        }
        if self.ne > 256 {
            let ne = self.ne;
            return self.abort(&format!("There are {ne} extensible recipes!"));
        }
        if self.lf
            != 6 + self.lh
                + (self.ec - self.bc + 1)
                + self.nw
                + self.nh
                + self.nd
                + self.ni
                + self.nl
                + self.nk
                + self.ne
                + self.np
        {
            return self.abort("Subfile sizes don't add up to the stated total!");
        }
        Ok(())
    }

    /// §23 `Compute the base addresses`.
    /// Example: `char_base = 6+lh-bc`.
    pub fn compute_the_base_addresses(&mut self) {
        self.char_base = 6 + self.lh - self.bc;
        self.width_base = self.char_base + self.ec + 1;
        self.height_base = self.width_base + self.nw;
        self.depth_base = self.height_base + self.nh;
        self.italic_base = self.depth_base + self.nd;
        self.lig_kern_base = self.italic_base + self.ni;
        self.kern_base = self.lig_kern_base + self.nl;
        self.exten_base = self.kern_base + self.nk;
        self.param_base = self.exten_base + self.ne - 1;
    }

    /// §24 `char_info(c)`: `tfm` address of the `char_info` of `c`.
    /// Example: `char_info(bc)` -> `4*(6+lh)`.
    pub fn char_info(&self, c: i32) -> i32 {
        4 * (self.char_base + c)
    }

    /// §24 `width_index(c)`.
    /// Example: 0 for a nonexistent character.
    pub fn width_index(&self, c: i32) -> i32 {
        self.tfm[self.char_info(c)]
    }

    /// §24 `nonexistent(c)`: `c` outside `bc..ec` or with width index 0.
    /// Example: `nonexistent(256)` -> `true`.
    pub fn nonexistent(&self, c: i32) -> bool {
        c < self.bc || c > self.ec || self.width_index(c) == 0
    }

    /// §24 `height_index(c)`.
    /// Example: high nibble of the second `char_info` byte.
    pub fn height_index(&self, c: i32) -> i32 {
        self.tfm[self.char_info(c) + 1] / 16
    }

    /// §24 `depth_index(c)`.
    /// Example: low nibble of the second `char_info` byte.
    pub fn depth_index(&self, c: i32) -> i32 {
        self.tfm[self.char_info(c) + 1] % 16
    }

    /// §24 `italic_index(c)`.
    /// Example: high six bits of the third `char_info` byte.
    pub fn italic_index(&self, c: i32) -> i32 {
        self.tfm[self.char_info(c) + 2] / 4
    }

    /// §24 `tag(c)`.
    /// Example: `lig_tag` for a character with a lig/kern program.
    pub fn tag(&self, c: i32) -> i32 {
        self.tfm[self.char_info(c) + 2] % 4
    }

    /// §24 `reset_tag(c)`: makes `c` a vanilla character.
    /// Example: after a charlist cycle is found.
    pub fn reset_tag(&mut self, c: i32) {
        let a = self.char_info(c) + 2;
        self.tfm[a] = 4 * self.italic_index(c) + NO_TAG;
    }

    /// §24 `remainder(c)`.
    /// Example: the lig/kern start, next larger character or recipe index.
    pub fn remainder(&self, c: i32) -> i32 {
        self.tfm[self.char_info(c) + 3]
    }

    /// §24 `width(c)`: `tfm` address of `c`'s width `fix_word`.
    /// Example: `width(c) = 4*(width_base+width_index(c))`.
    pub fn width(&self, c: i32) -> i32 {
        4 * (self.width_base + self.width_index(c))
    }

    /// §24 `height(c)`.
    /// Example: `4*(height_base+height_index(c))`.
    pub fn height(&self, c: i32) -> i32 {
        4 * (self.height_base + self.height_index(c))
    }

    /// §24 `depth(c)`.
    /// Example: `4*(depth_base+depth_index(c))`.
    pub fn depth(&self, c: i32) -> i32 {
        4 * (self.depth_base + self.depth_index(c))
    }

    /// §24 `italic(c)`.
    /// Example: `4*(italic_base+italic_index(c))`.
    pub fn italic(&self, c: i32) -> i32 {
        4 * (self.italic_base + self.italic_index(c))
    }

    /// §24 `exten(c)`: `tfm` address of `c`'s extensible recipe.
    /// Example: `4*(exten_base+remainder(c))`.
    pub fn exten(&self, c: i32) -> i32 {
        4 * (self.exten_base + self.remainder(c))
    }

    /// §24 `lig_step(i)`: `tfm` address of lig/kern step `i`.
    /// Example: `lig_step(0) = 4*lig_kern_base`.
    pub fn lig_step(&self, i: i32) -> i32 {
        4 * (self.lig_kern_base + i)
    }

    /// §24 `kern(i)`: `tfm` address of kern `i` (an index, not a character).
    /// Example: `kern(0) = 4*kern_base`.
    pub fn kern(&self, i: i32) -> i32 {
        4 * (self.kern_base + i)
    }

    /// §24 `param(i)`: `tfm` address of parameter `i` (1-based).
    /// Example: `param(1)` is the slant.
    pub fn param(&self, i: i32) -> i32 {
        4 * (self.param_base + i)
    }
}
