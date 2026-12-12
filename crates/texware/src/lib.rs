//! texware: faithful pure-Rust ports of Knuth's TeXware programs that the
//! trip test of rtex needs (tripman.tex): `pltotf.web` (PLtoTF),
//! `tftopl.web` (TFtoPL) and `dvitype.web` (DVItype). They serve rtex's
//! trip test and cross-checks only; they are not part of gsdv. See
//! `README.md` for the conventions.

// WEB style: WEB names, Pascal integer arithmetic, `if` chains mirroring
// `case` statements and explicit index loops over Pascal arrays. Allowed
// crate-wide so the ports can follow the WEB text line by line.
#![allow(
    clippy::collapsible_if,
    clippy::collapsible_else_if,
    clippy::needless_range_loop,
    clippy::manual_range_contains,
    clippy::identity_op,
    clippy::comparison_chain,
    clippy::if_same_then_else,
    clippy::nonminimal_bool,
    clippy::assign_op_pattern,
    clippy::precedence
)]

pub mod dvitype;
pub mod parray;
pub mod pascal_io;
pub mod pltotf;
pub mod tftopl;
