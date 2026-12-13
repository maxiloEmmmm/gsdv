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

/// §11 `mem_max`: greatest index in TeX's internal `mem` array. tex.web:
/// 30000. rtex: 5000000, TeX Live's `main_memory`; LaTeX with expl3,
/// amsmath and mathtools keeps its macros (token lists) in `mem`, far
/// beyond plain TeX's 30000 words.
#[cfg(not(feature = "trip"))]
pub const MEM_MAX: i32 = 5_000_000;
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
/// `\csname` and `\endcsname`. tex.web: 500. rtex: 200000, TeX Live's
/// value; expl3 builds long `\csname`s and `\scantokens` lines.
#[cfg(not(feature = "trip"))]
pub const BUF_SIZE: i32 = 200_000;
/// §11 `buf_size` (tex.web: 500).
#[cfg(feature = "trip")]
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
/// tex.web: 200. rtex: 10000, TeX Live's value; expl3's expansion-only
/// loops stack many token lists at once.
#[cfg(not(feature = "trip"))]
pub const STACK_SIZE: i32 = 10_000;
/// §11 `stack_size` (tex.web: 200).
#[cfg(feature = "trip")]
pub const STACK_SIZE: i32 = 200;
/// §11 `max_in_open`: maximum number of input files and error insertions
/// that can be going on simultaneously. tex.web: 6. rtex: 15, TeX Live's
/// value; a document, its class and nested packages (`mathtools` ->
/// `amsmath` -> `amstext` -> `amsgen`, then `.fd` files) go deeper than 6.
#[cfg(not(feature = "trip"))]
pub const MAX_IN_OPEN: i32 = 15;
/// §11 `max_in_open` (tex.web: 6).
#[cfg(feature = "trip")]
pub const MAX_IN_OPEN: i32 = 6;
/// §11 `font_max`: maximum internal font number. tex.web: 75. rtex:
/// 9000, TeX Live's value (texmf.cnf `font_max = 9000`, which web2c's
/// tex.ch allows up to `font_base+max_font_max`; "ok to exceed
/// `max_quarterword`": a `char_node`'s `font` field is stored in 16
/// bits, `packed.rs`). LaTeX loads every math family in three sizes, and
/// a long document (TikZ nodes, many sizes) goes past 255 fonts.
#[cfg(not(feature = "trip"))]
pub const FONT_MAX: i32 = 9000;
/// §11 `font_max` (tex.web: 75).
#[cfg(feature = "trip")]
pub const FONT_MAX: i32 = 75;
/// §11 (web2c tex.ch) `max_font_max`: maximum number of internal fonts,
/// which sizes the frozen font identifiers in `eqtb` (§222
/// `undefined_control_sequence=frozen_null_font+max_font_max+1`). TeX
/// Live: 9000.
#[cfg(not(feature = "trip"))]
pub const MAX_FONT_MAX: i32 = 9000;
/// §11 `max_font_max` (trip: 256, so that §222's layout is tex.web's
/// `undefined_control_sequence=frozen_null_font+257`).
#[cfg(feature = "trip")]
pub const MAX_FONT_MAX: i32 = 256;
/// §11 `font_mem_size`: number of words of `font_info` for all fonts.
/// tex.web: 20000 (for 75 fonts). rtex: 8000000, TeX Live's value;
/// expl3 keeps its integer arrays (`intarray`) in `\fontdimen`s of
/// dummy fonts, which take 469252 words in latex.fmt alone.
#[cfg(not(feature = "trip"))]
pub const FONT_MEM_SIZE: i32 = 8_000_000;
/// §11 `font_mem_size` (tex.web: 20000).
#[cfg(feature = "trip")]
pub const FONT_MEM_SIZE: i32 = 20000;
/// §11 `param_size`: maximum number of simultaneous macro parameters.
/// tex.web: 60. rtex: 10000, TeX Live's value (nested expl3 macros).
#[cfg(not(feature = "trip"))]
pub const PARAM_SIZE: i32 = 10_000;
/// §11 `param_size` (tex.web: 60).
#[cfg(feature = "trip")]
pub const PARAM_SIZE: i32 = 60;
/// §11 `nest_size`: maximum number of semantic levels simultaneously
/// active. tex.web: 40. rtex: 500, TeX Live's value.
#[cfg(not(feature = "trip"))]
pub const NEST_SIZE: i32 = 500;
/// §11 `nest_size` (tex.web: 40).
#[cfg(feature = "trip")]
pub const NEST_SIZE: i32 = 40;
/// §11 `max_strings`: maximum number of strings. tex.web: 3000. rtex:
/// 500000, TeX Live's value; every control sequence name of LaTeX and
/// expl3 is a string.
#[cfg(not(feature = "trip"))]
pub const MAX_STRINGS: i32 = 500_000;
/// §11 `max_strings` (tex.web: 3000).
#[cfg(feature = "trip")]
pub const MAX_STRINGS: i32 = 3000;
/// §11 `string_vacancies`: the minimum number of characters that should be
/// available for the user's control sequences and font names.
pub const STRING_VACANCIES: i32 = 8000;
/// §11 `pool_size`: maximum number of characters in strings. tex.web:
/// 32000. rtex: 6250000, TeX Live's value (the names of LaTeX's and
/// expl3's control sequences).
#[cfg(not(feature = "trip"))]
pub const POOL_SIZE: i32 = 6_250_000;
/// §11 `pool_size` (tex.web: 32000).
#[cfg(feature = "trip")]
pub const POOL_SIZE: i32 = 32000;
/// §11 `save_size`: space for saving values outside of current group.
/// tex.web: 600. rtex: 100000, TeX Live's value; expl3 makes many local
/// assignments inside groups.
#[cfg(not(feature = "trip"))]
pub const SAVE_SIZE: i32 = 100_000;
/// §11 `save_size` (tex.web: 600).
#[cfg(feature = "trip")]
pub const SAVE_SIZE: i32 = 600;
/// §11 `trie_size`: space for hyphenation patterns.
pub const TRIE_SIZE: i32 = 8000;
/// §11 `trie_op_size`: space for "opcodes" in the hyphenation patterns.
pub const TRIE_OP_SIZE: i32 = 500;
/// §11 `dvi_buf_size`: size of the output buffer; must be a multiple of 8.
pub const DVI_BUF_SIZE: i32 = 800;
/// §11 `file_name_size`: file names shouldn't be longer than this.
/// tex.web: 40. rtex: `maxint`, TeX Live's value (web2c's tex.ch: file
/// names have no arbitrary maximum length; `name_of_file` is allocated
/// for each name, §519/§523). PGF's file names reach 43 characters
/// (`pgfmathfunctions.integerarithmetics.code.tex`).
#[cfg(not(feature = "trip"))]
pub const FILE_NAME_SIZE: i32 = i32::MAX;
/// §11 `file_name_size` (tex.web: 40).
#[cfg(feature = "trip")]
pub const FILE_NAME_SIZE: i32 = 40;

