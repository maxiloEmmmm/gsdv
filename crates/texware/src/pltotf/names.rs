//! [5] Scanning property names, pltotf.web §36–§49: the keyword
//! dictionary, its hash table, the `equiv` codes, and `get_name`.

use super::globals::Globals;
use super::scanning::ch;

/// §36 `max_name_index`: upper bound on the number of keywords.
pub const MAX_NAME_INDEX: i32 = 88;
/// §36 `max_letters`: upper bound on the total length of all keywords.
pub const MAX_LETTERS: i32 = 600;
/// §38 `longest_name`: length of `DEFAULTRULETHICKNESS`.
pub const LONGEST_NAME: i32 = 20;
/// §39 `hash_prime`: size of the keyword hash table.
pub const HASH_PRIME: i32 = 101;

/// §44 `comment_code`.
pub const COMMENT_CODE: i32 = 0;
/// §44 `check_sum_code`.
pub const CHECK_SUM_CODE: i32 = 1;
/// §44 `design_size_code`.
pub const DESIGN_SIZE_CODE: i32 = 2;
/// §44 `design_units_code`.
pub const DESIGN_UNITS_CODE: i32 = 3;
/// §44 `coding_scheme_code`.
pub const CODING_SCHEME_CODE: i32 = 4;
/// §44 `family_code`.
pub const FAMILY_CODE: i32 = 5;
/// §44 `face_code`.
pub const FACE_CODE: i32 = 6;
/// §44 `seven_bit_safe_flag_code`.
pub const SEVEN_BIT_SAFE_FLAG_CODE: i32 = 7;
/// §44 `header_code`.
pub const HEADER_CODE: i32 = 8;
/// §44 `font_dimen_code`.
pub const FONT_DIMEN_CODE: i32 = 9;
/// §44 `lig_table_code`.
pub const LIG_TABLE_CODE: i32 = 10;
/// §44 `boundary_char_code`.
pub const BOUNDARY_CHAR_CODE: i32 = 11;
/// §44 `character_code`.
pub const CHARACTER_CODE: i32 = 12;
/// §44 `parameter_code`.
pub const PARAMETER_CODE: i32 = 20;
/// §44 `char_info_code`.
pub const CHAR_INFO_CODE: i32 = 50;
/// §44 `width`: also the list head of widths in `memory` (§71).
pub const WIDTH: i32 = 1;
/// §44 `height`.
pub const HEIGHT: i32 = 2;
/// §44 `depth`.
pub const DEPTH: i32 = 3;
/// §44 `italic`.
pub const ITALIC: i32 = 4;
/// §44 `char_wd_code`.
pub const CHAR_WD_CODE: i32 = CHAR_INFO_CODE + WIDTH;
/// §44 `char_ht_code`.
pub const CHAR_HT_CODE: i32 = CHAR_INFO_CODE + HEIGHT;
/// §44 `char_dp_code`.
pub const CHAR_DP_CODE: i32 = CHAR_INFO_CODE + DEPTH;
/// §44 `char_ic_code`.
pub const CHAR_IC_CODE: i32 = CHAR_INFO_CODE + ITALIC;
/// §44 `next_larger_code`.
pub const NEXT_LARGER_CODE: i32 = 55;
/// §44 `var_char_code`.
pub const VAR_CHAR_CODE: i32 = 56;
/// §44 `label_code`.
pub const LABEL_CODE: i32 = 70;
/// §44 `stop_code`.
pub const STOP_CODE: i32 = 71;
/// §44 `skip_code`.
pub const SKIP_CODE: i32 = 72;
/// §44 `krn_code`.
pub const KRN_CODE: i32 = 73;
/// §44 `lig_code`.
pub const LIG_CODE: i32 = 74;

