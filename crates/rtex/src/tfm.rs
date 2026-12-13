//! [30] Font metric data (tex.web §539–§582).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &["", ".tfm", "TeXfonts/"];

/// §544 `ext_tag`: character is extensible
pub const EXT_TAG: i32 = 3;
/// §544 `lig_tag`: character has a ligature/kerning program
pub const LIG_TAG: i32 = 1;
/// §544 `list_tag`: character has a successor in a charlist
pub const LIST_TAG: i32 = 2;
/// §544 `no_tag`: vanilla character
pub const NO_TAG: i32 = 0;
/// §545 `kern_flag`: op code for a kern step
pub const KERN_FLAG: i32 = 128;
/// §545 `stop_flag`: value indicating `.{STOP}' in a lig/kern program
pub const STOP_FLAG: i32 = 128;
/// §547 `extra_space_code`.
pub const EXTRA_SPACE_CODE: i32 = 7;
/// §547 `quad_code`.
pub const QUAD_CODE: i32 = 6;
/// §547 `slant_code`.
pub const SLANT_CODE: i32 = 1;
/// §547 `space_code`.
pub const SPACE_CODE: i32 = 2;
/// §547 `space_shrink_code`.
pub const SPACE_SHRINK_CODE: i32 = 4;
/// §547 `space_stretch_code`.
pub const SPACE_STRETCH_CODE: i32 = 3;
/// §547 `x_height_code`.
pub const X_HEIGHT_CODE: i32 = 5;
/// §549 `non_address`: a spurious `bchar_label`
pub const NON_ADDRESS: i32 = 0;
/// §549 `non_char`: a `halfword` code that can't match a real character
pub const NON_CHAR: i32 = 256;
/// §557 `kern_base_offset`.
pub const KERN_BASE_OFFSET: i32 = 256 * (128 + MIN_QUARTERWORD);

/// §545 `skip_byte(#)==#.b0`: first byte of a `lig_kern_command`.
/// Example: `skip_byte(qqqq(128,0,0,0)) -> 128` (`stop_flag`).
#[inline]
pub fn skip_byte(i: FourQuarters) -> i32 {
    i.b0()
}
/// §545 `next_char(#)==#.b1`: the character this step applies to.
/// Example: `next_char(qqqq(0,105,0,0)) -> 105`.
#[inline]
pub fn next_char(i: FourQuarters) -> i32 {
    i.b1()
}
/// §545 `op_byte(#)==#.b2`: ligature op code, or `>=kern_flag` for a kern.
/// Example: `op_byte(qqqq(0,0,128,3)) -> 128`.
#[inline]
pub fn op_byte(i: FourQuarters) -> i32 {
    i.b2()
}
/// §545 `rem_byte(#)==#.b3`: remainder byte of a `char_info_word` or a
/// `lig_kern_command`. Example: `rem_byte(qqqq(0,0,0,7)) -> 7`.
#[inline]
pub fn rem_byte(i: FourQuarters) -> i32 {
    i.b3()
}
/// §546 `ext_top(#)==#.b0`: `top` piece in an extensible recipe.
/// Example: `ext_top(qqqq(1,2,3,4)) -> 1`.
#[inline]
pub fn ext_top(q: FourQuarters) -> i32 {
    q.b0()
}
/// §546 `ext_mid(#)==#.b1`: `mid` piece in an extensible recipe.
/// Example: `ext_mid(qqqq(1,2,3,4)) -> 2`.
#[inline]
pub fn ext_mid(q: FourQuarters) -> i32 {
    q.b1()
}
/// §546 `ext_bot(#)==#.b2`: `bot` piece in an extensible recipe.
/// Example: `ext_bot(qqqq(1,2,3,4)) -> 3`.
#[inline]
pub fn ext_bot(q: FourQuarters) -> i32 {
    q.b2()
}
/// §546 `ext_rep(#)==#.b3`: `rep` piece in an extensible recipe.
/// Example: `ext_rep(qqqq(1,2,3,4)) -> 4`.
#[inline]
pub fn ext_rep(q: FourQuarters) -> i32 {
    q.b3()
}
/// §554 `char_exists(#)==(#.b0>min_quarterword)`: a nonzero `width_index`.
/// Example: `char_exists(null_character) -> false`.
#[inline]
pub fn char_exists(ci: FourQuarters) -> bool {
    ci.b0() > MIN_QUARTERWORD
}
/// §554 `height_depth(#)==qo(#.b1)`: `height_index*16+depth_index`.
/// Example: `height_depth(qqqq(1,0x23,0,0)) -> 0x23`.
#[inline]
pub fn height_depth(ci: FourQuarters) -> i32 {
    qo(ci.b1())
}
/// §554 `char_tag(#)==((qo(#.b2)) mod 4)`: `no_tag`..`ext_tag`.
/// Example: `char_tag(qqqq(1,0,5,0)) -> 1` (`lig_tag`).
#[inline]
pub fn char_tag(ci: FourQuarters) -> i32 {
    qo(ci.b2()) % 4
}

