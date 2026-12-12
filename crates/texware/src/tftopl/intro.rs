//! [1] Introduction, tftopl.web §1–§5: the banner and the capacity
//! constants.

/// §1 `banner`: printed when the program starts.
pub const BANNER: &str = "This is TFtoPL, Version 3.3";

/// §4 `tfm_size`: maximum length of `tfm` data, in bytes.
pub const TFM_SIZE: i32 = 30000;
/// §4 `lig_size`: maximum length of `lig_kern` program, in words.
pub const LIG_SIZE: i32 = 5000;
/// §4 `hash_size`: size of the ligature-pair hash (§89), a prime.
pub const HASH_SIZE: i32 = 5003;
