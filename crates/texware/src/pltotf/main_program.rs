//! [11] The main program, pltotf.web §146–§147, and [12] the
//! system-dependent changes (§148): the file names come from the command
//! line and the TFM bytes are written to disk at the end.
//!
//! The other packaged procedures of §146 live with the code they hold:
//! `read_lig_kern`, `read_char_info`, `read_input` in `input_phase`,
//! `corr_and_check` in `check`.

use super::globals::Globals;

impl Globals {
    /// §146 `param_enter`: `Enter the parameter names` (§48).
    /// Example: afterwards `SLANT` is known.
    pub fn param_enter(&mut self) {
        self.enter_parameter_names();
    }

    /// §146 `name_enter`: enters all names and their equivalents (§47),
    /// then the parameter names.
    /// Example: afterwards `lookup` finds `CHARACTER`.
    pub fn name_enter(&mut self) {
        self.enter_all_names_except_parameters();
        self.param_enter();
    }

    /// §147 the main program: `initialize; name_enter; read_input;
    /// print_ln('.'); corr_and_check; Do the output`. §148: the TFM bytes
    /// collected by `out` are then written to `tfm_name`.
    /// Example: `pltotf_main("trip.pl", "trip.tfm")` writes trip.tfm.
    pub fn pltotf_main(&mut self) -> std::io::Result<()> {
        self.initialize();
        self.name_enter();
        self.read_input();
        self.print_ln(".");
        self.corr_and_check();
        self.do_the_output();
        self.output.flush();
        std::fs::write(&self.tfm_name, &self.tfm_file)
    }
}
