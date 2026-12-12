//! [2] Property list description of font metric data, pltotf.web §5–§16.
//!
//! The chapter documents the PL language; its code is the two files:
//! `pl_file` (§5, opened by `reset` in §6) and `tfm_file` (§15, opened by
//! `rewrite` in §16). System-dependent (§2, §148): the file names come from
//! the command line (`pltotf trip.pl trip.tfm`), and the TFM bytes are
//! collected in memory and written when the program ends (§147).

use super::globals::Globals;
use crate::pascal_io::TextFile;

impl Globals {
    /// §6 `reset(pl_file)`: opens the PL file named on the command line.
    /// A missing file stops the program, as a Pascal `reset` would.
    /// Example: `pl_name = "trip.pl"` -> `pl_file` at line 1 of trip.pl.
    pub fn reset_pl_file(&mut self) {
        match TextFile::open(&self.pl_name) {
            Ok(f) => self.pl_file = f,
            Err(e) => {
                self.output.flush();
                eprintln!("pltotf: cannot open {}: {e}", self.pl_name);
                std::process::exit(1);
            }
        }
    }

    /// §16 `rewrite(tfm_file)`: starts an empty TFM file.
    /// Example: after `rewrite_tfm_file()`, `tfm_file.len()` -> `0`.
    pub fn rewrite_tfm_file(&mut self) {
        self.tfm_file.clear();
    }
}
