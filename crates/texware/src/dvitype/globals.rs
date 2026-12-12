//! All `@<Globals in the outer block@>` of dvitype.web, and `initialize`
//! (§3) with every `@<Set initial values@>` fragment in WEB order.

use super::font_info::INVALID_FONT;
use super::intro::*;
use super::options::THE_WORKS;
use crate::parray::PArray;
use crate::pascal_io::{ByteFile, Output, TermIn};

/// The one owner of DVItype's state: every global variable of dvitype.web,
/// under its WEB name. Procedures are methods named after the WEB ones.
pub struct Globals {
    /// §112 system dependency: the DVI file named on the command line.
    pub dvi_name: String,
    /// §3 the Pascal `output` file (standard output).
    pub output: Output,
    /// §10 `xord`: conversion of input characters.
    pub xord: PArray<i32>,
    /// §10 `xchr`: conversion of output characters.
    pub xchr: PArray<u8>,
    /// §22 `dvi_file`: the stuff we are DVItyping.
    pub dvi_file: ByteFile,
    /// §22 `tfm_file`: a font metric file.
    pub tfm_file: ByteFile,
    /// §24 `cur_loc`: where we are about to look, in `dvi_file`.
    pub cur_loc: i32,
    /// §24 `cur_name`: external name of the current TFM file.
    pub cur_name: String,
    /// §25 `b0`: first of four bytes input at once.
    pub b0: i32,
    /// §25 `b1`.
    pub b1: i32,
    /// §25 `b2`.
    pub b2: i32,
    /// §25 `b3`.
    pub b3: i32,
    /// §30 `font_num[0..max_fonts]`: external font numbers.
    pub font_num: PArray<i32>,
    /// §30 `font_name[0..max_fonts]`: starting positions of font names.
    pub font_name: PArray<i32>,
    /// §30 `names[1..name_size]`: characters of names.
    pub names: PArray<i32>,
    /// §30 `font_check_sum`: check sums.
    pub font_check_sum: PArray<i32>,
    /// §30 `font_scaled_size`: scale factors.
    pub font_scaled_size: PArray<i32>,
    /// §30 `font_design_size`: design sizes.
    pub font_design_size: PArray<i32>,
    /// §30 `font_space`: boundary between "small" and "large" spaces.
    pub font_space: PArray<i32>,
    /// §30 `font_bc`: beginning characters in fonts.
    pub font_bc: PArray<i32>,
    /// §30 `font_ec`: ending characters in fonts.
    pub font_ec: PArray<i32>,
    /// §30 `width_base`: index into `width` table.
    pub width_base: PArray<i32>,
    /// §30 `width[0..max_widths]`: character widths, in DVI units.
    pub width: PArray<i32>,
    /// §30 `nf`: the number of known fonts.
    pub nf: i32,
    /// §30 `width_ptr`: the number of known character widths.
    pub width_ptr: i32,
    /// §33 `in_width[0..255]`: TFM width data in DVI units.
    pub in_width: PArray<i32>,
    /// §33 `tfm_check_sum`: check sum found in `tfm_file`.
    pub tfm_check_sum: i32,
    /// §33 `tfm_design_size`: design size found in `tfm_file`, DVI units.
    pub tfm_design_size: i32,
    /// §33 `tfm_conv`: DVI units per absolute TFM unit.
    pub tfm_conv: f64,
    /// §39 `pixel_width[0..max_widths]`: actual character widths, pixels.
    pub pixel_width: PArray<i32>,
    /// §39 `conv`: converts DVI units to pixels.
    pub conv: f64,
    /// §39 `true_conv`: converts unmagnified DVI units to pixels.
    pub true_conv: f64,
    /// §39 `numerator`: stated conversion ratio.
    pub numerator: i32,
    /// §39 `denominator`: stated conversion ratio.
    pub denominator: i32,
    /// §39 `mag`: magnification factor times 1000.
    pub mag: i32,
    /// §41 `out_mode`: controls the amount of output.
    pub out_mode: i32,
    /// §41 `max_pages`: at most this many pages will be printed.
    pub max_pages: i32,
    /// §41 `resolution`: pixels per inch.
    pub resolution: f64,
    /// §41 `new_mag`: if positive, overrides the postamble's magnification.
    pub new_mag: i32,
    /// §42 `start_count[0..9]`: count values to select starting page.
    pub start_count: PArray<i32>,
    /// §42 `start_there[0..9]`: is the `start_count` value relevant?
    pub start_there: PArray<bool>,
    /// §42 `start_vals`: the last count considered significant.
    pub start_vals: i32,
    /// §42 `count[0..9]`: the count values on the current page.
    pub count: PArray<i32>,
    /// §45 `buffer[0..terminal_line_length]`: a terminal line in ASCII.
    pub buffer: PArray<i32>,
    /// §45 `term_in`: the terminal, as an input file (standard input).
    pub term_in: TermIn,
    /// §45 `term_out`: the terminal, as an output file (standard error).
    pub term_out: Output,
    /// §48 `buf_ptr`: the number of characters read.
    pub buf_ptr: i32,
    /// §57 `in_postamble`: are we reading the postamble?
    pub in_postamble: bool,
    /// §64 `default_directory`: the standard font area.
    pub default_directory: String,
    /// §67 `text_ptr`: the number of characters in `text_buf`.
    pub text_ptr: i32,
    /// §67 `text_buf[1..line_length]`: saved characters.
    pub text_buf: PArray<i32>,
    /// §72 `h`: current horizontal position.
    pub h: i32,
    /// §72 `v`: current vertical position.
    pub v: i32,
    /// §72 `w`.
    pub w: i32,
    /// §72 `x`.
    pub x: i32,
    /// §72 `y`.
    pub y: i32,
    /// §72 `z`.
    pub z: i32,
    /// §72 `hh`: `h` in pixels.
    pub hh: i32,
    /// §72 `vv`: `v` in pixels.
    pub vv: i32,
    /// §72 `hstack[0..stack_size]`.
    pub hstack: PArray<i32>,
    /// §72 `vstack`.
    pub vstack: PArray<i32>,
    /// §72 `wstack`.
    pub wstack: PArray<i32>,
    /// §72 `xstack`.
    pub xstack: PArray<i32>,
    /// §72 `ystack`.
    pub ystack: PArray<i32>,
    /// §72 `zstack`.
    pub zstack: PArray<i32>,
    /// §72 `hhstack`: pushed down values in pixels.
    pub hhstack: PArray<i32>,
    /// §72 `vvstack`.
    pub vvstack: PArray<i32>,
    /// §73 `max_v`: `abs(v)` should probably not exceed this.
    pub max_v: i32,
    /// §73 `max_h`: `abs(h)` should probably not exceed this.
    pub max_h: i32,
    /// §73 `max_s`: the stack depth should not exceed this.
    pub max_s: i32,
    /// §73 `max_v_so_far`: the record high level of `abs(v)`.
    pub max_v_so_far: i32,
    /// §73 `max_h_so_far`.
    pub max_h_so_far: i32,
    /// §73 `max_s_so_far`.
    pub max_s_so_far: i32,
    /// §73 `total_pages`: the stated total number of pages.
    pub total_pages: i32,
    /// §73 `page_count`: the total number of pages seen so far.
    pub page_count: i32,
    /// §78 `s`: current stack size.
    pub s: i32,
    /// §78 `ss`: stack size to print.
    pub ss: i32,
    /// §78 `cur_font`: current internal font number.
    pub cur_font: i32,
    /// §78 `showing`: is the current command being translated in full?
    pub showing: bool,
    /// §97 `old_backpointer`: the previous `bop` command location.
    pub old_backpointer: i32,
    /// §97 `new_backpointer`: the current `bop` command location.
    pub new_backpointer: i32,
    /// §97 `started`: has the starting page been found?
    pub started: bool,
    /// §101 `post_loc`: byte location where the postamble begins.
    pub post_loc: i32,
    /// §101 `first_backpointer`: the pointer following `post`.
    pub first_backpointer: i32,
    /// §101 `start_loc`: byte location of the first page to process.
    pub start_loc: i32,
    /// §101 `after_pre`: byte location immediately following the preamble.
    pub after_pre: i32,
    /// §108 `k`: general purpose register.
    pub k: i32,
    /// §108 `m`.
    pub m: i32,
    /// §108 `n`.
    pub n: i32,
    /// §108 `p`.
    pub p: i32,
    /// §108 `q`.
    pub q: i32,
}

