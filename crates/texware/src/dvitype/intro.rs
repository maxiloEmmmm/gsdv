//! [1] Introduction, dvitype.web §1–§7: the banner, `random_reading`,
//! the capacity constants, and `jump_out` with `abort`/`bad_dvi`.

use super::globals::Globals;

/// §1 `banner`: printed when the program starts.
pub const BANNER: &str = "This is DVItype, Version 3.6";

/// §2 `random_reading`: should we skip around in the file? (Yes: Unix
/// files allow `set_pos`.)
pub const RANDOM_READING: bool = true;

/// §5 `max_fonts`: maximum number of distinct fonts per DVI file.
pub const MAX_FONTS: i32 = 100;
/// §5 `max_widths`: maximum number of different characters among all fonts.
pub const MAX_WIDTHS: i32 = 10000;
/// §5 `line_length`: bracketed lines of output will be at most this long.
pub const LINE_LENGTH: i32 = 79;
/// §5 `terminal_line_length`: maximum characters in a terminal line.
pub const TERMINAL_LINE_LENGTH: i32 = 150;
/// §5 `stack_size`: DVI files shouldn't `push` beyond this depth.
pub const STACK_SIZE: i32 = 100;
/// §5 `name_size`: total length of all font file names.
pub const NAME_SIZE: i32 = 1000;
/// §5 `name_length`: a file name shouldn't be longer than this.
pub const NAME_LENGTH: i32 = 50;

/// §4 the label `final_end`, reached by `jump_out` (§7): the payload of the
/// unwinding that `dvitype_main`'s caller catches.
/// Example: `bad_dvi("ID byte is 3")` unwinds with `JumpOut`.
#[derive(Debug)]
pub struct JumpOut;

impl Globals {
    /// §7 `jump_out`: `goto final_end`, the only non-local `goto`. The
    /// `output` is flushed and the stack unwound with a [`JumpOut`]
    /// payload.
    /// Example: called from deep inside `do_page` -> the program ends.
    pub fn jump_out(&mut self) -> ! {
        self.output.flush();
        std::panic::panic_any(JumpOut)
    }

    /// §7 `abort(#)`: prints `' ',#` and jumps out.
    /// Example: `abort("starting page number could not be found!")`.
    pub fn abort(&mut self, msg: &str) -> ! {
        self.print(" ");
        self.print(msg);
        self.jump_out()
    }

    /// §7 `bad_dvi(#)`: `abort('Bad DVI file: ',#,'!')`.
    /// Example: `bad_dvi("the file ended prematurely")`.
    pub fn bad_dvi(&mut self, msg: &str) -> ! {
        self.abort(&format!("Bad DVI file: {msg}!"))
    }
}

/// Installs a panic hook that stays silent for [`JumpOut`] (a normal end
/// of the program at `final_end`) and reports any other panic as usual.
/// Example: `install_jump_out_hook()` at the start of `main`.
pub fn install_jump_out_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if info.payload().downcast_ref::<JumpOut>().is_none() {
            default(info);
        }
    }));
}