/// §554, §557, §558 font-access macros over `font_info`.
impl Globals {
    /// §554 `char_info(f)(c)==font_info[char_base[f]+c].qqqq`.
    /// `c` already includes `min_quarterword` (callers write `qi(c)`).
    /// Example: `char_info(null_font, qi(65))` on an unloaded font -> a word of `font_info`.
    #[inline]
    pub fn char_info(&self, f: i32, c: i32) -> FourQuarters {
        self.font_info[self.char_base[f] + c]
    }
    /// §554 `char_width(f)(ci)==font_info[width_base[f]+ci.b0].sc`.
    /// Example: `char_width(f, char_info(f, qi(65)))` -> width of `A` in sp.
    #[inline]
    pub fn char_width(&self, f: i32, ci: FourQuarters) -> i32 {
        self.font_info[self.width_base[f] + ci.b0()].sc()
    }
    /// §554 `char_italic(f)(ci)==font_info[italic_base[f]+(qo(ci.b2)) div 4].sc`.
    /// Example: an upright letter -> `0`.
    #[inline]
    pub fn char_italic(&self, f: i32, ci: FourQuarters) -> i32 {
        self.font_info[self.italic_base[f] + qo(ci.b2()) / 4].sc()
    }
    /// §554 `char_height(f)(hd)==font_info[height_base[f]+(hd) div 16].sc`.
    /// Example: `char_height(f, height_depth(ci))` -> height in sp.
    #[inline]
    pub fn char_height(&self, f: i32, hd: i32) -> i32 {
        self.font_info[self.height_base[f] + hd / 16].sc()
    }
    /// §554 `char_depth(f)(hd)==font_info[depth_base[f]+(hd) mod 16].sc`.
    /// Example: `char_depth(f, height_depth(ci))` -> depth in sp.
    #[inline]
    pub fn char_depth(&self, f: i32, hd: i32) -> i32 {
        self.font_info[self.depth_base[f] + hd % 16].sc()
    }
    /// §557 `char_kern(f)(i)==font_info[kern_base[f]+256*op_byte(i)+rem_byte(i)].sc`.
    /// Example: kern step `qqqq(0,c,128,0)` -> `kern[0]` of font `f`.
    #[inline]
    pub fn char_kern(&self, f: i32, i: FourQuarters) -> i32 {
        self.font_info[self.kern_base[f] + 256 * op_byte(i) + rem_byte(i)].sc()
    }
    /// §557 `lig_kern_start(f)(ci)==lig_kern_base[f]+rem_byte(ci)`: the
    /// `font_info` index where the lig/kern program of `ci` begins.
    /// Example: `rem_byte(ci)=3` -> `lig_kern_base[f]+3`.
    #[inline]
    pub fn lig_kern_start(&self, f: i32, ci: FourQuarters) -> i32 {
        self.lig_kern_base[f] + rem_byte(ci)
    }
    /// §557 `lig_kern_restart(f)(i)==lig_kern_base[f]+256*op_byte(i)+rem_byte(i)+32768-kern_base_offset`:
    /// the `font_info` index a first instruction with `skip_byte(i)>stop_flag` jumps to.
    /// Example: `op_byte=1, rem_byte=2` -> `lig_kern_base[f]+258`.
    #[inline]
    pub fn lig_kern_restart(&self, f: i32, i: FourQuarters) -> i32 {
        self.lig_kern_base[f] + 256 * op_byte(i) + rem_byte(i) + 32768 - KERN_BASE_OFFSET
    }
    /// §558 `param(n)(f)==font_info[n+param_base[f]].sc`: font parameter `n`.
    /// Example: `param(QUAD_CODE, f)` -> one em of font `f`.
    #[inline]
    pub fn param(&self, n: i32, f: i32) -> i32 {
        self.font_info[n + self.param_base[f]].sc()
    }
    /// §558 `slant==param(slant_code)`: slant to the right, per unit distance upward.
    /// Example: an upright font -> `0`.
    #[inline]
    pub fn slant(&self, f: i32) -> i32 {
        self.param(SLANT_CODE, f)
    }
    /// §558 `space==param(space_code)`: normal space between words.
    /// Example: cmr10 -> `218453` (3.33333pt).
    #[inline]
    pub fn space(&self, f: i32) -> i32 {
        self.param(SPACE_CODE, f)
    }
    /// §558 `space_stretch==param(space_stretch_code)`: stretch between words.
    /// Example: cmr10 -> `109226` (1.66666pt).
    #[inline]
    pub fn space_stretch(&self, f: i32) -> i32 {
        self.param(SPACE_STRETCH_CODE, f)
    }
    /// §558 `space_shrink==param(space_shrink_code)`: shrink between words.
    /// Example: cmr10 -> `72818` (1.11111pt).
    #[inline]
    pub fn space_shrink(&self, f: i32) -> i32 {
        self.param(SPACE_SHRINK_CODE, f)
    }
    /// §558 `x_height==param(x_height_code)`: one ex.
    /// Example: cmr10 -> `282168` (4.30554pt).
    #[inline]
    pub fn x_height(&self, f: i32) -> i32 {
        self.param(X_HEIGHT_CODE, f)
    }
    /// §558 `quad==param(quad_code)`: one em.
    /// Example: cmr10 -> `655361` (10.00002pt).
    #[inline]
    pub fn quad(&self, f: i32) -> i32 {
        self.param(QUAD_CODE, f)
    }
    /// §558 `extra_space==param(extra_space_code)`: additional space at end of sentence.
    /// Example: cmr10 -> `72818` (1.11111pt).
    #[inline]
    pub fn extra_space(&self, f: i32) -> i32 {
        self.param(EXTRA_SPACE_CODE, f)
    }
}