impl Globals {
    /// Allocates every array with its WEB bounds; values are set by
    /// `initialize` and `dialog`.
    /// Example: `Globals::new("trip.dvi").width.v.len()` -> 10001.
    pub fn new(dvi_name: &str) -> Self {
        let stack = || PArray::new(0, STACK_SIZE, 0);
        let fonts = || PArray::new(0, MAX_FONTS, 0);
        Globals {
            dvi_name: dvi_name.to_string(),
            output: Output::stdout(),
            xord: PArray::new(0, 255, 0),
            xchr: PArray::new(0, 255, b'?'),
            dvi_file: ByteFile::default(),
            tfm_file: ByteFile::default(),
            cur_loc: 0,
            cur_name: String::new(),
            b0: 0,
            b1: 0,
            b2: 0,
            b3: 0,
            font_num: fonts(),
            font_name: PArray::new(0, MAX_FONTS, 1),
            names: PArray::new(1, NAME_SIZE, 0),
            font_check_sum: fonts(),
            font_scaled_size: fonts(),
            font_design_size: fonts(),
            font_space: fonts(),
            font_bc: fonts(),
            font_ec: fonts(),
            width_base: fonts(),
            width: PArray::new(0, MAX_WIDTHS, 0),
            nf: 0,
            width_ptr: 0,
            in_width: PArray::new(0, 255, 0),
            tfm_check_sum: 0,
            tfm_design_size: 0,
            tfm_conv: 0.0,
            pixel_width: PArray::new(0, MAX_WIDTHS, 0),
            conv: 0.0,
            true_conv: 0.0,
            numerator: 0,
            denominator: 0,
            mag: 0,
            out_mode: 0,
            max_pages: 0,
            resolution: 0.0,
            new_mag: 0,
            start_count: PArray::new(0, 9, 0),
            start_there: PArray::new(0, 9, false),
            start_vals: 0,
            count: PArray::new(0, 9, 0),
            buffer: PArray::new(0, TERMINAL_LINE_LENGTH, 0),
            term_in: TermIn::default(),
            term_out: Output::stderr(),
            buf_ptr: 0,
            in_postamble: false,
            default_directory: String::new(),
            text_ptr: 0,
            text_buf: PArray::new(1, LINE_LENGTH, 0),
            h: 0,
            v: 0,
            w: 0,
            x: 0,
            y: 0,
            z: 0,
            hh: 0,
            vv: 0,
            hstack: stack(),
            vstack: stack(),
            wstack: stack(),
            xstack: stack(),
            ystack: stack(),
            zstack: stack(),
            hhstack: stack(),
            vvstack: stack(),
            max_v: 0,
            max_h: 0,
            max_s: 0,
            max_v_so_far: 0,
            max_h_so_far: 0,
            max_s_so_far: 0,
            total_pages: 0,
            page_count: 0,
            s: 0,
            ss: 0,
            cur_font: 0,
            showing: false,
            old_backpointer: 0,
            new_backpointer: 0,
            started: false,
            post_loc: 0,
            first_backpointer: 0,
            start_loc: 0,
            after_pre: 0,
            k: 0,
            m: 0,
            n: 0,
            p: 0,
            q: 0,
        }
    }

