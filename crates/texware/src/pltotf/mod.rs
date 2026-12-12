//! PLtoTF: a faithful port of Knuth's `pltotf.web` (Version 3.6, January
//! 2014), one module per WEB part, every procedure a method on
//! [`globals::Globals`].
//!
//! | Module | pltotf.web part | Sections |
//! |---|---|---|
//! | `intro` | [1] Introduction | §1–§4 |
//! | `pl_format` | [2] Property list description of font metric data | §5–§16 |
//! | `input` | [3] Basic input routines | §17–§29 |
//! | `scanning` | [4] Basic scanning routines | §30–§35 |
//! | `names` | [5] Scanning property names | §36–§49 |
//! | `numeric` | [6] Scanning numeric data | §50–§66 |
//! | `store` | [7] Storing the property values | §67–§80 |
//! | `input_phase` | [8] The input phase | §81–§108 |
//! | `check` | [9] The checking and massaging phase | §109–§126 |
//! | `output` | [10] The output phase | §127–§145 |
//! | `main_program` | [11] The main program, [12] System-dependent changes | §146–§148 |
//! | `globals` | all `Globals in the outer block`, `initialize` (§2) | — |

pub mod check;
pub mod globals;
pub mod input;
pub mod input_phase;
pub mod intro;
pub mod main_program;
pub mod names;
pub mod numeric;
pub mod output;
pub mod pl_format;
pub mod scanning;
pub mod store;
