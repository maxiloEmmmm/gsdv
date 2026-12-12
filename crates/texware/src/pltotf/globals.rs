//! All `@<Globals in the outer block@>` of pltotf.web, and `initialize`
//! (§2) with every `@<Set initial values@>` fragment in WEB order.

use super::check::SIMPLE;
use super::intro::*;
use super::names::{HASH_PRIME, LONGEST_NAME, MAX_LETTERS, MAX_NAME_INDEX};
use super::numeric::FourBytes;
use super::output::LabelEntry;
use super::store::MEM_SIZE;
use crate::parray::PArray;
use crate::pascal_io::{Output, TextFile};

/// The one owner of PLtoTF's state: every global variable of pltotf.web,
/// under its WEB name. Procedures are methods named after the WEB ones.
pub struct Globals {
    /// §148 system dependency: the PL file named on the command line.
    pub pl_name: String,
    /// §148 system dependency: the TFM file named on the command line.
    pub tfm_name: String,
    /// §2 the Pascal `output` file (standard output).
    pub output: Output,
    /// §5 `pl_file`: the property-list input.
    pub pl_file: TextFile,
    /// §15 `tfm_file`: the bytes of the TFM output, written at the end.
    pub tfm_file: Vec<u8>,
    /// §18 `xord`: conversion table from `char` to ASCII code.
    pub xord: PArray<i32>,
    /// §21 `line`: the number of the current line.
    pub line: i32,
    /// §21 `good_indent`: lines since the last bad indentation.
    pub good_indent: i32,
    /// §21 `indent`: spaces per open parenthesis, zero if unknown.
    pub indent: i32,
    /// §21 `level`: the current number of open parentheses.
    pub level: i32,
    /// §23 `left_ln`: is the left end of the buffer at a line start?
    pub left_ln: bool,
    /// §23 `right_ln`: is the right end of the buffer at a line end?
    pub right_ln: bool,
    /// §23 `limit`: position of the last character present in the buffer.
    pub limit: i32,
    /// §23 `loc`: position of the last character read in the buffer.
    pub loc: i32,
    /// §23 `buffer[1..buf_size]`: the current piece of input line.
    pub buffer: PArray<u8>,
    /// §23 `input_has_ended`: there is no more input to read.
    pub input_has_ended: bool,
    /// §25 `chars_on_line`: character codes printed on the current line.
    pub chars_on_line: i32,
    /// §30 `cur_char`: the ASCII code just read.
    pub cur_char: i32,
    /// §36 `start[1..max_name_index]`: where each keyword begins.
    pub start: PArray<i32>,
    /// §36 `dictionary[0..max_letters]`: the letters of all keywords.
    pub dictionary: PArray<i32>,
    /// §36 `start_ptr`: the first available place in `start`.
    pub start_ptr: i32,
    /// §36 `dict_ptr`: the first available place in `dictionary`.
    pub dict_ptr: i32,
    /// §38 `cur_name[1..longest_name]`: a name to look up.
    pub cur_name: PArray<i32>,
    /// §38 `name_length`: its length.
    pub name_length: i32,
    /// §38 `name_ptr`: its ordinal number in the dictionary.
    pub name_ptr: i32,
    /// §39 `nhash[0..hash_prime-1]`: keyword hash table into `start`.
    pub nhash: PArray<i32>,
    /// §39 `cur_hash`: current position in the hash table.
    pub cur_hash: i32,
    /// §44 `equiv[0..max_name_index]`: the meaning of each keyword.
    pub equiv: PArray<i32>,
    /// §44 `cur_code`: equivalent most recently found in `equiv`.
    pub cur_code: i32,
    /// §58 `cur_bytes`: a four-byte accumulator (`c0..c3`).
    pub cur_bytes: FourBytes,
    /// §65 `fraction_digits[1..7]`: 2^21 times the decimal digits.
    pub fraction_digits: PArray<i32>,
    /// §67 `header_bytes[header_index]`: the header block.
    pub header_bytes: PArray<i32>,
    /// §67 `header_ptr`: the number of header bytes in use.
    pub header_ptr: i32,
    /// §67 `design_size`: the design size.
    pub design_size: i32,
    /// §67 `design_units`: reciprocal of the scaling factor.
    pub design_units: i32,
    /// §67 `seven_bit_safe_flag`: does the file claim to be seven-bit-safe?
    pub seven_bit_safe_flag: bool,
    /// §67 `lig_kern[0..max_lig_steps]`: the ligature program.
    pub lig_kern: PArray<FourBytes>,
    /// §67 `nl`: the number of ligature/kern instructions so far.
    pub nl: i32,
    /// §67 `min_nl`: the final value of `nl` must be at least this.
    pub min_nl: i32,
    /// §67 `kern[0..max_kerns]`: the distinct kerning amounts.
    pub kern: PArray<i32>,
    /// §67 `nk`: the number of entries of `kern`.
    pub nk: i32,
    /// §67 `exten[0..255]`: extensible character specs.
    pub exten: PArray<FourBytes>,
    /// §67 `ne`: the number of extensible characters.
    pub ne: i32,
    /// §67 `param[1..max_param_words]`: `FONTDIMEN` parameters.
    pub param: PArray<i32>,
    /// §67 `np`: the largest parameter set nonzero.
    pub np: i32,
    /// §67 `check_sum_specified`: did the user name the check sum?
    pub check_sum_specified: bool,
    /// §67 `bchar`: the right boundary character, or 256 if unspecified.
    pub bchar: i32,
    /// §72 `memory[pointer]`: character dimensions and kerns.
    pub memory: PArray<i32>,
    /// §72 `mem_ptr`: largest `memory` word in use.
    pub mem_ptr: i32,
    /// §72 `link[pointer]`: to make lists of `memory` items.
    pub link: PArray<i32>,
    /// §72 `char_wd[byte]`: pointers to the widths.
    pub char_wd: PArray<i32>,
    /// §72 `char_ht[byte]`: pointers to the heights.
    pub char_ht: PArray<i32>,
    /// §72 `char_dp[byte]`: pointers to the depths.
    pub char_dp: PArray<i32>,
    /// §72 `char_ic[byte]`: pointers to italic corrections.
    pub char_ic: PArray<i32>,
    /// §72 `char_tag[byte]`: character tags.
    pub char_tag: PArray<i32>,
    /// §72 `char_remainder[0..256]`: ligature labels, next larger
    /// characters, or extensible indices; `[256]` is `bchar_label`.
    pub char_remainder: PArray<i32>,
    /// §76 `next_d`: the next larger interval that is worth trying.
    pub next_d: i32,
    /// §79 `index[pointer]`: the rounded list position of each dimension.
    pub index: PArray<i32>,
    /// §79 `excess`: number of words to remove from a list being shortened.
    pub excess: i32,
    /// §81 `c`: the current character or byte being processed.
    pub c: i32,
    /// §98 `lk_step_ended`: was the last `LIGTABLE` property `LIG` or `KRN`?
    pub lk_step_ended: bool,
    /// §98 `krn_ptr`: an index into `kern`.
    pub krn_ptr: i32,
    /// §109 `seven_unsafe`: do seven-bit characters generate eight-bit ones?
    pub seven_unsafe: bool,
    /// §114 `delta`: size of the intervals needed for rounding.
    pub delta: i32,
    /// §118 `lig_ptr`: an index into `lig_kern`.
    pub lig_ptr: i32,
    /// §118 `hash[0..hash_size]`: `256x+y+1` keys of ligature pairs.
    pub hash: PArray<i32>,
    /// §118 `class[0..hash_size]`: `simple..pending`.
    pub class: PArray<i32>,
    /// §118 `lig_z[0..hash_size]`: the ligature function values.
    pub lig_z: PArray<i32>,
    /// §118 `hash_ptr`: the number of nonzero entries in `hash`.
    pub hash_ptr: i32,
    /// §118 `hash_list[0..hash_size]`: list of those nonzero entries.
    pub hash_list: PArray<i32>,
    /// §118 `h`: index into the hash table.
    pub h: i32,
    /// §118 `tt`: temporary register.
    pub tt: i32,
    /// §118 `x_lig_cycle`: left character of a problematic ligature pair.
    pub x_lig_cycle: i32,
    /// §118 `y_lig_cycle`: right character of a problematic ligature pair.
    pub y_lig_cycle: i32,
    /// §129 `bc`: the smallest character code in the font.
    pub bc: i32,
    /// §129 `ec`: the largest character code in the font.
    pub ec: i32,
    /// §129 `lh`: the number of words in the header block.
    pub lh: i32,
    /// §129 `lf`: the number of words in the entire TFM file.
    pub lf: i32,
    /// §129 `not_found`: has a font character been found?
    pub not_found: bool,
    /// §129 `temp_width`: width being used to compute a check sum.
    pub temp_width: i32,
    /// §132 `j`: index into `header_bytes`.
    pub j: i32,
    /// §132 `p`: index into `memory`.
    pub p: i32,
    /// §132 `q`: runs through the list heads for dimensions.
    pub q: i32,
    /// §132 `par_ptr`: runs through the parameters.
    pub par_ptr: i32,
    /// §138 `label_table[0..256]`: sorted labels and their characters.
    pub label_table: PArray<LabelEntry>,
    /// §138 `label_ptr`: index of highest entry in `label_table`.
    pub label_ptr: i32,
    /// §138 `sort_ptr`: index into `label_table`.
    pub sort_ptr: i32,
    /// §138 `lk_offset`: smallest offset value that might work.
    pub lk_offset: i32,
    /// §138 `t`: label value that is being redirected.
    pub t: i32,
    /// §138 `extra_loc_needed`: do we need a special word for `bchar`?
    pub extra_loc_needed: bool,
}