    /// §3 `print(#)`: `write(output, #)`.
    /// Example: `print("Font 0: ")`.
    pub fn print(&mut self, s: &str) {
        self.output.print(s);
    }

    /// §3 `print_ln(#)`: `write_ln(output, #)`.
    /// Example: `print_ln("Options selected:")`.
    pub fn print_ln(&mut self, s: &str) {
        self.output.print_ln(s);
    }

    /// §3 `initialize`: prints the banner and does every `Set initial
    /// values` fragment in WEB order (§11, §12, §31, §43, §58, §65, §68,
    /// §74, §98).
    /// Example: afterwards `out_mode=the_works`, `max_pages=1000000`.
    pub fn initialize(&mut self) {
        self.print_ln(BANNER);
        self.init_xchr_xord(); // §11, §12
        // §31
        self.nf = 0;
        self.width_ptr = 0;
        self.font_name[0] = 1;
        self.font_space[INVALID_FONT] = 0; // for out_space and out_vmove
        self.font_bc[INVALID_FONT] = 1;
        self.font_ec[INVALID_FONT] = 0;
        // §43
        self.out_mode = THE_WORKS;
        self.max_pages = 1000000;
        self.start_vals = 0;
        self.start_there[0] = false;
        self.in_postamble = false; // §58
        self.default_directory = super::fonts::DEFAULT_DIRECTORY_NAME.to_string(); // §65
        self.text_ptr = 0; // §68
        // §74
        self.max_v = 0o17777777777 - 99;
        self.max_h = 0o17777777777 - 99;
        self.max_s = STACK_SIZE + 1;
        self.max_v_so_far = 0;
        self.max_h_so_far = 0;
        self.max_s_so_far = 0;
        self.page_count = 0;
        // §98
        self.old_backpointer = -1;
        self.started = false;
    }
}
