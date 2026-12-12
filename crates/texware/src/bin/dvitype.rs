//! `dvitype`: the DVItype program of dvitype.web §107.
//!
//! Usage: `dvitype file.dvi`, answering the dialog of §50 on standard input
//! (the prompts go to standard error, the listing to standard output). For
//! the trip test (tripman.tex step 6):
//! `printf '2\n*.*.*.*.*.*.*.*.*.*\n\n7227/100\n\n' | dvitype trip.dvi > trip.typ`.

use std::panic::{AssertUnwindSafe, catch_unwind};
use texware::dvitype::globals::Globals;
use texware::dvitype::intro::{JumpOut, install_jump_out_hook};

/// Runs DVItype on the DVI file named on the command line. Exit status 0
/// at the normal end, 1 after `jump_out` (§7) stopped it at `final_end`.
/// Example: `dvitype trip.dvi < answers` -> the listing, exit status 0.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 1 {
        eprintln!("usage: dvitype file.dvi");
        std::process::exit(2);
    }
    install_jump_out_hook();
    let mut g = Globals::new(&args[0]);
    match catch_unwind(AssertUnwindSafe(|| g.dvitype_main())) {
        Ok(()) => {}
        Err(payload) if payload.downcast_ref::<JumpOut>().is_some() => {
            g.output.print_ln("");
            g.output.flush();
            std::process::exit(1);
        }
        Err(payload) => std::panic::resume_unwind(payload),
    }
}
