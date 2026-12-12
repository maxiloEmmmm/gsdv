//! [1] Introduction (tex.web §1–§16): the compile-time "constants".
//!
//! tex.web keeps every capacity parameter as a Pascal compile-time
//! constant (§11) or macro (§12); rtex keeps them as Rust `const`s so the
//! WEB constant expressions (`mem_top-13`, `hash_base+hash_size` ...)
//! stay compile-time arithmetic. Two value sets exist, selected by a single
//! switch, the cargo feature `trip`:
//!
//! * default: the values printed in tex.web §11/§12;
//! * `trip`: tex.web values overridden as tripman.tex step 2 prescribes
//!   (`mem_min=mem_bot=1`, `mem_top=mem_max=3000`, `error_line=64`,
//!   `half_error_line=32`, `max_print_line=72`).
//!
//! A cargo feature is the single source because the values size arrays
//! and feed other constants; a runtime parameter would turn every
//! dependent `const` into a field.

/// §2 (etex.ch) `eTeX_version=2`: the value of `\eTeXversion`.
pub const ETEX_VERSION: i32 = 2;
/// §2 (etex.ch) `eTeX_revision==".6"`: the text of `\eTeXrevision`.
pub const ETEX_REVISION: &str = ".6";
/// §2 (etex.ch) `eTeX_version_string=='-2.6'`: current e-TeX version.
pub const ETEX_VERSION_STRING: &str = "-2.6";
/// §2 `banner` (etex.ch: `banner==eTeX_banner`): printed when the program
/// starts. tex.web §2 and etex.ch reserve `TeX`/`e-TeX` for systems that
/// pass the (e)trip test, hence `rtex`; the version carries e-TeX's
/// `eTeX_version_string`.
pub const BANNER: &str = "This is rtex, Version 3.141592653-2.6";
/// §2 (etex.ch) `TeXXeT_code=0`: the TeX--XeT feature is optional; its
/// state variable is `eTeX_state(TeXXeT_code)`.
pub const TEXXET_CODE: i32 = 0;
/// §2 (etex.ch) `eTeX_states=1`: number of e-TeX state variables in `eqtb`.
pub const ETEX_STATES: i32 = 1;

/// §11 `mem_max`: greatest index in TeX's internal `mem` array.
#[cfg(not(feature = "trip"))]
pub const MEM_MAX: i32 = 30000;
/// §11 `mem_max` (tripman: 3000).
#[cfg(feature = "trip")]
pub const MEM_MAX: i32 = 3000;
/// §11 `mem_min`: smallest index in TeX's internal `mem` array.
#[cfg(not(feature = "trip"))]
pub const MEM_MIN: i32 = 0;
/// §11 `mem_min` (tripman: 1).
#[cfg(feature = "trip")]
pub const MEM_MIN: i32 = 1;
/// §11 `buf_size`: maximum number of characters simultaneously present in
/// current lines of open files and in control sequences between
/// `\csname` and `\endcsname`.
pub const BUF_SIZE: i32 = 500;
/// §11 `error_line`: width of context lines on terminal error messages.
#[cfg(not(feature = "trip"))]
pub const ERROR_LINE: i32 = 72;
/// §11 `error_line` (tripman: 64).
#[cfg(feature = "trip")]
pub const ERROR_LINE: i32 = 64;
/// §11 `half_error_line`: width of first lines of contexts in terminal
/// error messages.
#[cfg(not(feature = "trip"))]
pub const HALF_ERROR_LINE: i32 = 42;
/// §11 `half_error_line` (tripman: 32).
#[cfg(feature = "trip")]
pub const HALF_ERROR_LINE: i32 = 32;
/// §11 `max_print_line`: width of longest text lines output.
#[cfg(not(feature = "trip"))]
pub const MAX_PRINT_LINE: i32 = 79;
/// §11 `max_print_line` (tripman: 72).
#[cfg(feature = "trip")]
pub const MAX_PRINT_LINE: i32 = 72;
/// §11 `stack_size`: maximum number of simultaneous input sources.
pub const STACK_SIZE: i32 = 200;
/// §11 `max_in_open`: maximum number of input files and error insertions
/// that can be going on simultaneously.
pub const MAX_IN_OPEN: i32 = 6;
/// §11 `font_max`: maximum internal font number.
pub const FONT_MAX: i32 = 75;
/// §11 `font_mem_size`: number of words of `font_info` for all fonts.
pub const FONT_MEM_SIZE: i32 = 20000;
/// §11 `param_size`: maximum number of simultaneous macro parameters.
pub const PARAM_SIZE: i32 = 60;
/// §11 `nest_size`: maximum number of semantic levels simultaneously active.
pub const NEST_SIZE: i32 = 40;
/// §11 `max_strings`: maximum number of strings.
pub const MAX_STRINGS: i32 = 3000;
/// §11 `string_vacancies`: the minimum number of characters that should be
/// available for the user's control sequences and font names.
pub const STRING_VACANCIES: i32 = 8000;
/// §11 `pool_size`: maximum number of characters in strings.
pub const POOL_SIZE: i32 = 32000;
/// §11 `save_size`: space for saving values outside of current group.
pub const SAVE_SIZE: i32 = 600;
/// §11 `trie_size`: space for hyphenation patterns.
pub const TRIE_SIZE: i32 = 8000;
/// §11 `trie_op_size`: space for "opcodes" in the hyphenation patterns.
pub const TRIE_OP_SIZE: i32 = 500;
/// §11 `dvi_buf_size`: size of the output buffer; must be a multiple of 8.
pub const DVI_BUF_SIZE: i32 = 800;
/// §11 `file_name_size`: file names shouldn't be longer than this.
pub const FILE_NAME_SIZE: i32 = 40;

/// §12 `mem_bot`: smallest index in the `mem` array dumped by INITEX.
#[cfg(not(feature = "trip"))]
pub const MEM_BOT: i32 = 0;
/// §12 `mem_bot` (tripman: 1).
#[cfg(feature = "trip")]
pub const MEM_BOT: i32 = 1;
/// §12 `mem_top`: largest index in the `mem` array dumped by INITEX.
#[cfg(not(feature = "trip"))]
pub const MEM_TOP: i32 = 30000;
/// §12 `mem_top` (tripman: 3000).
#[cfg(feature = "trip")]
pub const MEM_TOP: i32 = 3000;
/// §12 `font_base`: smallest internal font number.
pub const FONT_BASE: i32 = 0;
/// §12 `hash_size`: maximum number of control sequences.
pub const HASH_SIZE: i32 = 2100;
/// §12 `hash_prime`: a prime number equal to about 85% of `hash_size`.
pub const HASH_PRIME: i32 = 1777;
/// §12 `hyph_size`: another prime; the number of `\hyphenation` exceptions.
pub const HYPH_SIZE: i32 = 307;

/// §16 `empty`: symbolic name for a null constant.
pub const EMPTY: i32 = 0;