impl Globals {
    /// §561 `start_font_error_message`: the common opening of the font
    /// error messages of §561 and §567 (a WEB macro, inlined in tex.web).
    /// Example: `u=\tenrm`, `nom="cmr10"`, `s=-1000` -> `! Font \tenrm=cmr10`.
    fn start_font_error_message(&mut self, u: i32, nom: i32, aire: i32, s: i32) {
        self.print_err("Font ");
        self.sprint_cs(u);
        self.print_char(b'=' as i32);
        self.print_file_name(nom, aire, self.s(""));
        if s >= 0 {
            self.print(" at ");
            self.print_scaled(s);
            self.print("pt");
        } else if s != -1000 {
            self.print(" scaled ");
            self.print_int(-s);
        }
    }

    /// §560 `read_font_info`: input a TFM file for user font identifier
    /// `u`, file `nom`/`aire`, at size `s` (`s<0`: scaled by `-s/1000`).
    /// Returns the new internal font number, or `null_font` after an error
    /// (§561 bad TFM, §567 no room). Includes §562–§576.
    /// Example: `read_font_info(\tenrm, "cmr10", "", -1000)` -> `font_ptr+1`.
    pub fn read_font_info(&mut self, u: i32, nom: i32, aire: i32, s: i32) -> i32 {
        let mut g: i32 = NULL_FONT; // the number to return
        let mut file_opened: bool; // was `tfm_file` successfully opened?
        let mut lf: i32; // sizes of subfiles
        let mut lh: i32;
        let mut bc: i32;
        let mut ec: i32;
        let mut nw: i32;
        let mut nh: i32;
        let mut nd: i32;
        let mut ni: i32;
        let mut nl: i32;
        let mut nk: i32;
        let mut ne: i32;
        let mut np: i32;
        let mut a: i32; // byte variables
        let mut b: i32;
        let mut c: i32;
        let mut d: i32;
        let mut qw: FourQuarters = MemoryWord(0); // accumulators
        let mut sw: i32;
        let mut z: i32; // the design size or the "at" size
        let mut alpha: i32; // auxiliary quantities for fixed-point multiplication
        let beta: i32;
        // `'read` ends with `true` at `bad_tfm` (`abort`) and with `false` at `done`.
        let bad_tfm: bool = 'read: {
            // §564 fget / fbyte / read_sixteen / store_four_quarters
            macro_rules! fget {
                () => {
                    self.tfm_file.get()
                };
            }
            macro_rules! fbyte {
                () => {
                    self.tfm_file.cur()
                };
            }
            macro_rules! read_sixteen {
                ($x:ident) => {
                    $x = fbyte!();
                    if $x > 127 {
                        break 'read true;
                    }
                    fget!();
                    $x = $x * 0o400 + fbyte!();
                };
            }
            macro_rules! store_four_quarters {
                ($t:expr) => {
                    fget!();
                    a = fbyte!();
                    qw.set_b0(qi(a));
                    fget!();
                    b = fbyte!();
                    qw.set_b1(qi(b));
                    fget!();
                    c = fbyte!();
                    qw.set_b2(qi(c));
                    fget!();
                    d = fbyte!();
                    qw.set_b3(qi(d));
                    $t = qw;
                };
            }
            // §571 store_scaled
            macro_rules! store_scaled {
                ($t:expr) => {
                    fget!();
                    a = fbyte!();
                    fget!();
                    b = fbyte!();
                    fget!();
                    c = fbyte!();
                    fget!();
                    d = fbyte!();
                    sw = (((((d * z) / 0o400) + (c * z)) / 0o400) + (b * z)) / beta;
                    if a == 0 {
                        $t.set_sc(sw);
                    } else if a == 255 {
                        $t.set_sc(sw - alpha);
                    } else {
                        break 'read true;
                    }
                };
            }
            // §570 check_byte_range
            macro_rules! check_byte_range {
                ($x:expr) => {
                    if ($x < bc) || ($x > ec) {
                        break 'read true;
                    }
                };
            }

            // §563 Open `tfm_file` for input
            file_opened = false;
            if aire == self.s("") {
                self.pack_file_name(nom, self.s("TeXfonts/"), self.s(".tfm"));
            } else {
                self.pack_file_name(nom, aire, self.s(".tfm"));
            }
            if !self.fs.b_open_in(
                &mut self.tfm_file,
                &file_path(&self.name_of_file, self.name_length),
            ) {
                break 'read true;
            }
            file_opened = true;

            // §565 Read the TFM size fields
            read_sixteen!(lf);
            fget!();
            read_sixteen!(lh);
            fget!();
            read_sixteen!(bc);
            fget!();
            read_sixteen!(ec);
            if (bc > ec + 1) || (ec > 255) {
                break 'read true;
            }
            if bc > 255 {
                // `bc=256` and `ec=255`
                bc = 1;
                ec = 0;
            }
            fget!();
            read_sixteen!(nw);
            fget!();
            read_sixteen!(nh);
            fget!();
            read_sixteen!(nd);
            fget!();
            read_sixteen!(ni);
            fget!();
            read_sixteen!(nl);
            fget!();
            read_sixteen!(nk);
            fget!();
            read_sixteen!(ne);
            fget!();
            read_sixteen!(np);
            if lf != 6 + lh + (ec - bc + 1) + nw + nh + nd + ni + nl + nk + ne + np {
                break 'read true;
            }
            if (nw == 0) || (nh == 0) || (nd == 0) || (ni == 0) {
                break 'read true;
            }

            // §566 Use size fields to allocate font information
            lf = lf - 6 - lh; // `lf` words should be loaded into `font_info`
            if np < 7 {
                lf = lf + 7 - np; // at least seven parameters will appear
            }
            if (self.font_ptr == FONT_MAX) || (self.fmem_ptr + lf > FONT_MEM_SIZE) {
                // §567 Apologize for not loading the font, goto done
                self.start_font_error_message(u, nom, aire, s);
                self.print(" not loaded: Not enough room left");
                self.help(&[
                    "I'm afraid I won't be able to make use of this font,",
                    "because my memory for character-size data is too small.",
                    "If you're really stuck, ask a wizard to enlarge me.",
                    "Or maybe try `I\\font<same font id>=<name of loaded font>'.",
                ]);
                self.error();
                break 'read false;
            }
            let f = self.font_ptr + 1; // the new font's number
            self.char_base[f] = self.fmem_ptr - bc;
            self.width_base[f] = self.char_base[f] + ec + 1;
            self.height_base[f] = self.width_base[f] + nw;
            self.depth_base[f] = self.height_base[f] + nh;
            self.italic_base[f] = self.depth_base[f] + nd;
            self.lig_kern_base[f] = self.italic_base[f] + ni;
            self.kern_base[f] = self.lig_kern_base[f] + nl - KERN_BASE_OFFSET;
            self.exten_base[f] = self.kern_base[f] + KERN_BASE_OFFSET + nk;
            self.param_base[f] = self.exten_base[f] + ne;

            // §568 Read the TFM header
            if lh < 2 {
                break 'read true;
            }
            store_four_quarters!(self.font_check[f]);
            fget!();
            read_sixteen!(z); // this rejects a negative design size
            fget!();
            z = z * 0o400 + fbyte!();
            fget!();
            z = (z * 0o20) + (fbyte!() / 0o20);
            if z < UNITY {
                break 'read true;
            }
            while lh > 2 {
                fget!();
                fget!();
                fget!();
                fget!();
                lh -= 1; // ignore the rest of the header
            }
            self.font_dsize[f] = z;
            if s != -1000 {
                if s >= 0 {
                    z = s;
                } else {
                    z = self.xn_over_d(z, -s, 1000);
                }
            }
            self.font_size[f] = z;

            // §569 Read character data
            for k in self.fmem_ptr..=self.width_base[f] - 1 {
                store_four_quarters!(self.font_info[k]);
                if (a >= nw) || (b / 0o20 >= nh) || (b % 0o20 >= nd) || (c / 4 >= ni) {
                    break 'read true;
                }
                match c % 4 {
                    LIG_TAG => {
                        if d >= nl {
                            break 'read true;
                        }
                    }
                    EXT_TAG => {
                        if d >= ne {
                            break 'read true;
                        }
                    }
                    LIST_TAG => {
                        // §570 Check for charlist cycle
                        check_byte_range!(d);
                        // `current_character_being_worked_on == k+bc-fmem_ptr`
                        'not_found: {
                            while d < k + bc - self.fmem_ptr {
                                qw = self.char_info(f, d);
                                // N.B.: not `qi(d)`, since `char_base[f]` hasn't been adjusted yet
                                if char_tag(qw) != LIST_TAG {
                                    break 'not_found;
                                }
                                d = qo(rem_byte(qw)); // next character on the list
                            }
                            if d == k + bc - self.fmem_ptr {
                                break 'read true; // yes, there's a cycle
                            }
                        }
                    }
                    _ => {} // `no_tag`
                }
            }

