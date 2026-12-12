//! [30] Font metric data (tex.web §539–§582).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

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
    /// §560 `read_font_info` — `function read_font_info(u:pointer;nom,aire:str_number;s:scaled):internal_font_number;`
    pub fn read_font_info(&mut self, u: i32, nom: i32, aire: i32, s: i32) -> i32 {
        let _ = (u, nom, aire, s);
        self.unported(560)
    }

    /// §577 `scan_font_ident` — `procedure scan_font_ident;`
    pub fn scan_font_ident(&mut self) {
        self.unported(577)
    }

    /// §578 `find_font_dimen` — `procedure find_font_dimen(writing:boolean);`
    pub fn find_font_dimen(&mut self, writing: bool) {
        let _ = (writing,);
        self.unported(578)
    }

    /// §581 `char_warning` — `procedure char_warning(f:internal_font_number;c:eight_bits);`
    pub fn char_warning(&mut self, f: i32, c: i32) {
        let _ = (f, c);
        self.unported(581)
    }

    /// §582 `new_character` — `function new_character(f:internal_font_number;c:eight_bits):pointer;`
    pub fn new_character(&mut self, f: i32, c: i32) -> i32 {
        let _ = (f, c);
        self.unported(582)
    }
}
