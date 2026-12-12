//! [7] The main program, tftopl.web §96–§99, and [8] the system-dependent
//! changes (§100): file names from the command line, the PL text written
//! at the end (also after `goto final_end`).

use super::globals::Globals;

impl Globals {
    /// §96 `organize`: reads and checks the TFM file (§20, §21, §23);
    /// `false` at its local `final_end`.
    /// Example: a one-byte file -> `false` with an apology.
    pub fn organize(&mut self) -> bool {
        self.read_the_whole_input_file().is_ok() && self.set_subfile_sizes().is_ok() && {
            self.compute_the_base_addresses();
            true
        }
    }

    /// §97 `do_simple_things`: the header (§48), the parameters (§58) and
    /// the `fix_word` checks (§62).
    /// Example: trip.tfm -> header lines and `FONTDIMEN`.
    pub fn do_simple_things(&mut self) {
        self.do_the_header();
        self.do_the_parameters();
        self.check_the_fix_word_entries();
    }

    /// §98 `do_characters`: §78.
    /// Example: trip.tfm -> 23 `CHARACTER` lists.
    pub fn do_characters(&mut self) {
        self.do_the_characters();
    }

    /// §99 the main program; §100: then the PL text goes to `pl_name`.
    /// Example: `tftopl trip.tfm tmp.pl` -> tmp.pl identical to trip.pl.
    pub fn tftopl_main(&mut self) -> std::io::Result<()> {
        self.initialize();
        if self.organize() {
            self.do_simple_things();
            if self.do_the_ligatures_and_kerns() {
                self.check_the_extensible_recipes();
                self.do_characters();
                self.print_ln(".");
                if self.level != 0 {
                    self.print_ln("This program isn't working!");
                }
                if !self.perfect {
                    self.out("(COMMENT THE TFM FILE WAS BAD, SO THE DATA HAS BEEN CHANGED!)");
                    self.out_byte(b'\n');
                }
            }
        }
        // final_end:
        self.output.flush();
        std::fs::write(&self.pl_name, &self.pl_file)
    }
}