            // §571 Read box dimensions
            // §572 Replace `z` by `z'` and compute alpha, beta
            alpha = 16;
            while z >= 0o40000000 {
                z /= 2;
                alpha += alpha;
            }
            beta = 256 / alpha;
            alpha *= z;
            for k in self.width_base[f]..=self.lig_kern_base[f] - 1 {
                store_scaled!(self.font_info[k]);
            }
            if self.font_info[self.width_base[f]].sc() != 0 {
                break 'read true; // width[0] must be zero
            }
            if self.font_info[self.height_base[f]].sc() != 0 {
                break 'read true; // height[0] must be zero
            }
            if self.font_info[self.depth_base[f]].sc() != 0 {
                break 'read true; // depth[0] must be zero
            }
            if self.font_info[self.italic_base[f]].sc() != 0 {
                break 'read true; // italic[0] must be zero
            }

            // §573 check_existence
            macro_rules! check_existence {
                ($x:expr) => {
                    check_byte_range!($x);
                    qw = self.char_info(f, $x); // N.B.: not `qi(#)`
                    if !char_exists(qw) {
                        break 'read true;
                    }
                };
            }

            // §573 Read ligature/kern program
            let mut bch_label: i32 = 0o77777; // left boundary start location, or infinity
            let mut bchar: i32 = 256; // boundary character, or 256
            if nl > 0 {
                for k in self.lig_kern_base[f]..=self.kern_base[f] + KERN_BASE_OFFSET - 1 {
                    store_four_quarters!(self.font_info[k]);
                    if a > 128 {
                        if 256 * c + d >= nl {
                            break 'read true;
                        }
                        if a == 255 {
                            if k == self.lig_kern_base[f] {
                                bchar = b;
                            }
                        }
                    } else {
                        if b != bchar {
                            check_existence!(b);
                        }
                        if c < 128 {
                            check_existence!(d); // check ligature
                        } else if 256 * (c - 128) + d >= nk {
                            break 'read true; // check kern
                        }
                        if a < 128 {
                            if k - self.lig_kern_base[f] + a + 1 >= nl {
                                break 'read true;
                            }
                        }
                    }
                }
                if a == 255 {
                    bch_label = 256 * c + d;
                }
            }
            for k in self.kern_base[f] + KERN_BASE_OFFSET..=self.exten_base[f] - 1 {
                store_scaled!(self.font_info[k]);
            }

