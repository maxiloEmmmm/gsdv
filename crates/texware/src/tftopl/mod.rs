//! TFtoPL: a faithful port of Knuth's `tftopl.web` (Version 3.3, January
//! 2014), one module per WEB part, every procedure a method on
//! [`globals::Globals`]. tripman.tex step 1 uses it to check PLtoTF:
//! `trip.pl` -> PLtoTF -> TFtoPL must give `trip.pl` back.
//!
//! | Module | tftopl.web part | Sections |
//! |---|---|---|
//! | `intro` | [1] Introduction | §1–§5 |
//! | `tfm_format` | [2] Font metric data | §6–§17 |
//! | `unpacked` | [3] Unpacked representation | §18–§25 |
//! | `output_subs` | [4] Basic output subroutines | §26–§43 |
//! | `doing_it` | [5] Doing it | §44–§87 |
//! | `lig_loops` | [6] Checking for ligature loops | §88–§95 |
//! | `main_program` | [7] The main program, [8] System-dependent changes | §96–§100 |
//! | `globals` | all `Globals in the outer block`, `initialize` (§2) | — |

pub mod doing_it;
pub mod globals;
pub mod intro;
pub mod lig_loops;
pub mod main_program;
pub mod output_subs;
pub mod tfm_format;
pub mod unpacked;
