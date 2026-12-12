//! [2] Font metric data, tftopl.web §6–§17: the TFM format description,
//! its tag and lig/kern constants, and the two files `tfm_file` (§6, §7)
//! and `pl_file` (§16, §17).
//!
//! System-dependent (§2, §100): the file names come from the command line
//! (`tftopl trip.tfm trip.pl`); the PL text is collected in memory and
//! written when the program ends, also after `goto final_end`.

use super::globals::Globals;
use crate::pascal_io::ByteFile;

/// §12 `no_tag`: vanilla character.
pub const NO_TAG: i32 = 0;
/// §12 `lig_tag`: character has a ligature/kerning program.
pub const LIG_TAG: i32 = 1;
/// §12 `list_tag`: character has a successor in a charlist.
pub const LIST_TAG: i32 = 2;
/// §12 `ext_tag`: character is extensible.
pub const EXT_TAG: i32 = 3;
/// §13 `stop_flag`: value indicating `STOP` in a lig/kern program.
pub const STOP_FLAG: i32 = 128;
/// §13 `kern_flag`: op code for a kern step.
pub const KERN_FLAG: i32 = 128;

impl Globals {
    /// §7 `reset(tfm_file)`: opens the TFM file named on the command line;
    /// a missing file stops the program, as a Pascal `reset` would.
    /// Example: `tfm_name = "trip.tfm"`.
    pub fn reset_tfm_file(&mut self) {
        match std::fs::read(&self.tfm_name) {
            Ok(data) => self.tfm_file = ByteFile::from_bytes(data),
            Err(e) => {
                self.output.flush();
                eprintln!("tftopl: cannot open {}: {e}", self.tfm_name);
                std::process::exit(1);
            }
        }
    }

    /// §17 `rewrite(pl_file)`: starts an empty PL file.
    /// Example: afterwards `pl_file.len()` -> 0.
    pub fn rewrite_pl_file(&mut self) {
        self.pl_file.clear();
    }
}