/// §12 `mem_bot`: smallest index in the `mem` array dumped by INITEX.
#[cfg(not(feature = "trip"))]
pub const MEM_BOT: i32 = 0;
/// §12 `mem_bot` (tripman: 1).
#[cfg(feature = "trip")]
pub const MEM_BOT: i32 = 1;
/// §12 `mem_top`: largest index in the `mem` array dumped by INITEX.
/// tex.web: 30000. rtex: 5000000 (= `mem_max`, as INITEX requires, §111).
#[cfg(not(feature = "trip"))]
pub const MEM_TOP: i32 = 5_000_000;
/// §12 `mem_top` (tripman: 3000).
#[cfg(feature = "trip")]
pub const MEM_TOP: i32 = 3000;
/// §12 `font_base`: smallest internal font number.
pub const FONT_BASE: i32 = 0;
/// §12 `hash_size`: maximum number of control sequences. tex.web: 2100.
/// rtex: 100000; latex.fmt defines 17686 multiletter control sequences
/// and a document with the corpus packages 20906, so 100000 leaves room
/// for more packages (TeX Live: 15000+600000).
#[cfg(not(feature = "trip"))]
pub const HASH_SIZE: i32 = 100_000;
/// §12 `hash_size` (tex.web: 2100).
#[cfg(feature = "trip")]
pub const HASH_SIZE: i32 = 2100;
/// §12 `hash_prime`: a prime number equal to about 85% of `hash_size`.
/// tex.web: 1777. rtex: 84991, the largest prime below 85% of 100000.
#[cfg(not(feature = "trip"))]
pub const HASH_PRIME: i32 = 84_991;
/// §12 `hash_prime` (tex.web: 1777).
#[cfg(feature = "trip")]
pub const HASH_PRIME: i32 = 1777;
/// §12 `hyph_size`: another prime; the number of `\hyphenation` exceptions.
pub const HYPH_SIZE: i32 = 307;

/// §16 `empty`: symbolic name for a null constant.
pub const EMPTY: i32 = 0;
