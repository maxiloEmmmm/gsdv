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
