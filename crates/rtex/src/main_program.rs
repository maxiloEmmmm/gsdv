//! [51] The main program (tex.web §1330–§1337).

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// Installs a panic hook that keeps the [`JumpOut`] unwinding (tex.web's
/// `goto end_of_TEX` / `goto final_end`) silent and reports anything else
/// as usual. Example: called once by `bin/rtex.rs` before `tex_main`.
pub fn install_jump_out_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if info.payload().downcast_ref::<JumpOut>().is_none() {
            default(info);
        }
    }));
}

impl Globals {
    /// Runs `body` and returns the label it jumped to with `JumpOut`, or
    /// `None` if it returned normally. Example: `jump_out` -> `Some(9998)`.
    fn catch_jump(&mut self, body: impl FnOnce(&mut Globals)) -> Option<i32> {
        match catch_unwind(AssertUnwindSafe(|| body(self))) {
            Ok(()) => None,
            Err(e) => match e.downcast::<JumpOut>() {
                Ok(j) => Some(j.0),
                Err(e) => resume_unwind(e),
            },
        }
    }

    /// §1332 the main program: "TeX starts and ends here". `command_line`
    /// is the system-dependent first line of §37 (the words after `rtex`).
    /// Returns `history`. Example: `tex_main(b"story")` -> `spotless`.
    pub fn tex_main(&mut self, command_line: Option<Vec<u8>>) -> i32 {
        self.command_line = command_line;
        let jumped = self.catch_jump(|g| g.tex_start_to_end());
        if jumped != Some(FINAL_END) {
            // end_of_TEX:
            let _ = self.catch_jump(|g| g.close_files_and_terminate());
        }
        // final_end:
        self.term_out.flush();
        self.ready_already = 0;
        self.history
    }

    /// §1332 from `start_here` up to (not including) `end_of_TEX`.
    fn tex_start_to_end(&mut self) {
        self.history = FATAL_ERROR_STOP;
        self.unported(1332)
    }

    /// §1333 `close_files_and_terminate` — `procedure close_files_and_terminate;`
    pub fn close_files_and_terminate(&mut self) {
        self.unported(1333)
    }

    /// §1335 `final_cleanup` — `procedure final_cleanup;`
    pub fn final_cleanup(&mut self) {
        self.unported(1335)
    }

    /// §1336 `init_prim` — `procedure init_prim;`
    pub fn init_prim(&mut self) {
        self.unported(1336)
    }
}
