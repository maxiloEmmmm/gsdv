//! All `@<Globals in the outer block@>` of tftopl.web, and `initialize`
//! (§2) with every `@<Set initial values@>` fragment in WEB order.

use super::intro::*;
use super::lig_loops::SIMPLE;
use super::unpacked::VANILLA;
use crate::parray::PArray;
use crate::pascal_io::{ByteFile, Output};

/// §63 One entry of `label_table`.
/// Example: `LabelEntry { cc: 256, rr: 5 }` for the boundary program.
#[derive(Clone, Copy, Debug, Default)]
pub struct LabelEntry {
    /// `cc`: the character (256 for the boundary character).
    pub cc: i32,
    /// `rr`: the starting step of its program.
    pub rr: i32,
}

/// The one owner of TFtoPL's state: every global variable of tftopl.web,
/// under its WEB name. Procedures are methods named after the WEB ones.
pub struct Globals {
    /// §100 system dependency: the TFM file named on the command line.
    pub tfm_name: String,
    /// §100 system dependency: the PL file named on the command line.
    pub pl_name: String,
    /// §2 the Pascal `output` file (standard output).
    pub output: Output,
    /// §6 `tfm_file`: the TFM input.
    pub tfm_file: ByteFile,
    /// §8 `lf`: length of the entire file, in words.
    pub lf: i32,
    /// §8 `lh`: length of the header data, in words.
    pub lh: i32,
    /// §8 `bc`: smallest character code in the font.
    pub bc: i32,
    /// §8 `ec`: largest character code in the font.
    pub ec: i32,
    /// §8 `nw`: number of words in the width table.
    pub nw: i32,
    /// §8 `nh`: number of words in the height table.
    pub nh: i32,
    /// §8 `nd`: number of words in the depth table.
    pub nd: i32,
    /// §8 `ni`: number of words in the italic correction table.
    pub ni: i32,
    /// §8 `nl`: number of words in the lig/kern table.
    pub nl: i32,
    /// §8 `nk`: number of words in the kern table.
    pub nk: i32,
    /// §8 `ne`: number of words in the extensible character table.
    pub ne: i32,
    /// §8 `np`: number of font parameter words.
    pub np: i32,
    /// §16 `pl_file`: the PL text, written at the end.
    pub pl_file: Vec<u8>,
    /// §19 `tfm[-1000..tfm_size]`: the input data.
    pub tfm: PArray<i32>,
    /// §22 `char_base`: base address of `char_info`.
    pub char_base: i32,
    /// §22 `width_base`.
    pub width_base: i32,
    /// §22 `height_base`.
    pub height_base: i32,
    /// §22 `depth_base`.
    pub depth_base: i32,
    /// §22 `italic_base`.
    pub italic_base: i32,
    /// §22 `lig_kern_base`.
    pub lig_kern_base: i32,
    /// §22 `kern_base`.
    pub kern_base: i32,
    /// §22 `exten_base`.
    pub exten_base: i32,
    /// §22 `param_base`.
    pub param_base: i32,
    /// §25 `font_type`: `vanilla`, `mathsy` or `mathex`.
    pub font_type: i32,
    /// §29 `dig[0..11]`: digits to be output.
    pub dig: PArray<i32>,
    /// §32 `level`: nesting depth of parentheses in the PL file.
    pub level: i32,
    /// §45 `chars_on_line`: character codes printed on the current line.
    pub chars_on_line: i32,
    /// §45 `perfect`: was the file free of errors?
    pub perfect: bool,
    /// §47 `i`: an index to words of a subfile.
    pub i: i32,
    /// §47 `c`: a random character.
    pub c: i32,
    /// §47 `d`: byte number in a word.
    pub d: i32,
    /// §47 `k`: a random index.
    pub k: i32,
    /// §47 `r`: a random two-byte value.
    pub r: i32,
    /// §47 `count`: for when we need to enumerate a small set.
    pub count: i32,
    /// §63 `label_table[0..258]`: labels sorted by starting step.
    pub label_table: PArray<LabelEntry>,
    /// §63 `label_ptr`: the largest entry in `label_table`.
    pub label_ptr: i32,
    /// §63 `sort_ptr`: index into `label_table`.
    pub sort_ptr: i32,
    /// §63 `boundary_char`: boundary character, or 256 if none.
    pub boundary_char: i32,
    /// §63 `bchar_label`: beginning of boundary character program.
    pub bchar_label: i32,
    /// §65 `activity[0..lig_size]`: reachability of program steps.
    pub activity: PArray<i32>,
    /// §65 `ai`: index into `activity`.
    pub ai: i32,
    /// §65 `acti`: index into `activity`.
    pub acti: i32,
    /// §89 `hash[0..hash_size]`: `256x+y+1` keys.
    pub hash: PArray<i32>,
    /// §89 `class[0..hash_size]`: `simple..pending`.
    pub class: PArray<i32>,
    /// §89 `lig_z[0..hash_size]`: the function values.
    pub lig_z: PArray<i32>,
    /// §89 `hash_ptr`: the number of nonzero entries in `hash`.
    pub hash_ptr: i32,
    /// §89 `hash_list[0..hash_size]`: list of those nonzero entries.
    pub hash_list: PArray<i32>,
    /// §89 `h`: index into the hash table.
    pub h: i32,
    /// §89 `hh`: index into the hash table.
    pub hh: i32,
    /// §89 `x_lig_cycle`: left character of a problematic pair.
    pub x_lig_cycle: i32,
    /// §89 `y_lig_cycle`: right character of a problematic pair.
    pub y_lig_cycle: i32,
}

