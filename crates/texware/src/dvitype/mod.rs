//! DVItype: a faithful port of Knuth's `dvitype.web` (Version 3.6,
//! December 1995), one module per WEB part, every procedure a method on
//! [`globals::Globals`].
//!
//! | Module | dvitype.web part | Sections |
//! |---|---|---|
//! | `intro` | [1] Introduction | §1–§7 |
//! | `chars` | [2] The character set | §8–§12 |
//! | `dvi_format` | [3] Device-independent file format | §13–§20 |
//! | `binary_input` | [4] Input from binary files | §21–§28 |
//! | `font_info` | [5] Reading the font information | §29–§40 |
//! | `options` | [6] Optional modes of output | §41–§56 |
//! | `fonts` | [7] Defining fonts | §57–§66 |
//! | `low_output` | [8] Low level output routines | §67–§70 |
//! | `translate` | [9] Translation to symbolic form | §71–§94 |
//! | `skip` | [10] Skipping pages | §95–§99 |
//! | `backpointers` | [11] Using the backpointers | §100–§102 |
//! | `postamble` | [12] Reading the postamble | §103–§106 |
//! | `main_program` | [13] The main program, [14] System-dependent changes | §107–§112 |
//! | `globals` | all `Globals in the outer block`, `initialize` (§3) | — |

pub mod backpointers;
pub mod binary_input;
pub mod chars;
pub mod dvi_format;
pub mod font_info;
pub mod fonts;
pub mod globals;
pub mod intro;
pub mod low_output;
pub mod main_program;
pub mod options;
pub mod postamble;
pub mod skip;
pub mod translate;
