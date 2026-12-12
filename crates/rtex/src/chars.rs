//! [2] The character set (tex.web §17–§24).

#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §19 `first_text_char`: ordinal number of the smallest element of `text_char`
pub const FIRST_TEXT_CHAR: i32 = 0;
/// §19 `last_text_char`: ordinal number of the largest element of `text_char`
pub const LAST_TEXT_CHAR: i32 = 255;
/// §22 `carriage_return`: ASCII code used at end of line
pub const CARRIAGE_RETURN: i32 = 0o15;
/// §22 `invalid_code`: ASCII code that many systems prohibit in text files
pub const INVALID_CODE: i32 = 0o177;
/// §22 `null_code`: ASCII code that might disappear
pub const NULL_CODE: i32 = 0o0;