impl Globals {
    /// Allocates every array with its WEB bounds; values are set by
    /// `initialize`.
    /// Example: `Globals::new("trip.pl", "trip.tfm").buffer.v.len()` -> 60.
    pub fn new(pl_name: &str, tfm_name: &str) -> Self {
        Globals {
            pl_name: pl_name.to_string(),
            tfm_name: tfm_name.to_string(),
            output: Output::stdout(),
            pl_file: TextFile::default(),
            tfm_file: Vec::new(),
            xord: PArray::new(0, 255, 0),
            line: 0,
            good_indent: 0,
            indent: 0,
            level: 0,
            left_ln: false,
            right_ln: false,
            limit: 0,
            loc: 0,
            buffer: PArray::new(1, BUF_SIZE, b' '),
            input_has_ended: false,
            chars_on_line: 0,
            cur_char: 0,
            start: PArray::new(1, MAX_NAME_INDEX, 0),
            dictionary: PArray::new(0, MAX_LETTERS, 0),
            start_ptr: 0,
            dict_ptr: 0,
            cur_name: PArray::new(1, LONGEST_NAME, 0),
            name_length: 0,
            name_ptr: 0,
            nhash: PArray::new(0, HASH_PRIME - 1, 0),
            cur_hash: 0,
            equiv: PArray::new(0, MAX_NAME_INDEX, 0),
            cur_code: 0,
            cur_bytes: FourBytes::default(),
            fraction_digits: PArray::new(1, 7, 0),
            header_bytes: PArray::new(0, MAX_HEADER_BYTES, 0),
            header_ptr: 0,
            design_size: 0,
            design_units: 0,
            seven_bit_safe_flag: false,
            lig_kern: PArray::new(0, MAX_LIG_STEPS, FourBytes::default()),
            nl: 0,
            min_nl: 0,
            kern: PArray::new(0, MAX_KERNS, 0),
            nk: 0,
            exten: PArray::new(0, 255, FourBytes::default()),
            ne: 0,
            param: PArray::new(1, MAX_PARAM_WORDS, 0),
            np: 0,
            check_sum_specified: false,
            bchar: 0,
            memory: PArray::new(0, MEM_SIZE, 0),
            mem_ptr: 0,
            link: PArray::new(0, MEM_SIZE, 0),
            char_wd: PArray::new(0, 255, 0),
            char_ht: PArray::new(0, 255, 0),
            char_dp: PArray::new(0, 255, 0),
            char_ic: PArray::new(0, 255, 0),
            char_tag: PArray::new(0, 255, 0),
            char_remainder: PArray::new(0, 256, 0),
            next_d: 0,
            index: PArray::new(0, MEM_SIZE, 0),
            excess: 0,
            c: 0,
            lk_step_ended: false,
            krn_ptr: 0,
            seven_unsafe: false,
            delta: 0,
            lig_ptr: 0,
            hash: PArray::new(0, HASH_SIZE, 0),
            class: PArray::new(0, HASH_SIZE, SIMPLE),
            lig_z: PArray::new(0, HASH_SIZE, 0),
            hash_ptr: 0,
            hash_list: PArray::new(0, HASH_SIZE, 0),
            h: 0,
            tt: 0,
            x_lig_cycle: 0,
            y_lig_cycle: 0,
            bc: 0,
            ec: 0,
            lh: 0,
            lf: 0,
            not_found: false,
            temp_width: 0,
            j: 0,
            p: 0,
            q: 0,
            par_ptr: 0,
            label_table: PArray::new(0, 256, LabelEntry::default()),
            label_ptr: 0,
            sort_ptr: 0,
            lk_offset: 0,
            t: 0,
            extra_loc_needed: false,
        }
    }