impl Globals {
    /// Allocates every array with its WEB bounds; values are set by
    /// `initialize` and `organize`.
    /// Example: `Globals::new("trip.tfm", "tmp.pl").tfm.lo` -> -1000.
    pub fn new(tfm_name: &str, pl_name: &str) -> Self {
        Globals {
            tfm_name: tfm_name.to_string(),
            pl_name: pl_name.to_string(),
            output: Output::stdout(),
            tfm_file: ByteFile::default(),
            lf: 0,
            lh: 0,
            bc: 0,
            ec: 0,
            nw: 0,
            nh: 0,
            nd: 0,
            ni: 0,
            nl: 0,
            nk: 0,
            ne: 0,
            np: 0,
            pl_file: Vec::new(),
            tfm: PArray::new(-1000, TFM_SIZE, 0),
            char_base: 0,
            width_base: 0,
            height_base: 0,
            depth_base: 0,
            italic_base: 0,
            lig_kern_base: 0,
            kern_base: 0,
            exten_base: 0,
            param_base: 0,
            font_type: VANILLA,
            dig: PArray::new(0, 11, 0),
            level: 0,
            chars_on_line: 0,
            perfect: true,
            i: 0,
            c: 0,
            d: 0,
            k: 0,
            r: 0,
            count: 0,
            label_table: PArray::new(0, 258, LabelEntry::default()),
            label_ptr: 0,
            sort_ptr: 0,
            boundary_char: 256,
            bchar_label: 0o77777,
            activity: PArray::new(0, LIG_SIZE, 0),
            ai: 0,
            acti: 0,
            hash: PArray::new(0, HASH_SIZE, 0),
            class: PArray::new(0, HASH_SIZE, SIMPLE),
            lig_z: PArray::new(0, HASH_SIZE, 0),
            hash_ptr: 0,
            hash_list: PArray::new(0, HASH_SIZE, 0),
            h: 0,
            hh: 0,
            x_lig_cycle: 0,
            y_lig_cycle: 0,
        }
    }

    /// §2 `print(#)`: `write(output, #)`.
    /// Example: `print("'101")`.
    pub fn print(&mut self, s: &str) {
        self.output.print(s);
    }

    /// §2 `print_ln(#)`: `write_ln(output, #)`.
    /// Example: `print_ln(".")`.
    pub fn print_ln(&mut self, s: &str) {
        self.output.print_ln(s);
    }

    /// §2 `initialize`: prints the banner and does every `Set initial
    /// values` fragment in WEB order (§7, §17, §28, §33, §46, §64). The
    /// strings of §28 are the constants of `output_subs`.
    /// Example: afterwards `level=0`, `perfect=true`.
    pub fn initialize(&mut self) {
        self.print_ln(BANNER);
        self.reset_tfm_file(); // §7
        self.rewrite_pl_file(); // §17
        self.level = 0; // §33
        // §46
        self.chars_on_line = 0;
        self.perfect = true; // innocent until proved guilty
        // §64
        self.boundary_char = 256;
        self.bchar_label = 0o77777;
        self.label_ptr = 0;
        self.label_table[0].rr = 0; // a sentinel appears at the bottom
    }
}