impl Globals {
    /// §42 `lookup`: finds `cur_name[1..name_length]` in the dictionary;
    /// sets `cur_hash` to where it is (or should be inserted) and `name_ptr`
    /// to its `start` index, or 0 if absent.
    /// Example: `cur_name="LIG"` -> `equiv[name_ptr]=lig_code`.
    pub fn lookup(&mut self) {
        // §43 Compute the hash code, cur_hash, for cur_name
        self.cur_hash = self.cur_name[1];
        for k in 2..=self.name_length {
            self.cur_hash = (self.cur_hash + self.cur_hash + self.cur_name[k]) % HASH_PRIME;
        }
        let mut not_found = true; // clumsy thing necessary to avoid goto
        while not_found {
            if self.cur_hash == 0 {
                self.cur_hash = HASH_PRIME - 1;
            } else {
                self.cur_hash -= 1;
            }
            if self.nhash[self.cur_hash] == 0 {
                not_found = false;
            } else {
                let j = self.start[self.nhash[self.cur_hash]];
                if self.start[self.nhash[self.cur_hash] + 1] == j + self.name_length {
                    not_found = false;
                    for k in 1..=self.name_length {
                        if self.dictionary[j + k - 1] != self.cur_name[k] {
                            not_found = true;
                        }
                    }
                }
            }
        }
        self.name_ptr = self.nhash[self.cur_hash];
    }

    /// §45 `enter_name(v)`: enters the keyword held in the last
    /// `name_length` positions of `cur_name` with equivalent `v`.
    /// Example: `cur_name[18..20]="LIG"`, `name_length=3` -> entered.
    pub fn enter_name(&mut self, v: i32) {
        for k in 1..=self.name_length {
            self.cur_name[k] = self.cur_name[k + LONGEST_NAME - self.name_length];
        }
        // now the name has been shifted into the correct position
        self.lookup(); // this sets cur_hash to the proper insertion place
        self.nhash[self.cur_hash] = self.start_ptr;
        self.equiv[self.start_ptr] = v;
        for k in 1..=self.name_length {
            self.dictionary[self.dict_ptr] = self.cur_name[k];
            self.dict_ptr += 1;
        }
        self.start_ptr += 1;
        self.start[self.start_ptr] = self.dict_ptr;
    }

    /// §46 `load3`…`load20` with `t1`…`t20` and `tail`: puts the letters
    /// of `name` into the last positions of `cur_name`, then `enter_name(v)`.
    /// Example: `load(b"STOP", stop_code)` is §47's
    /// `load4("S")("T")("O")("P")(stop_code)`.
    pub fn load(&mut self, name: &[u8], v: i32) {
        self.name_length = name.len() as i32;
        let first = LONGEST_NAME - self.name_length + 1;
        for (i, &b) in name.iter().enumerate() {
            self.cur_name[first + i as i32] = ch(b);
        }
        self.enter_name(v);
    }

    /// §47 `Enter all of the names and their equivalents, except the
    /// parameter names`.
    /// Example: afterwards `LIGTABLE` maps to `lig_table_code`.
    pub fn enter_all_names_except_parameters(&mut self) {
        self.equiv[0] = COMMENT_CODE; // this is used after unknown keywords
        self.load(b"CHECKSUM", CHECK_SUM_CODE);
        self.load(b"DESIGNSIZE", DESIGN_SIZE_CODE);
        self.load(b"DESIGNUNITS", DESIGN_UNITS_CODE);
        self.load(b"CODINGSCHEME", CODING_SCHEME_CODE);
        self.load(b"FAMILY", FAMILY_CODE);
        self.load(b"FACE", FACE_CODE);
        self.load(b"SEVENBITSAFEFLAG", SEVEN_BIT_SAFE_FLAG_CODE);
        self.load(b"HEADER", HEADER_CODE);
        self.load(b"FONTDIMEN", FONT_DIMEN_CODE);
        self.load(b"LIGTABLE", LIG_TABLE_CODE);
        self.load(b"BOUNDARYCHAR", BOUNDARY_CHAR_CODE);
        self.load(b"CHARACTER", CHARACTER_CODE);
        self.load(b"PARAMETER", PARAMETER_CODE);
        self.load(b"CHARWD", CHAR_WD_CODE);
        self.load(b"CHARHT", CHAR_HT_CODE);
        self.load(b"CHARDP", CHAR_DP_CODE);
        self.load(b"CHARIC", CHAR_IC_CODE);
        self.load(b"NEXTLARGER", NEXT_LARGER_CODE);
        self.load(b"VARCHAR", VAR_CHAR_CODE);
        self.load(b"TOP", VAR_CHAR_CODE + 1);
        self.load(b"MID", VAR_CHAR_CODE + 2);
        self.load(b"BOT", VAR_CHAR_CODE + 3);
        self.load(b"REP", VAR_CHAR_CODE + 4);
        self.load(b"EXT", VAR_CHAR_CODE + 4); // compatibility with older PL format
        self.load(b"COMMENT", COMMENT_CODE);
        self.load(b"LABEL", LABEL_CODE);
        self.load(b"STOP", STOP_CODE);
        self.load(b"SKIP", SKIP_CODE);
        self.load(b"KRN", KRN_CODE);
        self.load(b"LIG", LIG_CODE);
        self.load(b"/LIG", LIG_CODE + 2);
        self.load(b"/LIG>", LIG_CODE + 6);
        self.load(b"LIG/", LIG_CODE + 1);
        self.load(b"LIG/>", LIG_CODE + 5);
        self.load(b"/LIG/", LIG_CODE + 3);
        self.load(b"/LIG/>", LIG_CODE + 7);
        self.load(b"/LIG/>>", LIG_CODE + 11);
    }