    /// §2 `print(#)`: `write(output, #)`.
    /// Example: `print("A cycle")`.
    pub fn print(&mut self, s: &str) {
        self.output.print(s);
    }

    /// §2 `print_ln(#)`: `write_ln(output, #)`.
    /// Example: `print_ln(".")`.
    pub fn print_ln(&mut self, s: &str) {
        self.output.print_ln(s);
    }

    /// §2 `initialize`: prints the banner and does every `Set initial
    /// values` fragment in WEB order (§6, §16, §20, §22, §24, §26, §37,
    /// §41, §70, §74, §119).
    /// Example: afterwards `line=0`, `level=0`, `bchar=256`.
    pub fn initialize(&mut self) {
        self.print_ln(BANNER);
        self.reset_pl_file(); // §6
        self.rewrite_tfm_file(); // §16
        self.init_xord(); // §20
        // §22
        self.line = 0;
        self.good_indent = 0;
        self.indent = 0;
        self.level = 0;
        // §24
        self.limit = 0;
        self.loc = 0;
        self.left_ln = true;
        self.right_ln = true;
        self.input_has_ended = false;
        self.chars_on_line = 0; // §26
        // §37
        self.start_ptr = 1;
        self.start[1] = 0;
        self.dict_ptr = 0;
        // §41
        for h in 0..=HASH_PRIME - 1 {
            self.nhash[h] = 0;
        }
        self.init_header(); // §70
        self.init_char_tables(); // §74
        // §119
        self.hash_ptr = 0;
        self.y_lig_cycle = 256;
        for k in 0..=HASH_SIZE {
            self.hash[k] = 0;
        }
    }
}
