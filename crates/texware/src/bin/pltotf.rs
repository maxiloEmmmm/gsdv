//! `pltotf`: the PLtoTF program of pltotf.web §147.
//!
//! Usage: `pltotf input.pl output.tfm`. Messages (banner, progress report
//! of character codes, errors) go to standard output, as `output` in WEB.

use texware::pltotf::globals::Globals;

/// Converts the PL file named first into the TFM file named second.
/// Example: `pltotf trip.pl trip.tfm` -> trip.tfm, exit status 0.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        eprintln!("usage: pltotf input.pl output.tfm");
        std::process::exit(2);
    }
    let mut g = Globals::new(&args[0], &args[1]);
    if let Err(e) = g.pltotf_main() {
        eprintln!("pltotf: cannot write {}: {e}", args[1]);
        std::process::exit(1);
    }
}