            // §574 Read extensible character recipes
            for k in self.exten_base[f]..=self.param_base[f] - 1 {
                store_four_quarters!(self.font_info[k]);
                if a != 0 {
                    check_existence!(a);
                }
                if b != 0 {
                    check_existence!(b);
                }
                if c != 0 {
                    check_existence!(c);
                }
                check_existence!(d);
            }

            // §575 Read font parameters
            for k in 1..=np {
                if k == 1 {
                    // the `slant` parameter is a pure number
                    fget!();
                    sw = fbyte!();
                    if sw > 127 {
                        sw -= 256;
                    }
                    fget!();
                    sw = sw * 0o400 + fbyte!();
                    fget!();
                    sw = sw * 0o400 + fbyte!();
                    fget!();
                    let pb = self.param_base[f];
                    self.font_info[pb].set_sc((sw * 0o20) + (fbyte!() / 0o20));
                } else {
                    store_scaled!(self.font_info[self.param_base[f] + k - 1]);
                }
            }
            if self.tfm_file.eof() {
                break 'read true;
            }
            for k in np + 1..=7 {
                let pb = self.param_base[f];
                self.font_info[pb + k - 1].set_sc(0);
            }

            // §576 Make final adjustments and goto done
            if np >= 7 {
                self.font_params[f] = np;
            } else {
                self.font_params[f] = 7;
            }
            self.hyphen_char[f] = self.default_hyphen_char();
            self.skew_char[f] = self.default_skew_char();
            if bch_label < nl {
                self.bchar_label[f] = bch_label + self.lig_kern_base[f];
            } else {
                self.bchar_label[f] = NON_ADDRESS;
            }
            self.font_bchar[f] = qi(bchar);
            self.font_false_bchar[f] = qi(bchar);
            if bchar <= ec {
                if bchar >= bc {
                    qw = self.char_info(f, bchar); // N.B.: not `qi(bchar)`
                    if char_exists(qw) {
                        self.font_false_bchar[f] = NON_CHAR;
                    }
                }
            }
            self.font_name[f] = nom;
            self.font_area[f] = aire;
            self.font_bc[f] = bc;
            self.font_ec[f] = ec;
            self.font_glue[f] = NULL;
            // `adjust(#)==#[f]:=qo(#[f])`: correct for the excess `min_quarterword`
            self.char_base[f] = qo(self.char_base[f]);
            self.width_base[f] = qo(self.width_base[f]);
            self.lig_kern_base[f] = qo(self.lig_kern_base[f]);
            self.kern_base[f] = qo(self.kern_base[f]);
            self.exten_base[f] = qo(self.exten_base[f]);
            self.param_base[f] -= 1;
            self.fmem_ptr += lf;
            self.font_ptr = f;
            g = f;
            break 'read false;
        };
        if bad_tfm {
            // §561 Report that the font won't be loaded
            self.start_font_error_message(u, nom, aire, s);
            if file_opened {
                self.print(" not loadable: Bad metric (TFM) file");
            } else {
                self.print(" not loadable: Metric (TFM) file not found");
            }
            self.help(&[
                "I wasn't able to read the size data for this font,",
                "so I will ignore the font specification.",
                "[Wizards can fix TFM files using TFtoPL/PLtoTF.]",
                "You might try inserting a different font spec;",
                "e.g., type `I\\font<same font id>=<substitute font name>'.",
            ]);
            self.error();
        }
        // done:
        if file_opened {
            self.fs.b_close(&mut self.tfm_file);
        }
        g
    }

    /// §577 `scan_font_ident`: sets `cur_val` to the internal font number
    /// named by the next token (`\font`, a font identifier, or a family
    /// member such as `\textfont3`); `null_font` after an error.
    /// Example: input `\tenrm` (font 1) -> `cur_val=1`.
    pub fn scan_font_ident(&mut self) {
        let f: i32;
        // §406 Get the next non-blank non-call token
        loop {
            self.get_x_token();
            if self.cur_cmd != SPACER {
                break;
            }
        }
        if self.cur_cmd == DEF_FONT {
            f = self.cur_font();
        } else if self.cur_cmd == SET_FONT {
            f = self.cur_chr;
        } else if self.cur_cmd == DEF_FAMILY {
            let m = self.cur_chr;
            self.scan_four_bit_int();
            f = self.equiv(m + self.cur_val);
        } else {
            self.print_err("Missing font identifier");
            self.help(&[
                "I was looking for a control sequence whose",
                "current meaning has been defined by \\font.",
            ]);
            self.back_error();
            f = NULL_FONT;
        }
        self.cur_val = f;
    }

    /// §578 `find_font_dimen`: implements `\fontdimen n f`; sets
    /// `cur_val` to the `font_info` location of parameter `n` of `f`
    /// (`fmem_ptr` after an error). `writing` is true if the caller will
    /// change the value; then the font's cached interword glue is dropped.
    /// Example: `\fontdimen2\tenrm` -> `cur_val=param_base[f]+2`.
    pub fn find_font_dimen(&mut self, writing: bool) {
        self.scan_int();
        let n = self.cur_val; // the parameter number
        self.scan_font_ident();
        let f = self.cur_val;
        if n <= 0 {
            self.cur_val = self.fmem_ptr;
        } else {
            if writing
                && (n <= SPACE_SHRINK_CODE)
                && (n >= SPACE_CODE)
                && (self.font_glue[f] != NULL)
            {
                self.delete_glue_ref(self.font_glue[f]);
                self.font_glue[f] = NULL;
            }
            if n > self.font_params[f] {
                if f < self.font_ptr {
                    self.cur_val = self.fmem_ptr;
                } else {
                    // §580 Increase the number of parameters in the last font
                    loop {
                        if self.fmem_ptr == FONT_MEM_SIZE {
                            self.overflow("font memory", FONT_MEM_SIZE);
                        }
                        let fp = self.fmem_ptr;
                        self.font_info[fp].set_sc(0);
                        self.fmem_ptr += 1;
                        self.font_params[f] += 1;
                        if n == self.font_params[f] {
                            break;
                        }
                    }
                    self.cur_val = self.fmem_ptr - 1; // this equals `param_base[f]+font_params[f]`
                }
            } else {
                self.cur_val = n + self.param_base[f];
            }
        }
        // §579 Issue an error message if `cur_val=fmem_ptr`
        if self.cur_val == self.fmem_ptr {
            self.print_err("Font ");
            self.print_esc(self.font_id_text(f));
            self.print(" has only ");
            self.print_int(self.font_params[f]);
            self.print(" fontdimen parameters");
            self.help(&[
                "To increase the number of font parameters, you must",
                "use \\fontdimen immediately after the \\font is loaded.",
            ]);
            self.error();
        }
    }

    /// §581 `char_warning`: reports a missing character `c` of font `f`
    /// in the log when `\tracinglostchars>0`.
    /// Example: `char_warning(f, 200)` -> `Missing character: There is no ^^c8 in font cmr10!`.
    /// (etex.ch) In extended mode `\tracinglostchars>1` also shows it on
    /// the terminal.
    pub fn char_warning(&mut self, f: i32, c: i32) {
        if self.tracing_lost_chars() > 0 {
            let old_setting = self.tracing_online(); // saved value of tracing_online
            if self.etex_ex() && self.tracing_lost_chars() > 1 {
                self.set_tracing_online(1);
            }
            self.begin_diagnostic();
            self.print_nl("Missing character: There is no ");
            self.print(c); // `print_ASCII == print` (§68)
            self.print(" in font ");
            self.slow_print(self.font_name[f]);
            self.print_char(b'!' as i32);
            self.end_diagnostic(false);
            self.set_tracing_online(old_setting);
        }
    }

    /// §582 `new_character`: a new `char_node` for character `c` of font
    /// `f`, or `null` (after `char_warning`) if the font lacks it.
    /// Example: `new_character(cmr10, 65)` -> node with `font=cmr10`, `character=65`.
    pub fn new_character(&mut self, f: i32, c: i32) -> i32 {
        if self.font_bc[f] <= c {
            if self.font_ec[f] >= c {
                if char_exists(self.char_info(f, qi(c))) {
                    let p = self.get_avail();
                    self.set_font(p, f);
                    self.set_character(p, qi(c));
                    return p;
                }
            }
        }
        self.char_warning(f, c);
        NULL
    }
}
