//! `rtex`: the INITEX program of tex.web §1332.
//!
//! Usage: `rtex [first line]`, e.g. `rtex story.tex` or
//! `rtex '\batchmode\input story'`. The words after `rtex` are joined with
//! blanks and used as the first input line (tex.web §37 allows a system to
//! take that line from the command line); without them TeX prompts `**`.

use rtex::globals::Globals;
use rtex::prelude::*;

/// Runs INITEX once and maps `history` to the process exit status
/// (`spotless`/`warning_issued` -> 0, otherwise 1).
/// Example: `rtex story.tex` with a clean run -> exit status 0.
fn main() {
    install_jump_out_hook();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command_line = if args.is_empty() {
        None
    } else {
        Some(args.join(" ").into_bytes())
    };
    let mut g = Globals::new();
    let history = g.tex_main(command_line);
    std::process::exit(if history <= WARNING_ISSUED { 0 } else { 1 });
}
