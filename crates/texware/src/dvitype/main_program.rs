//! [13] The main program, dvitype.web §107–§111, and [14] the
//! system-dependent changes (§112): the DVI file is named on the command
//! line, the options come from the dialog on standard input/error, and
//! `final_end` is reached by unwinding with `intro::JumpOut`.

use super::dvi_format::*;
use super::globals::Globals;
use super::options::THE_WORKS;
use crate::pascal_io::real;

impl Globals {
    /// §107 the main program: `initialize; dialog;` the preamble (§109),
    /// the postamble first if `out_mode=the_works` (§100, §102), then the
    /// pages (§111) and, otherwise, the postamble last. `jump_out` (§7)
    /// unwinds out of this function; the caller catches it at `final_end`.
    /// Example: trip.dvi with the trip options -> trip.typ on `output`.
    pub fn dvitype_main(&mut self) {
        self.initialize(); // get all variables initialized
        self.dialog(); // set up all the options
        self.process_the_preamble();
        if self.out_mode == THE_WORKS {
            // random_reading=true
            self.find_the_postamble();
            self.in_postamble = true;
            self.read_postamble();
            self.in_postamble = false;
            self.count_the_pages_and_move_to_the_starting_page();
        }
        self.skip_pages(false);
        if !self.in_postamble {
            self.translate_up_to_max_pages_pages();
        }
        if self.out_mode < THE_WORKS {
            if !self.in_postamble {
                self.skip_pages(true);
            }
            if self.signed_quad() != self.old_backpointer {
                let (at, old) = (self.cur_loc - 4, self.old_backpointer);
                self.print_ln(&format!("backpointer in byte {at} should be {old}!"));
            }
            self.read_postamble();
        }
        // final_end:
        self.output.flush();
    }

    /// §109 `Process the preamble` (with §110 `Compute the conversion
    /// factors`).
    /// Example: trip.dvi -> `' TeX output 1776.07.04:1200'`.
    fn process_the_preamble(&mut self) {
        self.open_dvi_file();
        self.p = self.get_byte(); // fetch the first byte
        if self.p != PRE {
            self.bad_dvi("First byte isn't start of preamble!");
        }
        self.p = self.get_byte(); // fetch the identification byte
        if self.p != ID_BYTE {
            self.print_ln(&format!("identification in byte 1 should be {ID_BYTE}!"));
        }
        self.compute_the_conversion_factors();
        self.p = self.get_byte(); // fetch the length of the introductory comment
        self.print("'");
        while self.p > 0 {
            self.p -= 1;
            let b = self.get_byte();
            let c = self.xchr[b];
            self.output.print_bytes(&[c]);
        }
        self.print_ln("'");
        self.after_pre = self.cur_loc;
    }

    /// §110 `Compute the conversion factors`: `tfm_conv`, `conv`,
    /// `true_conv` and `mag`.
    /// Example: resolution 72.27, `mag=2000` -> `conv=0.00003052` (8 places).
    fn compute_the_conversion_factors(&mut self) {
        self.numerator = self.signed_quad();
        self.denominator = self.signed_quad();
        if self.numerator <= 0 {
            let n = self.numerator;
            self.bad_dvi(&format!("numerator is {n}"));
        }
        if self.denominator <= 0 {
            let d = self.denominator;
            self.bad_dvi(&format!("denominator is {d}"));
        }
        let (num, den) = (self.numerator, self.denominator);
        self.print_ln(&format!("numerator/denominator={num}/{den}"));
        self.tfm_conv = (25400000.0 / num as f64) * (den as f64 / 473628672.0) / 16.0;
        self.conv = (num as f64 / 254000.0) * (self.resolution / den as f64);
        self.mag = self.signed_quad();
        if self.new_mag > 0 {
            self.mag = self.new_mag;
        } else if self.mag <= 0 {
            let m = self.mag;
            self.bad_dvi(&format!("magnification is {m}"));
        }
        self.true_conv = self.conv;
        self.conv = self.true_conv * (self.mag as f64 / 1000.0);
        let (m, c) = (self.mag, real(self.conv, 16, 8));
        self.print_ln(&format!("magnification={m}; {c} pixels per DVI unit"));
    }

    /// §111 `Translate up to max_pages pages`.
    /// Example: `42: beginning of page 0.0.0.0.11.0.0.0.0.0`.
    fn translate_up_to_max_pages_pages(&mut self) {
        while self.max_pages > 0 {
            self.max_pages -= 1;
            self.print_ln(" ");
            let at = self.cur_loc - 45;
            self.print(&format!("{at}: beginning of page "));
            for k in 0..=self.start_vals {
                self.k = k;
                let c = self.count[k];
                self.print(&format!("{c}"));
                if k < self.start_vals {
                    self.print(".");
                } else {
                    self.print_ln(" ");
                }
            }
            if !self.do_page() {
                self.bad_dvi("page ended unexpectedly");
            }
            self.scan_bop();
            if self.in_postamble {
                break; // goto done
            }
        }
    }
}
