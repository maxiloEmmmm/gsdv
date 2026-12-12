//! [1] Introduction, pltotf.web §1–§4: the banner and the capacity
//! constants of `@<Constants in the outer block@>`.

/// §1 `banner`: printed when the program starts.
pub const BANNER: &str = "This is PLtoTF, Version 3.6";

/// §3 `buf_size`: length of lines displayed in error messages.
pub const BUF_SIZE: i32 = 60;
/// §3 `max_header_bytes`: four times the maximum number of header words.
pub const MAX_HEADER_BYTES: i32 = 100;
/// §3 `max_param_words`: the maximum number of `FONTDIMEN` parameters.
pub const MAX_PARAM_WORDS: i32 = 30;
/// §3 `max_lig_steps`: maximum length of the ligature program.
pub const MAX_LIG_STEPS: i32 = 5000;
/// §3 `max_kerns`: the maximum number of distinct kern values.
pub const MAX_KERNS: i32 = 500;
/// §3 `hash_size`: size of the ligature-pair hash (§118), a prime.
pub const HASH_SIZE: i32 = 5003;