    /// §48 `Enter the parameter names`.
    /// Example: afterwards `QUAD` maps to `parameter_code+6`.
    pub fn enter_parameter_names(&mut self) {
        self.load(b"SLANT", PARAMETER_CODE + 1);
        self.load(b"SPACE", PARAMETER_CODE + 2);
        self.load(b"STRETCH", PARAMETER_CODE + 3);
        self.load(b"SHRINK", PARAMETER_CODE + 4);
        self.load(b"XHEIGHT", PARAMETER_CODE + 5);
        self.load(b"QUAD", PARAMETER_CODE + 6);
        self.load(b"EXTRASPACE", PARAMETER_CODE + 7);
        self.load(b"NUM1", PARAMETER_CODE + 8);
        self.load(b"NUM2", PARAMETER_CODE + 9);
        self.load(b"NUM3", PARAMETER_CODE + 10);
        self.load(b"DENOM1", PARAMETER_CODE + 11);
        self.load(b"DENOM2", PARAMETER_CODE + 12);
        self.load(b"SUP1", PARAMETER_CODE + 13);
        self.load(b"SUP2", PARAMETER_CODE + 14);
        self.load(b"SUP3", PARAMETER_CODE + 15);
        self.load(b"SUB1", PARAMETER_CODE + 16);
        self.load(b"SUB2", PARAMETER_CODE + 17);
        self.load(b"SUPDROP", PARAMETER_CODE + 18);
        self.load(b"SUBDROP", PARAMETER_CODE + 19);
        self.load(b"DELIM1", PARAMETER_CODE + 20);
        self.load(b"DELIM2", PARAMETER_CODE + 21);
        self.load(b"AXISHEIGHT", PARAMETER_CODE + 22);
        self.load(b"DEFAULTRULETHICKNESS", PARAMETER_CODE + 8);
        self.load(b"BIGOPSPACING1", PARAMETER_CODE + 9);
        self.load(b"BIGOPSPACING2", PARAMETER_CODE + 10);
        self.load(b"BIGOPSPACING3", PARAMETER_CODE + 11);
        self.load(b"BIGOPSPACING4", PARAMETER_CODE + 12);
        self.load(b"BIGOPSPACING5", PARAMETER_CODE + 13);
    }

    /// §49 `get_name`: after a `(`, scans the keyword and sets `cur_code`
    /// to its equivalent (`comment_code` with an error if unknown).
    /// Example: `(CHARWD R 2)` -> `cur_code=char_wd_code`, `level+1`.
    pub fn get_name(&mut self) {
        self.loc += 1;
        self.level += 1; // pass the left parenthesis
        self.cur_char = ch(b' ');
        while self.cur_char == ch(b' ') {
            self.get_next();
        }
        if self.cur_char > ch(b')') || self.cur_char < ch(b'(') {
            self.loc -= 1; // back up one character
        }
        self.name_length = 0;
        self.get_keyword_char(); // prepare to scan the name
        while self.cur_char != ch(b' ') {
            if self.name_length == LONGEST_NAME {
                self.cur_name[1] = ch(b'X'); // force error
            } else {
                self.name_length += 1;
            }
            self.cur_name[self.name_length] = self.cur_char;
            self.get_keyword_char();
        }
        self.lookup();
        if self.name_ptr == 0 {
            self.err_print("Sorry, I don't know that property name");
        }
        self.cur_code = self.equiv[self.name_ptr];
    }
}
