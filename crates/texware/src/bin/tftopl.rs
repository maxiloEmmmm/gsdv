//! `tftopl`: the TFtoPL program of tftopl.web §99.
//!
//! Usage: `tftopl input.tfm output.pl`. Messages (banner, progress report
//! of character codes, errors) go to standard output, as `output` in WEB.

use texware::tftopl::globals::Globals;

/// Converts the TFM file named first into the PL file named second.
/// Example: `tftopl trip.tfm tmp.pl` -> tmp.pl, exit status 0.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        eprintln!("usage: tftopl input.tfm output.pl");
        std::process::exit(2);
    }
    let mut g = Globals::new(&args[0], &args[1]);
    if let Err(e) = g.tftopl_main() {
        eprintln!("tftopl: cannot write {}: {e}", args[1]);
        std::process::exit(1);
    }
}
